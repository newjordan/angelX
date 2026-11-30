"""Hard budget guardrails, reservation ledger, and Modal billing reconciliation."""
from __future__ import annotations

import fcntl
import json
import math
import os
import shutil
import subprocess
import time
from contextlib import contextmanager
from datetime import datetime, timezone
from pathlib import Path
from typing import Any
from uuid import uuid4

from .config import (
    CPU_CORE_HOURLY_USD,
    MEM_GIB_HOURLY_USD,
    HypertunerConfig,
    parse_gpu_spec,
)


def now_utc() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def find_modal_bin() -> str:
    found = shutil.which("modal")
    if found:
        return found
    candidate = Path.home() / ".local" / "bin" / "modal"
    if candidate.is_file():
        return str(candidate)
    raise RuntimeError("`modal` CLI not found on PATH. Install with: uv tool install modal && modal setup")


def find_modal_python() -> str:
    uv_py = Path.home() / ".local" / "share" / "uv" / "tools" / "modal" / "bin" / "python"
    if uv_py.is_file():
        return str(uv_py)
    modal_bin = Path(find_modal_bin())
    try:
        first = modal_bin.read_text(encoding="utf-8", errors="ignore").splitlines()[0]
        if first.startswith("#!"):
            py = first[2:].strip().split()[0]
            if Path(py).is_file():
                return py
    except OSError:
        pass
    return shutil.which("python3") or "python3"


def container_hourly_usd(gpu: str | None, cpu: float, memory_gib: float) -> tuple[float, int]:
    if not gpu or gpu.lower() == "none":
        gpu_hr, gpus = 0.0, 0
    else:
        _, gpus, gpu_hr = parse_gpu_spec(gpu)
    overhead = cpu * CPU_CORE_HOURLY_USD + memory_gib * MEM_GIB_HOURLY_USD
    return round(gpu_hr + overhead, 4), gpus


def estimate_burst_usd(gpu: str | None, cpu: float, memory_gib: float, seconds: float) -> float:
    hourly, _ = container_hourly_usd(gpu, cpu, memory_gib)
    return round(hourly * (max(0.0, seconds) / 3600.0), 6)


def compute_safe_timeout_s(
    gpu: str | None,
    cap_usd: float,
    cpu: float,
    memory_gib: float,
    *,
    headroom: float = 0.90,
    max_timeout_s: int = 3600,
) -> int:
    if cap_usd <= 0:
        raise ValueError("cap_usd must be > 0")
    hourly, _ = container_hourly_usd(gpu, cpu, memory_gib)
    if hourly <= 0:
        raise ValueError("Container hourly rate must be > 0")
    secs = int(math.floor((cap_usd * headroom) / hourly * 3600.0))
    return max(90, min(max_timeout_s, secs))


def _run_modal_json(args: list[str]) -> Any:
    modal_bin = find_modal_bin()
    out = subprocess.check_output([modal_bin, *args, "--json"], text=True, stderr=subprocess.PIPE)
    return json.loads(out)


def billing_snapshot(for_range: str = "today") -> dict[str, Any]:
    rows = _run_modal_json(["billing", "report", "--for", for_range])
    by_key: dict[str, dict[str, Any]] = {}
    total = 0.0
    for r in rows:
        key = f"{r.get('object_id', '')}@{r.get('interval_start', '')}"
        cost = float(r.get("cost", 0.0))
        total += cost
        by_key[key] = {
            "object_id": r.get("object_id", ""),
            "description": r.get("description", ""),
            "interval_start": r.get("interval_start", ""),
            "cost": cost,
        }
    return {
        "timestamp_utc": now_utc(),
        "for_range": for_range,
        "total_usd": round(total, 6),
        "apps": by_key,
    }


