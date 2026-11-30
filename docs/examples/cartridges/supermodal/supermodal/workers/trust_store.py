"""Unattended Hyperflare trust store, Volume v2 capability probe, and weight-dedup bundle handoff.

Pure Python stdlib ONLY so this module imports cleanly in BOTH Image A (PyTorch/Ignition)
and Image B (zero-PyTorch lean Helios + angelX).
"""
from __future__ import annotations

import fcntl
import hashlib
import json
import os
import shutil
import tempfile
import threading
import time
from contextlib import contextmanager
from pathlib import Path
from typing import Any


def key_fingerprint(profile_path: Path) -> str:
    """Compute SHA-256 fingerprint of Ignition's Ed25519 development-publisher.json."""
    signers = json.loads(profile_path.read_bytes())
    if not isinstance(signers, list) or len(signers) != 1:
        raise ValueError(f"Expected 1 signer in {profile_path}, got {len(signers) if isinstance(signers, list) else type(signers)}")
    signer = signers[0]
    key = bytes(signer["public_key"])
    if len(key) != 32 or signer.get("namespace") != "local-development" or signer.get("development") is not True:
        raise ValueError(f"Unexpected development publisher profile: {signer.get('namespace')}")
    return hashlib.sha256(key).hexdigest()


def write_flare_config(
    path: Path,
    *,
    hub_cache: Path,
    kernel_cache: Path,
    core_cache: Path,
    prefix_cache: Path,
) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    for d in (hub_cache, kernel_cache, core_cache, prefix_cache):
        d.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "[paths]\n"
        f'hub_cache = "{hub_cache}"\n'
        f'kernel_cache = "{kernel_cache}"\n'
        f'core_cache = "{core_cache}"\n'
        f'prefix_cache = "{prefix_cache}"\n'
        'cuda = "/usr/local/cuda"\n',
        encoding="utf-8",
    )
    return path


def probe_filesystem(root: Path) -> dict[str, Any]:
    """Probe POSIX lock, fsync, chmod 0444, and hardlink support (critical for Volume v2 vs NVMe)."""
    root.mkdir(parents=True, exist_ok=True)
    result: dict[str, Any] = {
        "path": str(root),
        "flock": False,
        "fsync": False,
        "chmod_ro": False,
        "hardlink": False,
        "ok": False,
        "error": None,
        "free_gib": round(shutil.disk_usage(root).free / (2**30), 2),
    }
    try:
        with tempfile.TemporaryDirectory(dir=root, prefix=".probe-") as tmp:
            staged = Path(tmp) / "staged"
            with staged.open("xb") as f:
                fcntl.flock(f, fcntl.LOCK_EX)
                result["flock"] = True
                f.write(b"supermodal-v2-probe")
                f.flush()
                os.fsync(f.fileno())
                result["fsync"] = True
            staged.chmod(0o444)
            result["chmod_ro"] = True
            linked = Path(tmp) / "blob"
            os.link(staged, linked)
            result["hardlink"] = linked.stat().st_ino == staged.stat().st_ino
            # Restore write bit before TemporaryDirectory cleanup on strict filesystems
            staged.chmod(0o644)
        result["ok"] = all((result["flock"], result["fsync"], result["chmod_ro"], result["hardlink"]))
    except BaseException as exc:  # noqa: BLE001
        result["error"] = f"{type(exc).__name__}: {exc}"
    return result


@contextmanager
def checkpoint_volume(volume, *, interval_s: int = 120):
    """Periodically commit Volume v2 progress during long forward compiles."""
    if volume is None:
        yield
        return
    stop = threading.Event()

    def _flush() -> None:
        while not stop.wait(interval_s):
            try:
                volume.commit()
                print("[supermodal] Checkpointed Volume v2 progress", flush=True)
            except Exception as exc:  # noqa: BLE001
                print(f"[supermodal] Intermediate volume.commit() warning: {exc}", flush=True)

    thread = threading.Thread(target=_flush, name="vol-checkpoint", daemon=True)
    thread.start()
    try:
        yield
    finally:
        stop.set()
        thread.join(timeout=10)


def _sha256_file(path: Path) -> tuple[str, int]:
    h = hashlib.sha256()
    n = 0
    with path.open("rb") as f:
        while block := f.read(4 << 20):
            h.update(block)
            n += len(block)
    return h.hexdigest(), n


