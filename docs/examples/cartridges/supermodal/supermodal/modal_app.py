"""Modal compute plane: Volume v2 + Image A (Train/Export) + Image B (Lean Helios + angelX).

Hard Modal constraints enforced everywhere:
- Standard `@app.function` bursts ONLY (never `modal.Sandbox`, never `modal deploy`, never endpoints).
- NEVER pins `region=` or `cloud=` (zero regional price multipliers).
- `single_use_containers=True`, `max_containers=1`, `scaledown_window <= 60`, `retries=0`.
- Dynamic `timeout` derived strictly from `budget.compute_safe_timeout_s`.
- Volume v2 (`version=2`) mounted at `/vol` across CPU stager, Image A, and Image B.
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

import modal

PKG_ROOT = Path(__file__).resolve().parent
PLUGIN_ROOT = PKG_ROOT.parent
DOCKER_DIR = PLUGIN_ROOT / "docker"
PATCHES_DIR = PKG_ROOT / "patches"

if modal.is_local() and str(PLUGIN_ROOT) not in sys.path:
    sys.path.insert(0, str(PLUGIN_ROOT))
elif Path("/opt/supermodal_pkg").is_dir() and "/opt/supermodal_pkg" not in sys.path:
    sys.path.insert(0, "/opt/supermodal_pkg")

if modal.is_local():
    from supermodal.config import (  # noqa: E402
        DEFAULT_ANGELX_BIN_SHA256,
        DEFAULT_ANGELX_RELEASE_URL,
        DEFAULT_ANGELX_TARBALL_SHA256,
        HypertunerConfig,
        load_config,
    )
else:
    HypertunerConfig = Any  # type: ignore[misc,assignment]

# Empty launcher app so Modal registers only the admitted burst function at runtime.
app = modal.App("angelx-supermodal-launcher")


def _stage_image() -> modal.Image:
    return modal.Image.debian_slim(python_version="3.12").pip_install("huggingface-hub==1.33.0")


def _build_image_a(cfg: HypertunerConfig, *, include_train_extras: bool = False) -> modal.Image:
    """Image A: CUDA + Python + PyTorch + Ignition + Hyperflare Recipes (+ optional LoRA/GRPO stack)."""
    if cfg.modal.base_image_a_id.strip():
        img = modal.Image.from_id(cfg.modal.base_image_a_id.strip())
    else:
        img = (
            modal.Image.from_registry("nvidia/cuda:13.2.1-cudnn-devel-ubuntu24.04", add_python="3.12")
            .entrypoint([])
            .env(
                {
                    "HYPERFLARE_ENGINE_REV": cfg.hyperflare.engine_rev,
                    "HYPERFLARE_RECIPES_REV": cfg.hyperflare.recipes_rev,
                }
            )
            .add_local_file(DOCKER_DIR / "build_image_a.sh", "/opt/supermodal/build_image_a.sh", copy=True)
            .add_local_dir(PATCHES_DIR, "/opt/supermodal/patches", copy=True)
            .run_commands("bash /opt/supermodal/build_image_a.sh")
        )

    if include_train_extras:
        img = img.run_commands(
            "export PATH=/root/.local/bin:$PATH; "
            "if [ ! -d /opt/supermodal-train-extra/peft ]; then "
            "  uv pip install --python /opt/hyperflare-recipes/.venv/bin/python --no-deps "
            "    --target /opt/supermodal-train-extra 'peft>=0.14.0'; "
            "fi"
        )

    return img.add_local_dir(PKG_ROOT, "/opt/supermodal_pkg/supermodal", ignore=["__pycache__", "*.pyc"])


def _build_image_b(cfg: HypertunerConfig) -> modal.Image:
    """Image B: Lean multi-stage `debian:trixie-slim` with native Rust `flare` + Linux x86_64 `angel`.

    ZERO PyTorch, ZERO CUDA-devel, ZERO Triton, ZERO Rust toolchain in final image.
    """
    return modal.Image.from_dockerfile(
        DOCKER_DIR / "Dockerfile.helios",
        build_args={
            "ENGINE_REV": cfg.hyperflare.engine_rev,
            "ANGELX_URL": DEFAULT_ANGELX_RELEASE_URL,
            "ANGELX_TARBALL_SHA256": DEFAULT_ANGELX_TARBALL_SHA256,
            "ANGELX_BIN_SHA256": DEFAULT_ANGELX_BIN_SHA256,
        },
    ).add_local_dir(PKG_ROOT, "/opt/supermodal_pkg/supermodal", ignore=["__pycache__", "*.pyc"])


def _volume_v2(cfg: HypertunerConfig) -> modal.Volume:
    return modal.Volume.from_name(
        cfg.modal.volume_name,
        create_if_missing=True,
        version=2,
    )


def _fn_options(
    *,
    gpu: str | None,
    cpu: float,
    memory_gib: int,
    timeout_s: int,
    scaledown_window_s: int,
    image: modal.Image,
    vol: modal.Volume,
) -> dict[str, Any]:
    """Build strict @app.function kwargs. NEVER sets `region` or `cloud`."""
    opts: dict[str, Any] = {
        "image": image,
        "volumes": {"/vol": vol},
        "cpu": (float(cpu), float(cpu)),
        "memory": (int(memory_gib) * 1024, int(memory_gib) * 1024),
        "timeout": max(60, int(timeout_s) - 30),
        "startup_timeout": 90,
        "single_use_containers": True,
        "max_containers": 1,
        "scaledown_window": int(scaledown_window_s),
        "retries": 0,
    }
    if gpu and gpu.lower() != "none":
        opts["gpu"] = gpu
    return opts


def _remote_stage_weights(base_id: str, revision: str, rel_target: str, volume_name: str) -> dict[str, Any]:
    os.environ["HF_HUB_DISABLE_XET"] = "1"
    from huggingface_hub import snapshot_download

    vol = modal.Volume.from_name(volume_name, version=2)
    vol.reload()
    t0 = time.perf_counter()
    target = Path("/vol") / rel_target
    target.mkdir(parents=True, exist_ok=True)
    has_weights = any(target.glob("*.safetensors")) and (target / "config.json").is_file()
    if has_weights:
        files = [f for f in target.rglob("*") if f.is_file()]
        total_b = sum(f.stat().st_size for f in files)
        return {
            "cached": True,
            "base_id": base_id,
            "revision": revision,
            "path": str(target),
            "files": len(files),
            "gib": round(total_b / (2**30), 3),
            "secs": round(time.perf_counter() - t0, 2),
        }

    snapshot_download(repo_id=base_id, revision=revision, local_dir=str(target), max_workers=8)
    vol.commit()
    files = [f for f in target.rglob("*") if f.is_file()]
    total_b = sum(f.stat().st_size for f in files)
    return {
        "cached": False,
        "base_id": base_id,
        "revision": revision,
        "path": str(target),
        "files": len(files),
        "gib": round(total_b / (2**30), 3),
        "secs": round(time.perf_counter() - t0, 2),
    }


def _remote_verify_image_a() -> dict[str, Any]:
    sys.path.insert(0, "/opt/supermodal_pkg")
    from supermodal.workers.trust_store import probe_filesystem

    venv_py = "/opt/hyperflare-recipes/.venv/bin/python"
    out = subprocess.check_output(
        [venv_py, "-c", "import torch, triton, flashinfer, flare_heliopause; print(torch.__version__)"],
        text=True,
    ).strip()
    vol_probe = probe_filesystem(Path("/vol/flare-cache/cores"))
    return {
        "torch_version": out,
        "ignition_ready": Path("/opt/hyperflare-recipes/.venv/bin/ignition").is_file(),
        "volume_v2_probe": vol_probe,
    }


def _remote_verify_image_b() -> dict[str, Any]:
    flare_v = subprocess.check_output(["/usr/local/bin/flare", "--version"], text=True).strip()
    angel_v = subprocess.check_output(["/usr/local/bin/angel", "--version"], text=True).strip()
    has_torch = False
    try:
        __import__("torch")
        has_torch = True
    except ImportError:
        has_torch = False
    return {
        "flare_version": flare_v,
        "angel_version": angel_v,
        "has_torch": has_torch,
        "vol_mounted": Path("/vol").is_dir(),
    }


def _remote_train_and_export(payload: dict[str, Any]) -> dict[str, Any]:
    sys.path.insert(0, "/opt/supermodal_pkg")
    from supermodal.workers.export_core import model_vol_dir, run_ignition_export

    vol = modal.Volume.from_name(payload["volume_name"], version=2)
    vol.reload()
    vol_root = Path("/vol")
    base_dir = model_vol_dir(vol_root, payload["base_id"], payload["revision"])
    if not base_dir.is_dir() or not any(base_dir.glob("*.safetensors")):
        raise FileNotFoundError(f"Base weights not staged at {base_dir}. Run `provision` first.")

    train_result = None
    export_model_dir = base_dir

    if payload.get("run_train"):
        t_cfg = payload["training"]
        method = t_cfg.get("method", "sft_lora")
        ckpt_root = vol_root / "checkpoints" / payload["tag"]
        adapter_dir = ckpt_root / "lora_adapter"
        merged_dir = Path("/tmp/supermodal-merged-hf")

        train_data_text = payload.get("train_data_jsonl")
        if not train_data_text:
            raise ValueError("run_train=True requires non-empty train_data_jsonl")
        tmp_train = Path("/tmp/supermodal-train.jsonl")
        tmp_train.write_text(train_data_text, encoding="utf-8")

        # Execute training via Hyperflare's existing torch 2.14 + transformers 5.x venv + /opt/supermodal-train-extra (peft)
        train_py = "/opt/hyperflare-recipes/.venv/bin/python"
        train_env = os.environ.copy()
        train_env["PYTHONPATH"] = "/opt/supermodal-train-extra:/opt/supermodal_pkg:" + train_env.get("PYTHONPATH", "")

        if method == "sft_lora":
            driver = (
                "import json, sys; "
                "from pathlib import Path; "
                "from supermodal.workers.train_lora import run_sft_lora; "
                "args = json.loads(sys.argv[1]); "
                "res = run_sft_lora("
                "  base_model_dir=Path(args['base_dir']), "
                "  train_jsonl=Path(args['train_jsonl']), "
                "  eval_jsonl=None, "
                "  output_adapter_dir=Path(args['adapter_dir']), "
                "  merged_output_dir=Path(args['merged_dir']), "
                "  cfg=args['t_cfg'], "
                "  weight_format=args['weight_format'], "
                "); "
                "Path(args['out_json']).write_text(json.dumps(res))"
            )
            out_json = Path("/tmp/train_result.json")
            subprocess.run(
                [
                    train_py,
                    "-c",
                    driver,
                    json.dumps(
                        {
                            "base_dir": str(base_dir),
                            "train_jsonl": str(tmp_train),
                            "adapter_dir": str(adapter_dir),
                            "merged_dir": str(merged_dir),
                            "t_cfg": t_cfg,
                            "weight_format": payload.get("weight_format", "bf16"),
                            "out_json": str(out_json),
                        }
                    ),
                ],
                env=train_env,
                check=True,
            )
            train_result = json.loads(out_json.read_text(encoding="utf-8"))
            if train_result.get("merged_dir"):
                export_model_dir = Path(train_result["merged_dir"])
        else:
            raise NotImplementedError(f"Training method {method!r} dispatch via train_grpo requires verifier_module")

    export_res = run_ignition_export(
        vol_root=vol_root,
        model_dir=export_model_dir,
        tag=payload["tag"],
        recipe_patch_text=payload.get("recipe_patch_text"),
        autotune_effort=payload["autotune_effort"],
        max_concurrency=int(payload["max_concurrency"]),
        prefill_chunk_size=int(payload["prefill_chunk_size"]),
        speculative_graph_budget=int(payload["speculative_graph_budget"]),
        compile_workers=int(payload["compile_workers"]),
        language_model_only=bool(payload["language_model_only"]),
        mtp_only=bool(payload["mtp_only"]),
        mtp_draft_tokens=int(payload.get("mtp_draft_tokens", 7)),
        no_compile=bool(payload.get("no_compile", False)),
        reuse_weights=bool(payload["reuse_weights"]),
        extra_export_args=str(payload.get("extra_export_args", "")),
        force_reexport=bool(payload.get("force_reexport", False)),
        volume=vol,
    )

    rdir = vol_root / "receipts" / payload["run_id"]
    rdir.mkdir(parents=True, exist_ok=True)
    combined = {
        "run_id": payload["run_id"],
        "tag": payload["tag"],
        "train": train_result,
        "export": export_res,
    }
    (rdir / "train_export.json").write_text(json.dumps(combined, indent=2) + "\n", encoding="utf-8")
    vol.commit()
    return combined


def _remote_serve_and_eval(payload: dict[str, Any]) -> dict[str, Any]:
    sys.path.insert(0, "/opt/supermodal_pkg")
    from supermodal.workers.serve_eval import run_serve_and_eval

    vol = modal.Volume.from_name(payload["volume_name"], version=2)
    return run_serve_and_eval(
        vol_root=Path("/vol"),
        run_id=payload["run_id"],
        tag=payload["tag"],
        suite=payload["suite"],
        draft_tokens=int(payload["draft_tokens"]),
        fixed_drafts=bool(payload["fixed_drafts"]),
        kv_memory_limit=str(payload.get("kv_memory_limit", "")),
        extra_serve_args=str(payload.get("extra_serve_args", "")),
        run_throughput_probe=bool(payload.get("run_throughput_probe", True)),
        concurrency_levels=list(payload.get("concurrency_levels", [1, 4])),
        capture_logits=bool(payload.get("capture_logits", True)),
        run_angelx_tasks=bool(payload.get("run_angelx_tasks", True)),
        angelx_task_limit=int(payload.get("angelx_task_limit", 4)),
        custom_command=str(payload.get("custom_command", "")),
        verifier_blobs=payload.get("verifier_blobs"),
        server_ready_timeout_s=int(payload.get("server_ready_timeout_s", 120)),
        eval_timeout_s=int(payload.get("eval_timeout_s", 420)),
        max_tokens=int(payload.get("max_tokens", 2048)),
        direct_from_volume=bool(payload.get("direct_from_volume", True)),
        volume=vol,
    )


@app.local_entrypoint()
def main(
    action: str,
    config_path: str,
    payload_file: str,
    result_file: str,
) -> None:
    """Single Modal entrypoint invoked by `supermodal/cli.py` AFTER local budget admission."""
    cfg = load_config(config_path)
    payload = json.loads(Path(payload_file).read_text(encoding="utf-8"))
    vol = _volume_v2(cfg)
    worker_app = modal.App(f"{cfg.modal.app_prefix}-{action}")
    timeout_s = int(payload.get("safe_timeout_s", 600))

    if action == "provision":
        stage_img = _stage_image()
        img_a = _build_image_a(cfg, include_train_extras=bool(payload.get("include_train_extras", False)))
        img_b = _build_image_b(cfg)

        verify_a_fn = worker_app.function(
            **_fn_options(
                gpu=None,
                cpu=2,
                memory_gib=8,
                timeout_s=min(300, timeout_s),
                scaledown_window_s=cfg.modal.scaledown_window_s,
                image=img_a,
                vol=vol,
            )
        )(_remote_verify_image_a)

        verify_b_fn = worker_app.function(
            **_fn_options(
                gpu=None,
                cpu=2,
                memory_gib=4,
                timeout_s=min(300, timeout_s),
                scaledown_window_s=cfg.modal.scaledown_window_s,
                image=img_b,
                vol=vol,
            )
        )(_remote_verify_image_b)

        stage_fn = worker_app.function(
            **_fn_options(
                gpu=None,
                cpu=cfg.modal.stage_cpu,
                memory_gib=cfg.modal.stage_memory_gib,
                timeout_s=timeout_s,
                scaledown_window_s=cfg.modal.scaledown_window_s,
                image=stage_img,
                vol=vol,
            )
        )(_remote_stage_weights)

        out: dict[str, Any] = {
            "volume_name": cfg.modal.volume_name,
            "volume_version": 2,
            "image_a_base_id": cfg.modal.base_image_a_id or "built-from-scratch",
        }
        with worker_app.run():
            out["app_id"] = worker_app.app_id
            out["image_a_verify"] = verify_a_fn.remote()
            out["image_b_verify"] = verify_b_fn.remote()
            if payload.get("stage_weights", True):
                from supermodal.workers.export_core import model_vol_dir

                rel = str(model_vol_dir(Path(""), cfg.model.base_id, cfg.model.revision)).lstrip("/")
                res = stage_fn.remote(cfg.model.base_id, cfg.model.revision, rel, cfg.modal.volume_name)
                out["stage_weights"] = res
        Path(result_file).write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")
        return

    if action == "train-export":
        img_a = _build_image_a(cfg, include_train_extras=bool(payload.get("run_train", False)))
        fn = worker_app.function(
            **_fn_options(
                gpu=cfg.modal.gpu,
                cpu=cfg.modal.train_cpu,
                memory_gib=cfg.modal.train_memory_gib,
                timeout_s=timeout_s,
                scaledown_window_s=cfg.modal.scaledown_window_s,
                image=img_a,
                vol=vol,
            )
        )(_remote_train_and_export)
        with worker_app.run():
            app_id = worker_app.app_id
            res = fn.remote(payload)
        res["app_id"] = app_id
        Path(result_file).write_text(json.dumps(res, indent=2) + "\n", encoding="utf-8")
        return

    if action == "eval":
        img_b = _build_image_b(cfg)
        fn = worker_app.function(
            **_fn_options(
                gpu=cfg.modal.gpu,
                cpu=cfg.modal.eval_cpu,
                memory_gib=cfg.modal.eval_memory_gib,
                timeout_s=timeout_s,
                scaledown_window_s=cfg.modal.scaledown_window_s,
                image=img_b,
                vol=vol,
            )
        )(_remote_serve_and_eval)
        with worker_app.run():
            app_id = worker_app.app_id
            res = fn.remote(payload)
        res["app_id"] = app_id
        Path(result_file).write_text(json.dumps(res, indent=2) + "\n", encoding="utf-8")
        return

    raise ValueError(f"Unknown modal_app action: {action!r}")