def billing_delta(before: dict[str, Any], after: dict[str, Any]) -> dict[str, Any]:
    before_apps = before.get("apps", {})
    after_apps = after.get("apps", {})
    changed = []
    delta_total = 0.0
    for key, info in after_apps.items():
        prev = float(before_apps.get(key, {}).get("cost", 0.0))
        diff = round(float(info["cost"]) - prev, 6)
        if diff > 1e-6:
            delta_total += diff
            changed.append(
                {
                    "object_id": info["object_id"],
                    "description": info["description"],
                    "delta_usd": round(diff, 6),
                }
            )
    return {
        "before_utc": before.get("timestamp_utc"),
        "after_utc": after.get("timestamp_utc"),
        "delta_usd": round(delta_total, 6),
        "apps": changed,
    }


def app_cost_from_snapshot(snapshot: dict[str, Any], app_id: str | None) -> float:
    if not app_id:
        return 0.0
    return round(
        sum(float(v.get("cost", 0.0)) for v in snapshot.get("apps", {}).values() if v.get("object_id") == app_id),
        6,
    )


def runs_dir_for(cfg: HypertunerConfig) -> Path:
    d = Path(cfg.workspace_dir) / "runs"
    d.mkdir(parents=True, exist_ok=True)
    return d


def ledger_path_for(cfg: HypertunerConfig) -> Path:
    return runs_dir_for(cfg) / "ledger.jsonl"


