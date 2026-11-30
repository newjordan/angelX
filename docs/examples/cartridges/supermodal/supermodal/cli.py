"""Local Control Plane CLI and JSON-stdio dispatcher for `/supermodal` angelX plugin tools."""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

from .budget import (
    admit_burst,
    audit_workspace,
    find_modal_bin,
    find_modal_python,
    ledger_path_for,
    ledger_summary,
    reconcile_ledger,
    runs_dir_for,
)
from .config import (
    HypertunerConfig,
    build_scaffold_config,
    load_config,
    render_toml,
)
from .pareto import (
    compare_harness_arms,
    compare_logits,
    current_champion,
    frontier_path_for,
    load_frontier,
    record_frontier_entry,
)

PLUGIN_ROOT = Path(__file__).resolve().parent.parent
MODAL_APP_PATH = Path(__file__).resolve().parent / "modal_app.py"


def _resolve_config_path(raw: str | None) -> Path:
    ws = Path(os.environ.get("ANGEL_WORKSPACE", os.getcwd())).resolve()
    if not raw:
        return ws / "hypertuner.toml"
    p = Path(raw)
    return p if p.is_absolute() else (ws / p)


def _dispatch_modal(
    action: str,
    cfg_path: Path,
    payload: dict[str, Any],
    *,
    rec: dict[str, Any] | None = None,
) -> dict[str, Any]:
    import re as _re

    modal_py = find_modal_python()
    with tempfile.TemporaryDirectory(prefix=f"supermodal-{action}-") as td:
        p_file = Path(td) / "payload.json"
        r_file = Path(td) / "result.json"
        p_file.write_text(json.dumps(payload, indent=2), encoding="utf-8")

        cmd = [
            modal_py,
            "-m",
            "modal",
            "run",
            str(MODAL_APP_PATH),
            "--action",
            action,
            "--config-path",
            str(cfg_path),
            "--payload-file",
            str(p_file),
            "--result-file",
            str(r_file),
        ]
        # Stream Modal build/worker logs to stderr while scraping worker app_id
        # so even failed/aborted bursts bind their exact Modal app_id for billing reconciliation.
        app_ids: list[str] = []
        with subprocess.Popen(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
        ) as proc:
            assert proc.stdout is not None
            for line in proc.stdout:
                sys.stderr.write(line)
                sys.stderr.flush()
                for m in _re.findall(r"\b(ap-[A-Za-z0-9]{10,})\b", line):
                    if m not in app_ids:
                        app_ids.append(m)
                        if rec is not None:
                            # Second app_id is the worker app (first is the empty launcher app)
                            rec["app_id"] = app_ids[-1]
            rc = proc.wait()
        if rc != 0:
            raise RuntimeError(f"modal run {action} failed with exit code {rc}")
        if not r_file.is_file():
            raise RuntimeError(f"modal run {action} exited 0 without writing result file")
        return json.loads(r_file.read_text(encoding="utf-8"))


def cmd_init(args: dict[str, Any]) -> dict[str, Any]:
    cfg_path = _resolve_config_path(args.get("config"))
    if cfg_path.is_file() and not args.get("overwrite", False):
        cfg = load_config(cfg_path)
        return {
            "status": "validated_existing",
            "config_path": str(cfg_path),
            "config": cfg.to_dict(),
        }

    cfg = build_scaffold_config(
        name=cfg_path.parent.name or "angelx-rtx-hypertuner",
        budget_usd=float(args.get("budget_usd", 10.0)),
        goal=str(args.get("goal", "Maximize executable Pass@1 and SM120 tok/s with zero quality loss")),
        base_model=str(args.get("base_model", "thinkingmachines/Inkling-2-Mini")),
        mode=str(args.get("mode", "inference")),
        gpu=str(args.get("gpu", "RTX-PRO-6000")),
    )
    cfg_path.parent.mkdir(parents=True, exist_ok=True)
    cfg_path.write_text(render_toml(cfg), encoding="utf-8")
    return {
        "status": "created",
        "config_path": str(cfg_path),
        "config": cfg.to_dict(),
    }


