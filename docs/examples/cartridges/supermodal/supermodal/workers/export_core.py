"""Image A worker: model-agnostic Hyperflare `ignition export` on Modal Volume v2.

Enforces:
- Never passes `--lock-gpu-clocks` (Modal has no root nvidia-smi clock lock).
- Persists Ed25519 development signing key & publisher profile on Volume v2 (`/vol/trust/`)
  so headless Image B containers never block on interactive trust prompts.
- Leverages Volume v2 hardlinks & `--reuse-weights` / `--no-weights` when weights are static.
- Uses `--autotune-effort off` during iterative sweeps; `default`/`audit` strictly for final exports.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import shlex
import shutil
import subprocess
import tarfile
import time
from collections import deque
from pathlib import Path
from typing import Any

from .trust_store import (
    checkpoint_volume,
    key_fingerprint,
    persist_signed_core,
    probe_filesystem,
    write_flare_config,
)

OPT_RECIPES = Path("/opt/hyperflare-recipes")
VENV_PY = "/opt/hyperflare-recipes/.venv/bin/python"

# Progress instrumentation wrapper around `hyperflare_recipes.cli.main` (prints compile progress cleanly)
EXPORT_RUNNER_PY = """import sys, threading, time
from ignition.preparation.compile_pool import CompilePool
from ignition.progress import _Phase
from hyperflare_recipes.cli import main

main_thread = threading.get_ident()
def _watchdog():
    while True:
        time.sleep(90)
        frame = sys._current_frames().get(main_thread)
        stack = []
        while frame is not None and len(stack) < 8:
            stack.append(f"{frame.f_code.co_filename.rsplit('/', 1)[-1]}:{frame.f_lineno}:{frame.f_code.co_name}")
            frame = frame.f_back
        print("Export stack: " + " <- ".join(stack), file=sys.stderr, flush=True)

threading.Thread(target=_watchdog, daemon=True).start()

_orig_update = _Phase.update
def _update(self, detail=None, *, advance=0):
    _orig_update(self, detail, advance=advance)
    if advance and self.label == "Compile model forwards":
        print(f"Forwards ready: {self.completed}/{self.total} ({time.monotonic()-self.started:.1f}s)", file=sys.stderr, flush=True)
    if advance and self.label in ("Warm serving graphs", "Prepare serving graphs"):
        if self.completed <= 2 or self.completed % 8 == 0 or self.completed == self.total:
            print(f"Graph progress: {self.label}: {self.completed}/{self.total} ({time.monotonic()-self.started:.1f}s)", file=sys.stderr, flush=True)
_Phase.update = _update

_orig_enter = CompilePool.__enter__
def _enter(self):
    pool = _orig_enter(self)
    print(f"Compiler admission: {pool.workers} workers on {pool.device}", file=sys.stderr, flush=True)
    return pool
CompilePool.__enter__ = _enter

sys.exit(main(sys.argv[1:]))
"""


def _safe_slug(s: str) -> str:
    return re.sub(r"[^a-zA-Z0-9._-]+", "--", s).strip("-")


def model_vol_dir(vol_root: Path, base_id: str, revision: str) -> Path:
    return vol_root / "hf-models" / f"{_safe_slug(base_id)}@{_safe_slug(revision[:16])}"


def _prepare_recipe_checkout(patch_text: str | None) -> tuple[Path, str | None]:
    """Always use a fixed path `/tmp/hf-export` for patched repos so Triton's path-keyed cache hits!"""
    if not patch_text or not patch_text.strip():
        return OPT_RECIPES, None
    cand_root = Path("/tmp/hf-export")
    if cand_root.exists():
        shutil.rmtree(cand_root)
    subprocess.run(["git", "clone", "-q", "--no-hardlinks", str(OPT_RECIPES), str(cand_root)], check=True)
    subprocess.run(
        ["git", "apply", "--whitespace=error", "-"],
        input=patch_text,
        text=True,
        cwd=cand_root,
        check=True,
    )
    return cand_root, hashlib.sha256(patch_text.encode("utf-8")).hexdigest()


