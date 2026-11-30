"""Pareto frontier tracking and zero-loss logit parity evaluator."""
from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

from .config import GoalConfig, HypertunerConfig


def frontier_path_for(cfg: HypertunerConfig) -> Path:
    d = Path(cfg.workspace_dir) / "runs"
    d.mkdir(parents=True, exist_ok=True)
    return d / "frontier.jsonl"


def load_frontier(path: Path) -> list[dict[str, Any]]:
    if not path.is_file():
        return []
    rows = []
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line:
            rows.append(json.loads(line))
    return rows


def compare_logits(baseline_logits: list[dict[str, Any]], cand_logits: list[dict[str, Any]]) -> dict[str, Any]:
    """Compare fixed-prefix top-K logprobs between baseline and candidate (zero-loss parity check)."""
    by_name = {row["name"]: row for row in baseline_logits}
    compared = 0
    top1_matches = 0
    max_abs_delta = 0.0
    max_top1_lp_delta = 0.0
    kls: list[float] = []
    per_prefix = []

    for crow in cand_logits:
        name = crow["name"]
        brow = by_name.get(name)
        if not brow:
            continue
        compared += 1
        b_top = brow.get("top_logprobs") or {}
        c_top = crow.get("top_logprobs") or {}
        b_best = max(b_top.items(), key=lambda kv: kv[1])[0] if b_top else None
        c_best = max(c_top.items(), key=lambda kv: kv[1])[0] if c_top else None
        matched = b_best is not None and b_best == c_best
        if matched:
            top1_matches += 1

        top1_d = abs(float(b_top[b_best]) - float(c_top.get(b_best, -20.0))) if b_best is not None else 0.0
        max_top1_lp_delta = max(max_top1_lp_delta, top1_d)

        # Compute max abs delta on overlapping top tokens and symmetric truncated KL
        shared = set(b_top.keys()) & set(c_top.keys())
        local_max_d = 0.0
        for tok in shared:
            d = abs(float(b_top[tok]) - float(c_top[tok]))
            local_max_d = max(local_max_d, d)
        max_abs_delta = max(max_abs_delta, local_max_d)

        # Truncated KL(baseline || cand) over shared top-K support
        kl = 0.0
        if shared:
            bp = {t: math.exp(float(b_top[t])) for t in shared}
            cp = {t: math.exp(float(c_top[t])) for t in shared}
            bz = sum(bp.values()) or 1.0
            cz = sum(cp.values()) or 1.0
            for t in shared:
                p = bp[t] / bz
                q = max(cp[t] / cz, 1e-12)
                if p > 0:
                    kl += p * math.log(p / q)
        kl = max(0.0, kl)
        kls.append(kl)
        per_prefix.append(
            {
                "name": name,
                "top1_match": matched,
                "baseline_top1": b_best,
                "cand_top1": c_best,
                "top1_lp_delta": round(top1_d, 6),
                "max_abs_delta": round(local_max_d, 6),
                "kl": round(kl, 6),
            }
        )

    top1_rate = round(top1_matches / compared, 4) if compared else 0.0
    mean_kl = round(sum(kls) / len(kls), 6) if kls else 0.0
    max_kl = round(max(kls), 6) if kls else 0.0
    return {
        "compared": compared,
        "top1_matches": top1_matches,
        "top1_match_rate": top1_rate,
        "max_top1_lp_delta": round(max_top1_lp_delta, 6),
        "max_abs_delta": round(max_abs_delta, 6),
        "mean_kl": mean_kl,
        "max_kl": max_kl,
        "per_prefix": per_prefix,
    }


def _score_tuple(entry: dict[str, Any], goal: GoalConfig) -> tuple[float, float]:
    pass_at_1 = float(entry.get("pass_at_1", 0.0) or 0.0)
    tok_s = float(entry.get("decode_tok_s", 0.0) or 0.0)
    if goal.direction == "lower":
        pass_at_1 = -pass_at_1
    return pass_at_1, tok_s