def cmd_status(args: dict[str, Any]) -> dict[str, Any]:
    cfg_path = _resolve_config_path(args.get("config"))
    cfg = load_config(cfg_path)
    ledger = ledger_path_for(cfg)
    reconciled = None
    if args.get("reconcile"):
        reconciled = reconcile_ledger(ledger, for_range="this month")
    budget = ledger_summary(ledger, cfg.budget.max_budget_usd, cfg.budget.harden_reserve_ratio)
    frontier = load_frontier(frontier_path_for(cfg))
    champ = current_champion(cfg)
    out: dict[str, Any] = {
        "config_path": str(cfg_path),
        "mode": cfg.mode,
        "gpu": cfg.modal.gpu,
        "volume": f"{cfg.modal.volume_name} (v{cfg.modal.volume_version})",
        "model": f"{cfg.model.base_id}@{cfg.model.revision[:12]}",
        "budget": budget,
        "reconciled": reconciled,
        "frontier_count": len(frontier),
        "champion": champ,
        "recent_frontier": frontier[-5:],
    }
    if args.get("audit"):
        out["modal_audit"] = audit_workspace()
    return out


def cmd_provision(args: dict[str, Any]) -> dict[str, Any]:
    cfg_path = _resolve_config_path(args.get("config"))
    cfg = load_config(cfg_path)
    execute = bool(args.get("execute", False))
    stage = bool(args.get("stage_weights", True))
    cap = min(1.50, cfg.budget.max_burst_usd)

    with admit_burst(
        cfg,
        action="provision",
        tag="infra",
        phase="provision",
        gpu=None,
        cpu=cfg.modal.stage_cpu,
        memory_gib=cfg.modal.stage_memory_gib,
        cap_usd=cap,
        execute=execute,
    ) as rec:
        if rec["dry_run"]:
            return rec
        res = _dispatch_modal(
            "provision",
            cfg_path,
            {
                "safe_timeout_s": rec["safe_timeout_s"],
                "stage_weights": stage,
                "include_train_extras": bool(cfg.training.enabled),
            },
            rec=rec,
        )
        rec["app_id"] = res.get("app_id")
        rec["result"] = res
    return rec


def cmd_train_export(args: dict[str, Any]) -> dict[str, Any]:
    cfg_path = _resolve_config_path(args.get("config"))
    cfg = load_config(cfg_path)
    execute = bool(args.get("execute", False))
    tag = str(args.get("tag") or "baseline")
    run_train = bool(args["train"]) if "train" in args and args["train"] is not None else cfg.training.enabled
    effort = str(args.get("autotune_effort") or cfg.hyperflare.sweep_autotune_effort)
    phase = "harden" if effort in ("default", "audit") else "sweep"
    reuse_weights = bool(
        args["reuse_weights"]
        if "reuse_weights" in args and args["reuse_weights"] is not None
        else (not run_train and cfg.hyperflare.reuse_weights_on_inference_sweep)
    )

    patch_path_str = str(args.get("recipe_patch") or cfg.hyperflare.recipe_patch or "").strip()
    patch_text = None
    if patch_path_str:
        p = Path(patch_path_str)
        if not p.is_absolute():
            p = Path(cfg.workspace_dir) / p
        patch_text = p.read_text(encoding="utf-8")

    train_data_jsonl = None
    if run_train:
        td_str = str(args.get("train_data") or cfg.training.train_data)
        td_path = Path(td_str) if Path(td_str).is_absolute() else (Path(cfg.workspace_dir) / td_str)
        train_data_jsonl = td_path.read_text(encoding="utf-8")

    extra_args = str(args.get("extra_export_args") or cfg.hyperflare.extra_export_args or "")
    if "--lock-gpu-clocks" in extra_args:
        raise ValueError("Forbidden flag --lock-gpu-clocks cannot be used on Modal.")

    with admit_burst(
        cfg,
        action="train-export",
        tag=tag,
        phase=phase,
        gpu=cfg.modal.gpu,
        cpu=cfg.modal.train_cpu,
        memory_gib=cfg.modal.train_memory_gib,
        cap_usd=cfg.budget.max_burst_usd,
        execute=execute,
    ) as rec:
        if rec["dry_run"]:
            rec.update(
                {
                    "run_train": run_train,
                    "autotune_effort": effort,
                    "reuse_weights": reuse_weights,
                    "recipe_patch": patch_path_str or None,
                }
            )
            return rec

        payload = {
            "run_id": rec["run_id"],
            "safe_timeout_s": rec["safe_timeout_s"],
            "volume_name": cfg.modal.volume_name,
            "base_id": cfg.model.base_id,
            "revision": cfg.model.revision,
            "weight_format": cfg.model.weight_format,
            "tag": tag,
            "run_train": run_train,
            "training": cfg.training.__dict__,
            "train_data_jsonl": train_data_jsonl,
            "recipe_patch_text": patch_text,
            "autotune_effort": effort,
            "max_concurrency": cfg.hyperflare.max_concurrency,
            "prefill_chunk_size": cfg.hyperflare.prefill_chunk_size,
            "speculative_graph_budget": cfg.hyperflare.speculative_graph_budget,
            "compile_workers": cfg.hyperflare.compile_workers,
            "language_model_only": cfg.hyperflare.language_model_only,
            "mtp_only": cfg.hyperflare.mtp_only,
            "mtp_draft_tokens": cfg.hyperflare.mtp_draft_tokens,
            "no_compile": cfg.hyperflare.no_compile,
            "reuse_weights": reuse_weights,
            "extra_export_args": extra_args,
            "force_reexport": bool(args.get("force_reexport", False)),
        }
        res = _dispatch_modal("train-export", cfg_path, payload, rec=rec)
        rec["app_id"] = res.get("app_id")
        rec["gpu_active_s"] = (res.get("export") or {}).get("timing", {}).get("total_gpu_secs", rec.get("wall_s", 0))
        rec["result"] = res
    return rec