def _detect_export_help(repo_root: Path, env: dict[str, str]) -> str:
    try:
        return subprocess.check_output(
            [VENV_PY, "-m", "hyperflare_recipes.cli", "export", "--help"],
            cwd=str(repo_root),
            env=env,
            stderr=subprocess.STDOUT,
            text=True,
        )
    except Exception:  # noqa: BLE001
        return ""


def _run_export_process(cmd: list[str], cwd: Path, env: dict[str, str]) -> subprocess.CompletedProcess[str]:
    import tempfile

    with tempfile.TemporaryFile(mode="w+", encoding="utf-8", errors="replace") as stdout_f:
        with subprocess.Popen(
            cmd,
            cwd=str(cwd),
            env=env,
            stdout=stdout_f,
            stderr=subprocess.PIPE,
            text=True,
            errors="replace",
        ) as proc:
            tail: deque[str] = deque(maxlen=60)
            admissions: list[str] = []
            assert proc.stderr is not None
            for line in proc.stderr:
                tail.append(line)
                if line.startswith("Compiler admission:"):
                    admissions.append(line)
                stripped = line.lstrip()
                if stripped.startswith(
                    (
                        "[ STARTED",
                        "[    OK",
                        "[  FAILED",
                        "Compiler admission:",
                        "Export stack:",
                        "Forwards ready:",
                        "Graph progress:",
                    )
                ):
                    print(f"[ignition] {line.rstrip()}", flush=True)
            rc = proc.wait()
        stdout_f.seek(0)
        return subprocess.CompletedProcess(cmd, rc, stdout_f.read(), "".join(admissions) + "".join(tail))


def _ensure_persistent_trust(trust_dir: Path, work_cfg_dir: Path) -> None:
    """Sync persistent Ed25519 development signing credentials between Volume v2 and Ignition config dir.

    Ignition stores its development signing key + `development-publisher.json` next to `config.toml`.
    Copying existing credentials into `work_cfg_dir` before export (and persisting back after export)
    ensures every core exported across runs shares ONE persistent publisher fingerprint!
    """
    trust_dir.mkdir(parents=True, exist_ok=True)
    work_cfg_dir.mkdir(parents=True, exist_ok=True)
    for fname in ("development-publisher.json", "development-signing-key.pem", "development-signing-key"):
        src = trust_dir / fname
        dst = work_cfg_dir / fname
        if src.is_file():
            shutil.copyfile(src, dst)
            if "key" in fname:
                dst.chmod(0o600)


def _persist_trust_back(work_cfg_dir: Path, trust_dir: Path) -> Path:
    trust_dir.mkdir(parents=True, exist_ok=True)
    pub_src = work_cfg_dir / "development-publisher.json"
    if not pub_src.is_file():
        raise FileNotFoundError(f"Ignition did not create {pub_src}")
    for p in work_cfg_dir.iterdir():
        if p.is_file() and (p.name.startswith("development-") or p.name.endswith(".pem")):
            dst = trust_dir / p.name
            if not dst.is_file():
                tmp = trust_dir / f".{p.name}.{os.getpid()}.tmp"
                shutil.copyfile(p, tmp)
                if "key" in p.name or p.suffix == ".pem":
                    tmp.chmod(0o600)
                tmp.replace(dst)
    return trust_dir / "development-publisher.json"