def evaluate_pareto(
    candidate: dict[str, Any],
    history: list[dict[str, Any]],
    goal: GoalConfig,
) -> dict[str, Any]:
    """Decide whether candidate enters/advances the Pareto frontier."""
    errors = int(candidate.get("errors", 0) or 0)
    runaways = int(candidate.get("runaways", 0) or 0)
    if errors > 0 or runaways > 0:
        return {"promoted": False, "reason": f"Rejected: errors={errors}, runaways={runaways}"}

    # Zero-loss parity gate if required
    parity = candidate.get("parity")
    if goal.require_zero_loss_parity and parity and parity.get("compared", 0) > 0:
        if float(parity["top1_match_rate"]) < goal.min_top1_match:
            return {
                "promoted": False,
                "reason": (
                    f"Rejected zero-loss gate: top1_match_rate={parity['top1_match_rate']:.3f} "
                    f"< {goal.min_top1_match:.3f}"
                ),
            }
        if float(parity["max_kl"]) > goal.max_logit_kl:
            return {
                "promoted": False,
                "reason": f"Rejected zero-loss gate: max_kl={parity['max_kl']:.5f} > {goal.max_logit_kl:.5f}",
            }

    tok_s = float(candidate.get("decode_tok_s", 0.0) or 0.0)
    if goal.min_tok_per_s > 0 and tok_s < goal.min_tok_per_s:
        return {
            "promoted": False,
            "reason": f"Rejected throughput floor: {tok_s:.1f} tok/s < {goal.min_tok_per_s:.1f} tok/s",
        }

    # Anti-forgetting retention gate: when both a custom verifier AND angelX general coding tasks
    # run together, refuse candidates that drop below the control baseline's angelX coding retention!
    kept = [h for h in history if h.get("pareto", {}).get("promoted")]
    if kept and candidate.get("custom_pass_at_1") is not None and candidate.get("angelx_pass_at_1") is not None:
        base_ax = kept[0].get("angelx_pass_at_1")
        if base_ax is not None and float(candidate["angelx_pass_at_1"]) + 1e-6 < float(base_ax):
            return {
                "promoted": False,
                "reason": (
                    f"Rejected anti-forgetting gate: angelX retention dropped "
                    f"{float(base_ax):.2f} -> {float(candidate['angelx_pass_at_1']):.2f}"
                ),
            }

    if not kept:
        return {"promoted": True, "reason": "Initial Pareto baseline"}

    c_q, c_s = _score_tuple(candidate, goal)
    c_ax = candidate.get("angelx_pass_at_1")
    # Check if strictly dominated by any existing kept point
    for prev in kept:
        # An older candidate with worse general coding retention can never dominate a better-retained one.
        p_ax = prev.get("angelx_pass_at_1")
        if c_ax is not None and p_ax is not None and float(c_ax) > float(p_ax) + 1e-6:
            continue
        p_q, p_s = _score_tuple(prev, goal)
        if p_q >= c_q and p_s >= c_s and (p_q > c_q or p_s > c_s):
            return {
                "promoted": False,
                "reason": f"Dominated by {prev.get('tag')} (q={p_q:.4f}, tok/s={p_s:.1f} vs q={c_q:.4f}, tok/s={c_s:.1f})",
            }

    if goal.primary_metric == "pass_at_1":
        best_q = max(_score_tuple(h, goal)[0] for h in kept)
        if c_q > best_q:
            return {"promoted": True, "reason": f"New best Pass@1 ({c_q:.4f} > {best_q:.4f})"}
        return {"promoted": True, "reason": f"Pareto-nondominated at tok/s={c_s:.1f}"}
    if goal.primary_metric == "tok_per_s":
        best_s = max(_score_tuple(h, goal)[1] for h in kept)
        if c_s > best_s:
            return {"promoted": True, "reason": f"New best tok/s ({c_s:.1f} > {best_s:.1f})"}
        return {"promoted": True, "reason": f"Pareto-nondominated at q={c_q:.4f}"}
    return {"promoted": True, "reason": f"Advances Pareto frontier (q={c_q:.4f}, tok/s={c_s:.1f})"}


def compute_efficiency_metrics(
    candidate: dict[str, Any],
    control: dict[str, Any] | None,
    cumulative_usd: float,
) -> dict[str, Any]:
    """Compute scientific cost-per-improvement & improvement-per-dollar metrics vs Control."""
    spend = max(0.0, float(cumulative_usd or 0.0))
    c_pass = float(candidate.get("pass_at_1", 0.0) or 0.0)
    c_tok = float(candidate.get("decode_tok_s", 0.0) or 0.0)
    c_ttft = candidate.get("ttft_p50_ms")

    if not control:
        return {
            "is_control_baseline": True,
            "cumulative_usd": round(spend, 6),
            "delta_pass_at_1": 0.0,
            "delta_pass_pts": 0.0,
            "delta_tok_s": 0.0,
            "delta_tok_s_pct": 0.0,
            "delta_ttft_ms": 0.0,
            "cost_per_pass_pt_usd": None,
            "cost_per_1pct_speedup_usd": None,
            "pass_pts_per_usd": None,
            "speedup_pct_per_usd": None,
            "tok_s_gain_per_usd": None,
        }

    b_pass = float(control.get("pass_at_1", 0.0) or 0.0)
    b_tok = float(control.get("decode_tok_s", 0.0) or 0.0)
    b_ttft = control.get("ttft_p50_ms")

    d_pass = round(c_pass - b_pass, 4)
    d_pass_pts = round(d_pass * 100.0, 2)
    d_tok = round(c_tok - b_tok, 2)
    d_tok_pct = round((d_tok / b_tok) * 100.0, 2) if b_tok > 0 else 0.0
    d_ttft = round(float(c_ttft) - float(b_ttft), 2) if (c_ttft is not None and b_ttft is not None) else None

    return {
        "is_control_baseline": False,
        "control_tag": control.get("tag"),
        "cumulative_usd": round(spend, 6),
        "delta_pass_at_1": d_pass,
        "delta_pass_pts": d_pass_pts,
        "delta_tok_s": d_tok,
        "delta_tok_s_pct": d_tok_pct,
        "delta_ttft_ms": d_ttft,
        "cost_per_pass_pt_usd": round(spend / d_pass_pts, 4) if (d_pass_pts > 0 and spend > 0) else None,
        "cost_per_1pct_speedup_usd": round(spend / d_tok_pct, 4) if (d_tok_pct > 0 and spend > 0) else None,
        "pass_pts_per_usd": round(d_pass_pts / spend, 3) if spend > 0 else None,
        "speedup_pct_per_usd": round(d_tok_pct / spend, 3) if spend > 0 else None,
        "tok_s_gain_per_usd": round(d_tok / spend, 3) if spend > 0 else None,
    }