def _load_baseline_logits(cfg: HypertunerConfig, baseline_tag: str | None) -> list[dict[str, Any]] | None:
    if not baseline_tag:
        return None
    rdir = runs_dir_for(cfg) / "eval-logits"
    p = rdir / f"{baseline_tag}.json"
    if p.is_file():
        return json.loads(p.read_text(encoding="utf-8"))
    return None


def _save_logits(cfg: HypertunerConfig, tag: str, logits: list[dict[str, Any]]) -> None:
    if not logits:
        return
    rdir = runs_dir_for(cfg) / "eval-logits"
    rdir.mkdir(parents=True, exist_ok=True)
    (rdir / f"{tag}.json").write_text(json.dumps(logits, indent=2) + "\n", encoding="utf-8")


def cmd_eval(args: dict[str, Any]) -> dict[str, Any]:
    cfg_path = _resolve_config_path(args.get("config"))
    cfg = load_config(cfg_path)
    execute = bool(args.get("execute", False))
    tag = str(args.get("tag") or "baseline")
    suite = str(args.get("suite") or "dev")
    phase = "harden" if suite == "heldout" else "sweep"
    draft_tokens = int(
        args["draft_tokens"]
        if "draft_tokens" in args and args["draft_tokens"] is not None
        else cfg.hyperflare.mtp_draft_tokens
    )
    fixed_drafts = bool(
        args["fixed_drafts"]
        if "fixed_drafts" in args and args["fixed_drafts"] is not None
        else cfg.hyperflare.fixed_drafts
    )
    run_angelx = bool(
        args["run_angelx"]
        if "run_angelx" in args and args["run_angelx"] is not None
        else cfg.eval.run_angelx_tasks
    )
    capture_logits = bool(
        args["capture_logits"]
        if "capture_logits" in args and args["capture_logits"] is not None
        else cfg.eval.capture_logits
    )
    direct_from_volume = bool(args.get("direct_from_volume", True))
    custom_cmd = cfg.eval.heldout_command if suite == "heldout" else cfg.eval.dev_command
    cap = min(2.00, cfg.budget.max_burst_usd)

    with admit_burst(
        cfg,
        action="eval",
        tag=f"{tag}-{suite}",
        phase=phase,
        gpu=cfg.modal.gpu,
        cpu=cfg.modal.eval_cpu,
        memory_gib=cfg.modal.eval_memory_gib,
        cap_usd=cap,
        execute=execute,
    ) as rec:
        if rec["dry_run"]:
            rec.update(
                {
                    "tag": tag,
                    "suite": suite,
                    "draft_tokens": draft_tokens,
                    "fixed_drafts": fixed_drafts,
                    "direct_from_volume": direct_from_volume,
                }
            )
            return rec

        verifier_blobs: dict[str, str] = {}
        for rel in cfg.eval.verifier_files:
            vp = Path(rel) if Path(rel).is_absolute() else (Path(cfg.workspace_dir) / rel)
            verifier_blobs[rel] = vp.read_text(encoding="utf-8")

        payload = {
            "run_id": rec["run_id"],
            "safe_timeout_s": rec["safe_timeout_s"],
            "volume_name": cfg.modal.volume_name,
            "tag": tag,
            "suite": suite,
            "draft_tokens": draft_tokens,
            "fixed_drafts": fixed_drafts,
            "kv_memory_limit": str(args.get("kv_memory_limit") or cfg.hyperflare.kv_memory_limit or ""),
            "extra_serve_args": cfg.hyperflare.extra_serve_args,
            "run_throughput_probe": cfg.eval.run_throughput_probe,
            "concurrency_levels": cfg.eval.concurrency_levels,
            "capture_logits": capture_logits,
            "run_angelx_tasks": run_angelx,
            "angelx_task_limit": cfg.eval.angelx_task_limit,
            "custom_command": custom_cmd,
            "verifier_blobs": verifier_blobs,
            "server_ready_timeout_s": cfg.eval.server_ready_timeout_s,
            "eval_timeout_s": cfg.eval.eval_timeout_s,
            "max_tokens": cfg.eval.max_tokens,
            "direct_from_volume": direct_from_volume,
        }
        res = _dispatch_modal("eval", cfg_path, payload, rec=rec)
        rec["app_id"] = res.get("app_id")
        rec["gpu_active_s"] = (res.get("timing") or {}).get("total_gpu_secs", rec.get("wall_s", 0))

        # Save logits and compute zero-loss parity if baseline_tag is supplied
        logits = res.get("logits") or []
        _save_logits(cfg, tag, logits)
        baseline_tag = args.get("baseline_tag")
        parity = None
        if baseline_tag and baseline_tag != tag:
            base_logits = _load_baseline_logits(cfg, str(baseline_tag))
            if base_logits:
                parity = compare_logits(base_logits, logits)

        metrics = res.get("metrics") or {}
        b_now = ledger_summary(ledger_path_for(cfg), cfg.budget.max_budget_usd, cfg.budget.harden_reserve_ratio)
        cum_usd = round(b_now["spent_usd"] + float(rec.get("estimated_usd") or 0.0), 6)
        frontier_row = record_frontier_entry(
            cfg,
            {
                "run_id": rec["run_id"],
                "tag": tag,
                "suite": suite,
                "draft_tokens": draft_tokens,
                "fixed_drafts": fixed_drafts,
                "serve_mode": res.get("serve_mode"),
                "flare_cold_boot_s": res.get("flare_cold_boot_s"),
                "restore_secs": res.get("restore_secs"),
                "pass_at_1": metrics.get("pass_at_1", 0.0),
                "custom_pass_at_1": metrics.get("custom_pass_at_1"),
                "angelx_pass_at_1": metrics.get("angelx_pass_at_1"),
                "decode_tok_s": metrics.get("decode_tok_s", 0.0),
                "ttft_p50_ms": metrics.get("ttft_p50_ms"),
                "errors": metrics.get("errors", 0),
                "runaways": metrics.get("runaways", 0),
                "parity": parity,
                "estimated_usd": rec.get("estimated_usd"),
            },
            cumulative_usd=cum_usd,
        )
        # Strip bulky raw logits from stdout summary (still stored in runs/eval-logits/<tag>.json)
        res_compact = {k: v for k, v in res.items() if k != "logits"}
        res_compact["logits_captured"] = len(logits)
        res_compact["parity"] = parity
        res_compact["pareto"] = frontier_row["pareto"]
        res_compact["efficiency"] = frontier_row["efficiency"]
        rec["result"] = res_compact
    return rec