def run_ignition_export(
    *,
    vol_root: Path,
    model_dir: Path,
    tag: str,
    recipe_patch_text: str | None = None,
    autotune_effort: str = "off",
    max_concurrency: int = 8,
    prefill_chunk_size: int = 8192,
    speculative_graph_budget: int = 0,
    compile_workers: int = 6,
    language_model_only: bool = True,
    mtp_only: bool = False,
    mtp_draft_tokens: int = 7,
    no_compile: bool = False,
    reuse_weights: bool = False,
    extra_export_args: str = "",
    force_reexport: bool = False,
    volume=None,
) -> dict[str, Any]:
    """Export an SM120 runtime core to Volume v2 with persistent trust store & kernel/weight reuse."""
    # Hard runtime guardrail against --lock-gpu-clocks
    if extra_export_args.strip():
        for tok in shlex.split(extra_export_args):
            if tok == "--lock-gpu-clocks" or tok.startswith("--lock-gpu-clocks="):
                raise ValueError("Forbidden flag --lock-gpu-clocks cannot be used on Modal.")

    t_all = time.perf_counter()
    exports_dir = vol_root / "flare-cache" / "exports"
    bundles_dir = vol_root / "flare-cache" / "bundles"
    blob_pool = vol_root / "flare-cache" / "weight-blobs"
    trust_dir = vol_root / "trust"
    kernel_store = vol_root / "flare-cache" / "kernels"
    for d in (exports_dir, bundles_dir, blob_pool, trust_dir, kernel_store):
        d.mkdir(parents=True, exist_ok=True)

    # Probe Volume v2 POSIX capabilities (hardlinks, flock, fsync, chmod)
    vol_probe = probe_filesystem(vol_root / "flare-cache" / "cores")
    print(f"[supermodal] Volume v2 probe: {json.dumps(vol_probe)}", flush=True)

    repo_root, patch_sha = _prepare_recipe_checkout(recipe_patch_text)

    # Verify GPU identity
    smi = subprocess.check_output(
        ["nvidia-smi", "--query-gpu=name,compute_cap,memory.total,driver_version", "--format=csv,noheader"],
        text=True,
    ).strip()

    settings = {
        "tag": tag,
        "model_dir": str(model_dir),
        "patch_sha256": patch_sha,
        "autotune_effort": autotune_effort,
        "max_concurrency": max_concurrency,
        "prefill_chunk_size": prefill_chunk_size,
        "speculative_graph_budget": speculative_graph_budget,
        "language_model_only": language_model_only,
        "mtp_only": mtp_only,
        "mtp_draft_tokens": mtp_draft_tokens,
        "no_compile": no_compile,
        "extra_export_args": extra_export_args.strip(),
        "gpu_smi": smi,
    }

    manifest_path = exports_dir / f"{tag}.json"
    if not force_reexport and manifest_path.is_file():
        existing = json.loads(manifest_path.read_text(encoding="utf-8"))
        if existing.get("settings") == settings and Path(existing["export"]["entry_dir"]).is_dir():
            print(f"[supermodal] Reusing cached Volume v2 core for tag={tag}", flush=True)
            existing["reused_cached_export"] = True
            return existing

    # Local NVMe scratch for fast Triton/Inductor/b12x builds + shared-kernels.tar on Volume v2
    work = Path("/tmp/supermodal-export")
    if work.exists():
        shutil.rmtree(work)
    local_kernels = work / "kernels"
    local_kernels.mkdir(parents=True, exist_ok=True)

    shared_tar = kernel_store / "shared-kernels.tar"
    if shared_tar.is_file():
        t_u = time.perf_counter()
        with tarfile.open(shared_tar, "r") as tf:
            tf.extractall(local_kernels, filter="data")
        print(f"[supermodal] Unpacked shared-kernels.tar in {time.perf_counter() - t_u:.1f}s", flush=True)

    vol_forwards = kernel_store / f"forwards-{tag}"
    vol_forwards.mkdir(parents=True, exist_ok=True)
    (local_kernels / "forwards").symlink_to(vol_forwards.resolve(), target_is_directory=True)

    # Decide managed core_cache placement:
    # If Volume v2 passes POSIX probe AND reuse_weights is requested AND managed blobs already exist,
    # try Volume v2 directly; otherwise export on fast local NVMe and hardlink-dedup into Volume v2!
    vol_managed_cache = vol_root / "flare-cache" / "cores"
    use_native_vol_cache = bool(vol_probe["ok"] and reuse_weights and (vol_managed_cache / "blobs").is_dir())
    core_cache = vol_managed_cache if use_native_vol_cache else (work / "cores")
    cfg_dir = work / "cfg"
    _ensure_persistent_trust(trust_dir, cfg_dir)
    cfg_path = write_flare_config(
        cfg_dir / "config.toml",
        hub_cache=work / "hub",
        kernel_cache=local_kernels,
        core_cache=core_cache,
        prefix_cache=work / "prefix",
    )

    # Inject sitecustomize.py at the front of PYTHONPATH so BOTH the parent process AND
    # every spawned CompilePool worker subprocess get sys.setrecursionlimit(25000), preventing
    # PyTorch Inductor memory_planning.get_live_ranges RecursionError on deep/looped models.
    pyhook_dir = work / "pyhook"
    pyhook_dir.mkdir(parents=True, exist_ok=True)
    (pyhook_dir / "sitecustomize.py").write_text(
        "import sys\nsys.setrecursionlimit(max(sys.getrecursionlimit(), 25000))\n",
        encoding="utf-8",
    )

    env = os.environ.copy()
    prev_py = env.get("PYTHONPATH", "")
    env["PYTHONPATH"] = f"{pyhook_dir}:{repo_root}:{prev_py}" if prev_py else f"{pyhook_dir}:{repo_root}"

    # Verify hyperflare_recipes imports from the intended root (Stock vs patched Candidate)
    imp = subprocess.check_output(
        [VENV_PY, "-c", "import hyperflare_recipes, pathlib; print(pathlib.Path(hyperflare_recipes.__file__).resolve())"],
        cwd=str(repo_root),
        env=env,
        text=True,
    ).strip()
    if not Path(imp).resolve().is_relative_to(repo_root.resolve()):
        raise RuntimeError(f"hyperflare_recipes import mismatch: expected {repo_root}, got {imp}")

    help_text = _detect_export_help(repo_root, env)
    cmd = [
        VENV_PY,
        "-c",
        EXPORT_RUNNER_PY,
        "export",
        str(model_dir),
        "--config",
        str(cfg_path),
        "--gpus",
        "0",
        "--max-concurrency",
        str(max_concurrency),
        "--prefill-chunk-size",
        str(prefill_chunk_size),
        "--autotune-effort",
        autotune_effort,
        "--compile-workers",
        str(compile_workers),
    ]
    if language_model_only and "--language-model-only" in help_text:
        cmd.append("--language-model-only")
    if speculative_graph_budget > 0 and mtp_draft_tokens > 0 and "--speculative-graph-budget" in help_text:
        cmd.extend(["--speculative-graph-budget", str(speculative_graph_budget)])
    if mtp_only and "--mtp-only" in help_text:
        cmd.append("--mtp-only")
    elif mtp_draft_tokens == 0 and "--no-mtp" in help_text:
        cmd.append("--no-mtp")
    if no_compile and "--no-compile" in help_text:
        cmd.append("--no-compile")
    if use_native_vol_cache and "--reuse-weights" in help_text:
        cmd.append("--reuse-weights")
    if "--verbose" in help_text:
        cmd.append("--verbose")
    if extra_export_args.strip():
        cmd.extend(shlex.split(extra_export_args))

    print(f"[supermodal] Export CMD: {' '.join(cmd[3:])}", flush=True)
    t_exp = time.perf_counter()
    try:
        with checkpoint_volume(volume, interval_s=150):
            proc = _run_export_process(cmd, repo_root, env)
            # Model-agnostic fallback: if a recipe rejects an optional capability flag at CLI validation (rc=2),
            # strip that single flag and retry in-place with zero extra container spin-up!
            for opt_flag in ("--language-model-only", "--mtp-only", "--no-mtp"):
                if proc.returncode == 2 and opt_flag in cmd and opt_flag in ((proc.stdout or "") + (proc.stderr or "")):
                    print(f"[supermodal] Recipe does not support {opt_flag}; retrying without it", flush=True)
                    cmd = [c for c in cmd if c != opt_flag]
                    proc = _run_export_process(cmd, repo_root, env)
    finally:
        # Save Triton/b12x/flashinfer kernel cache in one single-file tar on Volume v2
        t_k = time.perf_counter()
        tmp_tar = Path(f"/tmp/shared-kernels-{tag}.tar")
        with tarfile.open(tmp_tar, "w") as tf:
            for sub in ("triton", "b12x", "flashinfer"):
                src = local_kernels / sub
                if src.is_dir():
                    tf.add(src, arcname=sub)
        if tmp_tar.is_file() and tmp_tar.stat().st_size > 10240:
            dst_tmp = shared_tar.with_suffix(".tmp")
            shutil.copyfile(tmp_tar, dst_tmp)
            dst_tmp.replace(shared_tar)
            print(
                f"[supermodal] Saved shared-kernels.tar ({tmp_tar.stat().st_size / 1e6:.1f} MB) "
                f"in {time.perf_counter() - t_k:.1f}s",
                flush=True,
            )
        tmp_tar.unlink(missing_ok=True)
        if volume is not None:
            try:
                volume.commit()
            except Exception as exc:  # noqa: BLE001
                print(f"[supermodal] Final kernel cache commit warning: {exc}", flush=True)

    export_secs = round(time.perf_counter() - t_exp, 2)
    combined = (proc.stdout or "") + "\n" + (proc.stderr or "")
    if proc.returncode != 0:
        raise RuntimeError(f"ignition export failed (rc={proc.returncode}, {export_secs}s):\n{combined[-4000:]}")

    entries = re.findall(r"^Exported cache entry: (.+)$", proc.stdout or "", flags=re.MULTILINE)
    if len(entries) != 1:
        raise RuntimeError(f"Expected 1 exported cache entry, got {entries!r}:\n{combined[-1500:]}")
    entry = Path(entries[0].strip()).resolve(strict=True)

    # Persist development signing key + publisher profile on Volume v2 so all future runs share trust!
    pub_vol = _persist_trust_back(cfg_dir, trust_dir)
    fp = key_fingerprint(pub_vol)

    # Persist core bundle to Volume v2 with hardlink weight deduplication
    persisted = persist_signed_core(
        entry_dir=entry,
        publisher_path=pub_vol,
        dest_dir=bundles_dir / tag,
        blob_pool=blob_pool,
        use_hardlinks=bool(vol_probe["hardlink"]),
    )
    print(
        f"[supermodal] Persisted core {tag}: {persisted['tree']['files']} files, "
        f"{persisted['tree']['nbytes'] / 1e9:.2f} GB "
        f"(dedup saved {persisted['tree']['dedup_saved_bytes'] / 1e9:.2f} GB) "
        f"in {persisted['persist_secs']}s",
        flush=True,
    )

    record = {
        "tag": tag,
        "settings": settings,
        "volume_v2_probe": vol_probe,
        "used_native_reuse_weights": use_native_vol_cache,
        "export": persisted,
        "timing": {
            "export_secs": export_secs,
            "persist_secs": persisted["persist_secs"],
            "total_gpu_secs": round(time.perf_counter() - t_all, 2),
        },
        "imported_from": imp,
        "fingerprint": fp,
        "compiler_admissions": re.findall(r"^Compiler admission: (.+)$", combined, re.M),
        "log_tail": combined.splitlines()[-25:],
        "reused_cached_export": False,
    }
    tmp_m = manifest_path.with_suffix(".tmp")
    tmp_m.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    tmp_m.replace(manifest_path)

    if volume is not None:
        volume.commit()
    return record