def record_frontier_entry(
    cfg: HypertunerConfig,
    entry: dict[str, Any],
    *,
    cumulative_usd: float = 0.0,
) -> dict[str, Any]:
    path = frontier_path_for(cfg)
    history = load_frontier(path)
    control = next((h for h in history if h.get("tag") == "baseline"), history[0] if history else None)
    decision = evaluate_pareto(entry, history, cfg.goal)
    efficiency = compute_efficiency_metrics(entry, control if history else None, cumulative_usd)
    row = dict(
        entry,
        arm_id=cfg.experiment.arm_id,
        pareto=decision,
        efficiency=efficiency,
    )
    with path.open("a", encoding="utf-8") as f:
        f.write(json.dumps(row, sort_keys=True) + "\n")
    return row


def compare_harness_arms(arm_dirs: list[Path]) -> dict[str, Any]:
    """Compare controlled multi-harness runs (e.g. $5/harness) by Improvement per $."""
    arms = []
    for d in arm_dirs:
        f_path = d / "runs" / "frontier.jsonl"
        l_path = d / "runs" / "ledger.jsonl"
        rows = load_frontier(f_path)
        if not rows:
            continue
        control = next((r for r in rows if r.get("tag") == "baseline"), rows[0])
        promoted = [r for r in rows if r.get("pareto", {}).get("promoted")]
        best = max(
            promoted or rows,
            key=lambda r: (float(r.get("pass_at_1", 0.0)), float(r.get("decode_tok_s", 0.0))),
        )
        # Reconciled spend from ledger
        spent = 0.0
        if l_path.is_file():
            for line in l_path.read_text(encoding="utf-8").splitlines():
                if not line.strip():
                    continue
                lr = json.loads(line)
                if lr.get("final_receipt") and "bill_usd" in lr:
                    spent += float(lr["bill_usd"])
        eff = compute_efficiency_metrics(best, control, spent)
        arms.append(
            {
                "arm_dir": str(d),
                "arm_id": best.get("arm_id") or d.name,
                "rounds": len(rows),
                "best_tag": best.get("tag"),
                "control_pass_at_1": control.get("pass_at_1", 0.0),
                "best_pass_at_1": best.get("pass_at_1", 0.0),
                "control_tok_s": control.get("decode_tok_s", 0.0),
                "best_tok_s": best.get("decode_tok_s", 0.0),
                "cold_boot_s": best.get("flare_cold_boot_s"),
                "spent_usd": round(spent, 4),
                "efficiency": eff,
            }
        )
    arms.sort(
        key=lambda a: (
            float(a["efficiency"].get("pass_pts_per_usd") or 0.0),
            float(a["efficiency"].get("speedup_pct_per_usd") or 0.0),
        ),
        reverse=True,
    )
    return {"arms_compared": len(arms), "ranking": arms}


def current_champion(cfg: HypertunerConfig) -> dict[str, Any] | None:
    rows = [r for r in load_frontier(frontier_path_for(cfg)) if r.get("pareto", {}).get("promoted")]
    if not rows:
        return None
    if cfg.goal.primary_metric == "tok_per_s":
        return max(rows, key=lambda r: (float(r.get("decode_tok_s", 0.0)), float(r.get("pass_at_1", 0.0))))
    return max(rows, key=lambda r: (float(r.get("pass_at_1", 0.0)), float(r.get("decode_tok_s", 0.0))))
