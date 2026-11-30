"""Controlled apples-to-apples Competitor Arm: Official SGLang DSpark on Modal RTX-PRO-6000.

Runs the EXACT SAME workload as `/supermodal` Image B (`serve_eval.py`) against the
EXACT SAME staged `thinkingmachines/Inkling-2-Mini` weights on Modal Volume v2 `angelx-flare-cache`:
- Official `lmsysorg/sglang:inkling-2-mini` with `fa4` + all 4 `SGLANG_OPT_*` DSpark flags
- Same checksum-verified `angel` + `angel-sandbox` Linux x86_64 binaries
- Same cold-boot timer, same SSE C=1/C=4 probe, same 6 fixed-prefix logprobs, same 4 `angel --task-json` tasks
- Same Modal billing report reconciliation (`app_id`) and zero-idle-burn teardown (`scaledown_window=2`)
"""
from __future__ import annotations

import json
import os
import signal
import subprocess
import sys
import time
from contextlib import suppress
from pathlib import Path
from typing import Any

import modal

SUPERMODAL_ROOT = Path(__file__).resolve().parents[1]
PKG_ROOT = SUPERMODAL_ROOT / "supermodal"

if modal.is_local() and str(SUPERMODAL_ROOT) not in sys.path:
    sys.path.insert(0, str(SUPERMODAL_ROOT))
elif Path("/opt/supermodal_pkg").is_dir() and "/opt/supermodal_pkg" not in sys.path:
    sys.path.insert(0, "/opt/supermodal_pkg")

VOL_NAME = "angelx-flare-cache"
MODEL_DIR = "/vol/hf-models/thinkingmachines--Inkling-2-Mini@ed40e7da625f594f"
ANGELX_URL = "https://github.com/newjordan/angelX/releases/download/v0.2.87-pre.6/angelX-linux-x86_64.tar.gz"
ANGELX_TARBALL_SHA256 = "0128786018a70b3a3d7c30771f7493497a72d2241135ec779ee328b453b97d43"
ANGELX_BIN_SHA256 = "ba64c03913501ee5342125018fc2a6c92ddcfb8b1d807dd4fee7fddf6e2b6c2b"

app = modal.App("angelx-supermodal-rival-sglang")
vol = modal.Volume.from_name(VOL_NAME, version=2)

RIVAL_IMAGE = (
    modal.Image.from_registry("lmsysorg/sglang:inkling-2-mini")
    .entrypoint([])
    .run_commands(
        f"set -eu; "
        f"curl -fL --retry 3 -o /tmp/angelx.tar.gz '{ANGELX_URL}'; "
        f"echo '{ANGELX_TARBALL_SHA256}  /tmp/angelx.tar.gz' | sha256sum -c -; "
        f"mkdir -p /tmp/ax; tar -xzf /tmp/angelx.tar.gz -C /tmp/ax --strip-components=1; "
        f"install -Dm755 /tmp/ax/cockpit/target/release/angel /usr/local/bin/angel; "
        f"install -Dm755 /tmp/ax/cockpit/target/release/angel-sandbox /usr/local/bin/angel-sandbox; "
        f"echo '{ANGELX_BIN_SHA256}  /usr/local/bin/angel' | sha256sum -c -; "
        f"rm -rf /tmp/angelx.tar.gz /tmp/ax; "
        f"/usr/local/bin/angel --version"
    )
    .add_local_dir(PKG_ROOT, "/opt/supermodal_pkg/supermodal", ignore=["__pycache__", "*.pyc"])
)