def cmd_promote(args: dict[str, Any]) -> dict[str, Any]:
    cfg_path = _resolve_config_path(args.get("config"))
    cfg = load_config(cfg_path)
    tag = args.get("tag")
    if not tag:
        champ = current_champion(cfg)
        if not champ:
            raise ValueError("No Pareto champion in runs/frontier.jsonl yet; pass --tag explicitly.")
        tag = str(champ["tag"])
    effort = str(args.get("autotune_effort") or cfg.hyperflare.final_autotune_effort)
    execute = bool(args.get("execute", False))

    promoted_tag = f"{tag}-final-{effort}"
    exp = cmd_train_export(
        {
            "config": str(cfg_path),
            "tag": promoted_tag,
            "train": False,
            "autotune_effort": effort,
            "execute": execute,
        }
    )
    ev = cmd_eval(
        {
            "config": str(cfg_path),
            "tag": promoted_tag,
            "baseline_tag": "baseline",
            "suite": "heldout",
            "execute": execute,
        }
    )
    return {"promoted_tag": promoted_tag, "export": exp, "heldout_eval": ev}


def cmd_teardown(args: dict[str, Any]) -> dict[str, Any]:
    cfg_path = _resolve_config_path(args.get("config"))
    cfg = load_config(cfg_path)
    ledger = ledger_path_for(cfg)
    reconciled = reconcile_ledger(ledger, for_range="this month")
    budget = ledger_summary(ledger, cfg.budget.max_budget_usd, cfg.budget.harden_reserve_ratio)

    synced = False
    if args.get("sync_receipts", True):
        modal_bin = find_modal_bin()
        dest = runs_dir_for(cfg) / "vol-receipts"
        dest.mkdir(parents=True, exist_ok=True)
        p = subprocess.run(
            [modal_bin, "volume", "get", cfg.modal.volume_name, "receipts", str(dest), "--force"],
            capture_output=True,
            text=True,
        )
        synced = p.returncode == 0

    vol_deleted = False
    if args.get("delete_volume", False):
        modal_bin = find_modal_bin()
        subprocess.run([modal_bin, "volume", "delete", cfg.modal.volume_name, "--yes"], check=True)
        vol_deleted = True

    audit = audit_workspace()
    return {
        "reconciled": reconciled,
        "budget": budget,
        "receipts_synced": synced,
        "volume_deleted": vol_deleted,
        "modal_audit": audit,
    }