def _copy_with_dedup(
    source: Path,
    target: Path,
    *,
    blob_pool: Path | None = None,
    use_hardlinks: bool = False,
) -> dict[str, Any]:
    """Copy exported core directory, optionally hardlink-deduping large static safetensors via blob_pool."""
    rows: list[tuple[str, int, str]] = []
    primary_sha: str | None = None
    dedup_saved_bytes = 0

    if blob_pool is not None:
        blob_pool.mkdir(parents=True, exist_ok=True)

    def _walk(src_dir: Path, dst_dir: Path) -> None:
        nonlocal primary_sha, dedup_saved_bytes
        dst_dir.mkdir(parents=True, exist_ok=True)
        for p in sorted(src_dir.iterdir()):
            out = dst_dir / p.name
            if p.is_symlink():
                raise ValueError(f"Unexpected symlink in exported core: {p}")
            if p.is_dir():
                _walk(p, out)
                continue
            if not p.is_file():
                raise ValueError(f"Not a regular file in exported core: {p}")

            rel = p.relative_to(source).as_posix()
            size = p.stat().st_size

            # Large immutable weight files (>64 MiB) can be content-addressed and hardlinked on Volume v2
            # so sweeping graphs/recipes never duplicates 20GB weights!
            if blob_pool is not None and use_hardlinks and size >= (64 << 20):
                digest, checked_size = _sha256_file(p)
                if checked_size != size:
                    raise OSError(f"Size changed during hash: {p}")
                pooled = blob_pool / f"{digest}.blob"
                if not pooled.is_file():
                    tmp_blob = blob_pool / f".{digest}.{os.getpid()}.tmp"
                    shutil.copyfile(p, tmp_blob)
                    tmp_blob.replace(pooled)
                else:
                    dedup_saved_bytes += size
                if out.exists():
                    out.unlink()
                try:
                    os.link(pooled, out)
                except OSError:
                    # Graceful fallback to plain copy if cross-device or link rejected
                    shutil.copyfile(pooled, out)
                    dedup_saved_bytes = max(0, dedup_saved_bytes - size)
            else:
                h = hashlib.sha256()
                written = 0
                with p.open("rb") as src_f, out.open("wb") as dst_f:
                    while block := src_f.read(4 << 20):
                        dst_f.write(block)
                        h.update(block)
                        written += len(block)
                if written != size:
                    raise OSError(f"Short copy on {p}: expected {size}, wrote {written}")
                digest = h.hexdigest()

            rows.append((rel, size, digest))
            if rel == "model.safetensors":
                primary_sha = digest

    _walk(source, target)
    if primary_sha is None:
        raise ValueError(f"Missing model.safetensors in exported core {source}")
    return {
        "primary_sha256": primary_sha,
        "tree_sha256": hashlib.sha256(json.dumps(rows).encode()).hexdigest(),
        "files": len(rows),
        "nbytes": sum(s for _, s, _ in rows),
        "dedup_saved_bytes": dedup_saved_bytes,
    }


def persist_signed_core(
    *,
    entry_dir: Path,
    publisher_path: Path,
    dest_dir: Path,
    blob_pool: Path | None = None,
    use_hardlinks: bool = True,
) -> dict[str, Any]:
    """Persist an exported Ignition core + publisher profile into Volume v2."""
    t0 = time.monotonic()
    fp = key_fingerprint(publisher_path)
    if dest_dir.exists():
        shutil.rmtree(dest_dir)
    tmp_dir = dest_dir.parent / f".{dest_dir.name}.{os.getpid()}.tmp"
    if tmp_dir.exists():
        shutil.rmtree(tmp_dir)
    tmp_dir.mkdir(parents=True, exist_ok=True)
    try:
        tree = _copy_with_dedup(
            entry_dir,
            tmp_dir / "entry",
            blob_pool=blob_pool,
            use_hardlinks=use_hardlinks,
        )
        pub_out = tmp_dir / "development-publisher.json"
        shutil.copyfile(publisher_path, pub_out)
        if key_fingerprint(pub_out) != fp:
            raise ValueError("Publisher fingerprint mismatch after copy")
        tmp_dir.replace(dest_dir)
        secs = round(time.monotonic() - t0, 2)
        return {
            "bundle_dir": str(dest_dir),
            "entry_dir": str(dest_dir / "entry"),
            "publisher_path": str(dest_dir / "development-publisher.json"),
            "fingerprint": fp,
            "tree": tree,
            "persist_secs": secs,
        }
    except BaseException:
        shutil.rmtree(tmp_dir, ignore_errors=True)
        raise


def prepare_serve_core(
    manifest: dict[str, Any],
    *,
    direct_from_volume: bool = True,
    local_scratch: Path = Path("/tmp/flare-serve"),
) -> dict[str, Any]:
    """Prepare exported core for `flare run` in Image B.

    If `direct_from_volume=True` (Volume v2 zero-copy fast boot), boots directly from the
    Volume v2 core directory without spending 15-25s copying 20GB to /tmp! Falls back to
    local NVMe restore automatically if needed.
    """
    t0 = time.monotonic()
    entry = Path(manifest["entry_dir"])
    pub = Path(manifest["publisher_path"])
    if not entry.is_dir() or not (entry / "model.safetensors").is_file():
        raise FileNotFoundError(f"Exported core missing on volume: {entry}")
    if not pub.is_file():
        raise FileNotFoundError(f"Publisher profile missing on volume: {pub}")
    fp = key_fingerprint(pub)
    if fp != manifest["fingerprint"]:
        raise ValueError(f"Publisher fingerprint mismatch: {fp} != {manifest['fingerprint']}")

    if direct_from_volume:
        cache_dir = local_scratch / "empty-cache"
        cache_dir.mkdir(parents=True, exist_ok=True)
        return {
            "mode": "direct_volume_v2",
            "core_dir": str(entry),
            "core_cache": str(cache_dir),
            "publisher": str(pub),
            "fingerprint": fp,
            "restore_secs": round(time.monotonic() - t0, 3),
        }

    if local_scratch.exists():
        shutil.rmtree(local_scratch)
    local_scratch.mkdir(parents=True, exist_ok=True)
    local_entry = local_scratch / "entry"
    local_pub = local_scratch / "development-publisher.json"
    shutil.copyfile(pub, local_pub)
    tree = _copy_with_dedup(entry, local_entry, blob_pool=None, use_hardlinks=False)
    if manifest.get("tree") and tree["primary_sha256"] != manifest["tree"]["primary_sha256"]:
        raise ValueError("Restored model.safetensors SHA-256 mismatch")
    cache_dir = local_scratch / "cache"
    cache_dir.mkdir(parents=True, exist_ok=True)
    return {
        "mode": "local_nvme_copy",
        "core_dir": str(local_entry),
        "core_cache": str(cache_dir),
        "publisher": str(local_pub),
        "fingerprint": fp,
        "restore_secs": round(time.monotonic() - t0, 2),
    }