def _append_jsonl(path: Path, row: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as f:
        f.write(json.dumps(row, sort_keys=True, allow_nan=False) + "\n")
        f.flush()
        os.fsync(f.fileno())


def read_ledger(ledger_path: Path) -> list[dict[str, Any]]:
    if not ledger_path.is_file():
        return []
    rows = []
    for line in ledger_path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line:
            rows.append(json.loads(line))
    return rows


def ledger_summary(
    ledger_path: Path,
    max_budget_usd: float,
    harden_reserve_ratio: float = 0.25,
) -> dict[str, Any]:
    rows = read_ledger(ledger_path)
    reservations: dict[str, dict[str, Any]] = {}
    settled: dict[str, float] = {}
    estimated_by_run: dict[str, float] = {}

    for row in rows:
        rid = row.get("run_id")
        if not rid:
            continue
        if "reserved_usd" in row:
            reservations[rid] = {
                "reserved_usd": float(row["reserved_usd"]),
                "phase": row.get("phase", "sweep"),
                "action": row.get("action", ""),
                "tag": row.get("tag", ""),
                "app_id": row.get("app_id"),
            }
        if row.get("app_id") and rid in reservations:
            reservations[rid]["app_id"] = row["app_id"]
        if "estimated_usd" in row:
            estimated_by_run[rid] = float(row["estimated_usd"])
        if row.get("final_receipt") and "bill_usd" in row:
            settled[rid] = float(row["bill_usd"])

    spent_usd = round(sum(settled.values()), 6)
    unsettled_reserved = round(
        sum(info["reserved_usd"] for rid, info in reservations.items() if rid not in settled), 6
    )
    unsettled_estimated = round(
        sum(estimated_by_run.get(rid, info["reserved_usd"]) for rid, info in reservations.items() if rid not in settled),
        6,
    )
    remaining_total = round(max_budget_usd - spent_usd - unsettled_reserved, 6)
    harden_reserve = round(max_budget_usd * harden_reserve_ratio, 6)
    sweep_cap = round(max_budget_usd - harden_reserve, 6)
    sweep_committed = round(
        sum(
            settled[rid] if rid in settled else info["reserved_usd"]
            for rid, info in reservations.items()
            if info.get("phase", "sweep") == "sweep"
        ),
        6,
    )
    remaining_sweep = round(min(remaining_total, sweep_cap - sweep_committed), 6)

    return {
        "ledger": str(ledger_path),
        "total_runs": len(reservations),
        "settled_runs": len(settled),
        "unsettled_runs": len(reservations) - len(settled),
        "max_budget_usd": round(max_budget_usd, 4),
        "harden_reserve_usd": round(harden_reserve, 4),
        "spent_usd": round(spent_usd, 6),
        "reserved_usd": round(unsettled_reserved, 6),
        "estimated_unsettled_usd": round(unsettled_estimated, 6),
        "remaining_total_usd": round(remaining_total, 6),
        "remaining_sweep_usd": round(remaining_sweep, 6),
        "ok": remaining_total > 0.0,
    }


def reconcile_ledger(ledger_path: Path, for_range: str = "this month") -> dict[str, Any]:
    """Match unsettled ledger runs by app_id against `modal billing report` and settle bills."""
    snap = billing_snapshot(for_range=for_range)
    rows = read_ledger(ledger_path)
    app_ids: dict[str, str] = {}
    already_settled: set[str] = set()
    est_costs: dict[str, float] = {}
    statuses: dict[str, str] = {}
    for row in rows:
        rid = row.get("run_id")
        if not rid:
            continue
        if row.get("app_id"):
            app_ids[rid] = str(row["app_id"])
        if row.get("final_receipt"):
            already_settled.add(rid)
        if "estimated_usd" in row:
            est_costs[rid] = float(row["estimated_usd"])
        if "status" in row:
            statuses[rid] = str(row["status"])

    settled_now = []
    still_pending = []
    for rid, app_id in app_ids.items():
        if rid in already_settled:
            continue
        billed = app_cost_from_snapshot(snap, app_id)
        if billed > 0.0:
            _append_jsonl(
                ledger_path,
                {
                    "run_id": rid,
                    "app_id": app_id,
                    "bill_usd": billed,
                    "final_receipt": True,
                    "reconciled_from": f"modal billing report --for {for_range}",
                    "timestamp_utc": now_utc(),
                },
            )
            settled_now.append({"run_id": rid, "app_id": app_id, "bill_usd": billed})
        else:
            still_pending.append({"run_id": rid, "app_id": app_id, "estimated_usd": est_costs.get(rid)})
    return {
        "snapshot_utc": snap["timestamp_utc"],
        "settled_now": settled_now,
        "still_pending": still_pending,
    }


@contextmanager
def admit_burst(
    cfg: HypertunerConfig,
    *,
    action: str,
    tag: str,
    phase: str,
    gpu: str | None,
    cpu: float,
    memory_gib: float,
    cap_usd: float,
    execute: bool,
):
    """Acquire exclusive ledger lock, verify budget headroom, reserve burst cap, and log receipts."""
    if phase not in ("sweep", "harden", "provision"):
        raise ValueError(f"Invalid phase {phase!r}")
    if cap_usd <= 0:
        raise ValueError("cap_usd must be > 0")
    hourly, gpus = container_hourly_usd(gpu, cpu, memory_gib)
    timeout_s = compute_safe_timeout_s(gpu, cap_usd, cpu, memory_gib)
    ledger = ledger_path_for(cfg)
    summary = ledger_summary(ledger, cfg.budget.max_budget_usd, cfg.budget.harden_reserve_ratio)

    if not execute:
        yield {
            "dry_run": True,
            "action": action,
            "tag": tag,
            "phase": phase,
            "gpu": gpu,
            "gpus": gpus,
            "cpu": cpu,
            "memory_gib": memory_gib,
            "container_hourly_usd": hourly,
            "burst_cap_usd": round(cap_usd, 4),
            "safe_timeout_s": timeout_s,
            "budget_before": summary,
        }
        return

    lock_path = ledger.with_suffix(".lock")
    with lock_path.open("a", encoding="utf-8") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        # Re-read under lock
        summary = ledger_summary(ledger, cfg.budget.max_budget_usd, cfg.budget.harden_reserve_ratio)
        # Check remaining budget (provision & sweep respect total; sweep also respects harden reserve)
        avail = summary["remaining_sweep_usd"] if phase == "sweep" else summary["remaining_total_usd"]
        if cap_usd > avail + 1e-6:
            # Try reconciling settled billing rows once before refusing
            reconcile_ledger(ledger, for_range="today")
            summary = ledger_summary(ledger, cfg.budget.max_budget_usd, cfg.budget.harden_reserve_ratio)
            avail = summary["remaining_sweep_usd"] if phase == "sweep" else summary["remaining_total_usd"]
        if cap_usd > avail + 1e-6:
            raise RuntimeError(
                f"BUDGET_GUARD_STOP: action={action} needs cap ${cap_usd:.2f}, "
                f"but only ${avail:.4f} available in {phase} "
                f"(spent=${summary['spent_usd']:.4f}, reserved=${summary['reserved_usd']:.4f}, "
                f"max=${cfg.budget.max_budget_usd:.2f})."
            )

        before = billing_snapshot("today")
        run_id = f"{datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S')}-{uuid4().hex[:8]}"
        rec: dict[str, Any] = {
            "dry_run": False,
            "run_id": run_id,
            "action": action,
            "tag": tag,
            "phase": phase,
            "gpu": gpu,
            "gpus": gpus,
            "cpu": cpu,
            "memory_gib": memory_gib,
            "container_hourly_usd": hourly,
            "reserved_usd": round(cap_usd, 4),
            "safe_timeout_s": timeout_s,
            "timestamp_utc": now_utc(),
            "before_billing_usd": before["total_usd"],
            "app_id": None,
        }
        _append_jsonl(
            ledger,
            {
                "run_id": run_id,
                "action": action,
                "tag": tag,
                "phase": phase,
                "gpu": gpu,
                "reserved_usd": round(cap_usd, 4),
                "timestamp_utc": rec["timestamp_utc"],
            },
        )

        t0 = time.monotonic()
        try:
            yield rec
            rec["status"] = "completed"
        except BaseException as exc:
            rec["status"] = "failed"
            rec["error"] = f"{type(exc).__name__}: {exc}"
            raise
        finally:
            wall_s = round(time.monotonic() - t0, 2)
            rec["wall_s"] = wall_s
            gpu_active_s = float(rec.get("gpu_active_s", wall_s))
            rec["estimated_usd"] = estimate_burst_usd(gpu, cpu, memory_gib, gpu_active_s)
            try:
                after = billing_snapshot("today")
                delta = billing_delta(before, after)
                obs_app = app_cost_from_snapshot(after, rec.get("app_id"))
                rec["after_billing_usd"] = after["total_usd"]
                rec["workspace_delta_usd"] = delta["delta_usd"]
                rec["observed_app_usd"] = obs_app
            except Exception as exc:  # noqa: BLE001
                obs_app = 0.0
                rec["billing_error"] = str(exc)

            close_row: dict[str, Any] = {
                "run_id": run_id,
                "action": action,
                "tag": tag,
                "phase": phase,
                "app_id": rec.get("app_id"),
                "status": rec["status"],
                "wall_s": wall_s,
                "gpu_active_s": gpu_active_s,
                "estimated_usd": rec["estimated_usd"],
                "observed_app_usd": obs_app,
                "timestamp_utc": now_utc(),
            }
            if obs_app > 0.0 and rec.get("app_id"):
                close_row["bill_usd"] = obs_app
                close_row["final_receipt"] = True
            _append_jsonl(ledger, close_row)

            receipt_dir = runs_dir_for(cfg) / "receipts"
            receipt_dir.mkdir(parents=True, exist_ok=True)
            (receipt_dir / f"{run_id}_{action}_{tag}.json").write_text(
                json.dumps(rec, indent=2) + "\n", encoding="utf-8"
            )
            rec["budget_after"] = ledger_summary(
                ledger, cfg.budget.max_budget_usd, cfg.budget.harden_reserve_ratio
            )


def audit_workspace() -> dict[str, Any]:
    apps = _run_modal_json(["app", "list"])
    containers = _run_modal_json(["container", "list"])
    volumes = _run_modal_json(["volume", "list"])
    today = billing_snapshot("today")
    active_apps = [
        a
        for a in apps
        if str(a.get("state") or a.get("State") or "").lower() not in ("stopped", "terminated")
    ]
    endpoints = [a for a in active_apps if int(a.get("web_endpoints") or a.get("Web endpoints") or 0) > 0]
    return {
        "timestamp_utc": now_utc(),
        "active_apps": len(active_apps),
        "total_apps": len(apps),
        "containers": len(containers),
        "endpoints": len(endpoints),
        "volumes": [v.get("Name", v.get("name", "")) for v in volumes],
        "today_usd": today["total_usd"],
        "clean_compute": len(active_apps) == 0 and len(containers) == 0 and len(endpoints) == 0,
    }