def cmd_compare(args: dict[str, Any]) -> dict[str, Any]:
    raw_dirs = args.get("arm_dirs") or []
    if not raw_dirs:
        raise ValueError("compare requires arm_dirs (list of arm workspace directories)")
    ws = Path(os.environ.get("ANGEL_WORKSPACE", os.getcwd())).resolve()
    paths = [Path(d) if Path(d).is_absolute() else (ws / d) for d in raw_dirs]
    return compare_harness_arms(paths)


HANDLERS = {
    "init": cmd_init,
    "status": cmd_status,
    "provision": cmd_provision,
    "train-export": cmd_train_export,
    "eval": cmd_eval,
    "promote": cmd_promote,
    "teardown": cmd_teardown,
    "compare": cmd_compare,
}


def run_tool_stdin(action: str) -> int:
    """Entrypoint for angelX [[tools]]: reads JSON args from stdin, prints JSON result on stdout."""
    raw = sys.stdin.read().strip()
    args = json.loads(raw) if raw else {}
    if not isinstance(args, dict):
        raise ValueError("Tool arguments on stdin must be a JSON object")
    out = HANDLERS[action](args)
    print(json.dumps(out, indent=2))
    return 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="supermodal", description="angelX RTX Hypertuner CLI")
    ap.add_argument("--tool", choices=sorted(HANDLERS.keys()), help="Read JSON args from stdin for angelX tool mode")
    sub = ap.add_subparsers(dest="cmd")

    p_init = sub.add_parser("init")
    p_init.add_argument("--config", default=None)
    p_init.add_argument("--budget-usd", type=float, default=10.0)
    p_init.add_argument("--goal", default="Maximize executable Pass@1 and SM120 tok/s with zero quality loss")
    p_init.add_argument("--base-model", default="thinkingmachines/Inkling-2-Mini")
    p_init.add_argument("--mode", choices=("finetune", "inference", "joint"), default="inference")
    p_init.add_argument("--gpu", default="RTX-PRO-6000")
    p_init.add_argument("--overwrite", action="store_true")

    p_stat = sub.add_parser("status")
    p_stat.add_argument("--config", default=None)
    p_stat.add_argument("--reconcile", action="store_true")
    p_stat.add_argument("--audit", action="store_true")

    p_prov = sub.add_parser("provision")
    p_prov.add_argument("--config", default=None)
    p_prov.add_argument("--no-stage-weights", action="store_true")
    p_prov.add_argument("--execute", action="store_true")

    p_te = sub.add_parser("train-export")
    p_te.add_argument("--config", default=None)
    p_te.add_argument("--tag", default="baseline")
    p_te.add_argument("--train", action="store_true", default=None)
    p_te.add_argument("--no-train", action="store_true")
    p_te.add_argument("--train-data", default=None)
    p_te.add_argument("--recipe-patch", default=None)
    p_te.add_argument("--autotune-effort", choices=("off", "default", "audit"), default=None)
    p_te.add_argument("--reuse-weights", action="store_true", default=None)
    p_te.add_argument("--force-reexport", action="store_true")
    p_te.add_argument("--extra-export-args", default=None)
    p_te.add_argument("--execute", action="store_true")

    p_ev = sub.add_parser("eval")
    p_ev.add_argument("--config", default=None)
    p_ev.add_argument("--tag", default="baseline")
    p_ev.add_argument("--baseline-tag", default=None)
    p_ev.add_argument("--suite", choices=("smoke", "dev", "heldout"), default="dev")
    p_ev.add_argument("--draft-tokens", type=int, default=None)
    p_ev.add_argument("--fixed-drafts", action="store_true", default=None)
    p_ev.add_argument("--kv-memory-limit", default=None)
    p_ev.add_argument("--no-angelx", action="store_true")
    p_ev.add_argument("--no-logits", action="store_true")
    p_ev.add_argument("--copy-to-nvme", action="store_true")
    p_ev.add_argument("--execute", action="store_true")

    p_pr = sub.add_parser("promote")
    p_pr.add_argument("--config", default=None)
    p_pr.add_argument("--tag", default=None)
    p_pr.add_argument("--autotune-effort", choices=("default", "audit"), default="default")
    p_pr.add_argument("--execute", action="store_true")

    p_td = sub.add_parser("teardown")
    p_td.add_argument("--config", default=None)
    p_td.add_argument("--delete-volume", action="store_true")
    p_td.add_argument("--no-sync-receipts", action="store_true")

    p_cmp = sub.add_parser("compare")
    p_cmp.add_argument("arm_dirs", nargs="+", help="Harness arm directories to compare by Improvement per $")

    ns = ap.parse_args(argv)
    if ns.tool:
        return run_tool_stdin(ns.tool)
    if not ns.cmd:
        ap.print_help()
        return 2

    d = vars(ns).copy()
    cmd = d.pop("cmd")
    d.pop("tool", None)
    if cmd == "provision":
        d["stage_weights"] = not d.pop("no_stage_weights")
    elif cmd == "train-export":
        if d.pop("no_train", False):
            d["train"] = False
    elif cmd == "eval":
        if d.pop("no_angelx", False):
            d["run_angelx"] = False
        if d.pop("no_logits", False):
            d["capture_logits"] = False
        d["direct_from_volume"] = not d.pop("copy_to_nvme", False)
    elif cmd == "teardown":
        d["sync_receipts"] = not d.pop("no_sync_receipts")

    out = HANDLERS[cmd](d)
    print(json.dumps(out, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