@app.function(
    image=RIVAL_IMAGE,
    volumes={"/vol": vol},
    gpu="RTX-PRO-6000",
    cpu=(8.0, 8.0),
    memory=(65536, 65536),
    timeout=900,
    startup_timeout=180,
    single_use_containers=True,
    max_containers=1,
    scaledown_window=2,
    retries=0,
)
def run_sglang_dspark_arm() -> dict[str, Any]:
    sys.path.insert(0, "/opt/supermodal_pkg")
    from supermodal.workers.serve_eval import (
        _capture_fixed_logits,
        _port_free,
        _read_log_tail,
        _run_angelx_coding_suite,
        _run_throughput_probe,
        _wait_ready,
    )

    t_all = time.perf_counter()
    vol.reload()
    smi = subprocess.check_output(
        ["nvidia-smi", "--query-gpu=name,compute_cap,memory.total,driver_version", "--format=csv,noheader"],
        text=True,
    ).strip()

    port = 8000
    base_url = f"http://127.0.0.1:{port}"
    log_path = Path("/tmp/sglang-dspark.log")
    _port_free(port, 1.0)

    env = os.environ.copy()
    env.update(
        {
            "PYTORCH_CUDA_ALLOC_CONF": "expandable_segments:True",
            "SGLANG_OPT_INKLING2_VERIFY_REL_BIAS_KERNEL": "1",
            "SGLANG_OPT_DSV41_DSPARK_MID_FOLD": "1",
            "SGLANG_OPT_DSV41_DSPARK_PREPARE_INPUTS_ONCE": "1",
            "SGLANG_OPT_DSV41_DSPARK_SKIP_PREFILLED_INPUTS": "1",
            "ANGEL_BIN": "/usr/local/bin/angel",
            "ANGEL_SANDBOX_HELPER": "/usr/local/bin/angel-sandbox",
        }
    )

    cmd = [
        "python3",
        "-m",
        "sglang.launch_server",
        "--model-path",
        MODEL_DIR,
        "--tp",
        "1",
        "--ep",
        "1",
        "--attention-backend",
        "fa4",
        "--dtype",
        "bfloat16",
        "--page-size",
        "128",
        "--speculative-algorithm",
        "DSPARK",
        "--speculative-num-draft-tokens",
        "8",
        "--max-running-requests",
        "16",
        "--max-mamba-cache-size",
        "96",
        "--disable-multimodal",
        "--disable-prefill-cuda-graph",
        "--cuda-graph-max-bs-decode",
        "16",
        "--grammar-backend",
        "xgrammar",
        "--reasoning-parser",
        "inkling",
        "--tool-call-parser",
        "inkling2",
        "--host",
        "127.0.0.1",
        "--port",
        str(port),
    ]

    print("[rival-sglang] Booting official lmsysorg/sglang:inkling-2-mini DSpark (fa4 + 4 OPT flags)...", flush=True)
    with log_path.open("w", encoding="utf-8") as log_f:
        proc = subprocess.Popen(
            cmd,
            env=env,
            stdout=log_f,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )

    teardown_info: dict[str, Any] = {"sigterm_clean": False, "shutdown_secs": None}
    try:
        cold_boot_s, served_model = _wait_ready(proc, port, 420.0, log_path)
        print(f"[rival-sglang] SGLang DSpark READY in {cold_boot_s:.2f}s (model={served_model})", flush=True)

        logits_res = _capture_fixed_logits(base_url, served_model)
        probe_res = _run_throughput_probe(base_url, served_model, [1, 4])
        print(
            f"[rival-sglang] Throughput probe: {json.dumps({k: v['agg_tok_s'] for k, v in probe_res.items()})}",
            flush=True,
        )
        angelx_res = _run_angelx_coding_suite(base_url, served_model, limit=4, max_tokens=2048)
    finally:
        t_sd = time.perf_counter()
        with suppress(ProcessLookupError):
            os.killpg(proc.pid, signal.SIGTERM)
        try:
            proc.wait(timeout=15)
            teardown_info["sigterm_clean"] = True
        except subprocess.TimeoutExpired:
            with suppress(ProcessLookupError):
                os.killpg(proc.pid, signal.SIGKILL)
            with suppress(subprocess.TimeoutExpired):
                proc.wait(timeout=5)
        teardown_info["shutdown_secs"] = round(time.perf_counter() - t_sd, 3)

    c1 = probe_res["c1"]
    return {
        "arm_id": "competitor-sglang-dspark",
        "image": "lmsysorg/sglang:inkling-2-mini",
        "served_model": served_model,
        "gpu_smi": smi,
        "cold_boot_s": cold_boot_s,
        "teardown": teardown_info,
        "metrics": {
            "pass_at_1": angelx_res["pass_at_1"],
            "decode_tok_s": c1["mean_stream_tok_s"],
            "c1_agg_tok_s": c1["agg_tok_s"],
            "c4_agg_tok_s": probe_res["c4"]["agg_tok_s"],
            "ttft_p50_ms": c1["ttft_p50_ms"],
            "errors": sum(int(v["errors"]) for v in probe_res.values()),
            "runaways": sum(int(v["runaways"]) for v in probe_res.values()),
        },
        "throughput_probe": probe_res,
        "angelx_eval": angelx_res,
        "logits_captured": len(logits_res),
        "logits": logits_res,
        "timing": {"total_gpu_secs": round(time.perf_counter() - t_all, 2)},
        "log_tail": _read_log_tail(log_path, 2500).splitlines()[-25:],
    }


@app.local_entrypoint()
def main(out_path: str = "runs/rival_sglang_dspark.json") -> None:
    from supermodal.budget import app_cost_from_snapshot, billing_delta, billing_snapshot, estimate_burst_usd

    before = billing_snapshot("today")
    t0 = time.monotonic()
    res = run_sglang_dspark_arm.remote()
    wall_s = round(time.monotonic() - t0, 2)
    after = billing_snapshot("today")
    delta = billing_delta(before, after)
    app_id = app.app_id
    obs = app_cost_from_snapshot(after, app_id)

    receipt = {
        "app_id": app_id,
        "wall_s": wall_s,
        "gpu_active_s": res["timing"]["total_gpu_secs"],
        "estimated_usd": estimate_burst_usd("RTX-PRO-6000", 8, 64, res["timing"]["total_gpu_secs"]),
        "observed_app_usd": obs,
        "workspace_delta_usd": delta["delta_usd"],
        "result": {k: v for k, v in res.items() if k != "logits"},
    }
    p = Path(out_path)
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    logits_p = p.parent / "eval-logits" / "rival_sglang_dspark.json"
    logits_p.parent.mkdir(parents=True, exist_ok=True)
    logits_p.write_text(json.dumps(res["logits"], indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2))
