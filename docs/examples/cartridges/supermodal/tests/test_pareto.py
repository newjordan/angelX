"""Unit tests for Pareto frontier & zero-loss logit parity evaluator ($0 CPU)."""
from __future__ import annotations

import unittest

from supermodal.config import GoalConfig
from supermodal.pareto import compare_logits, evaluate_pareto


class TestParetoAndParity(unittest.TestCase):
    def test_compare_logits_exact_zero_loss(self) -> None:
        base = [{"name": "p1", "top_logprobs": {"A": -0.1, "B": -2.4}}]
        cand = [{"name": "p1", "top_logprobs": {"A": -0.1, "B": -2.4}}]
        res = compare_logits(base, cand)
        self.assertEqual(res["compared"], 1)
        self.assertEqual(res["top1_match_rate"], 1.0)
        self.assertEqual(res["max_abs_delta"], 0.0)
        self.assertEqual(res["max_kl"], 0.0)

    def test_zero_loss_gate_rejects_drifted_candidate(self) -> None:
        goal = GoalConfig(require_zero_loss_parity=True, max_logit_kl=0.01, min_top1_match=0.95)
        cand = {
            "tag": "drifted",
            "pass_at_1": 1.0,
            "decode_tok_s": 300.0,
            "errors": 0,
            "runaways": 0,
            "parity": {"compared": 6, "top1_match_rate": 0.5, "max_kl": 0.25},
        }
        decision = evaluate_pareto(cand, [], goal)
        self.assertFalse(decision["promoted"])
        self.assertIn("zero-loss", decision["reason"])

    def test_pareto_promotes_winner_and_rejects_dominated(self) -> None:
        goal = GoalConfig(primary_metric="pareto", min_tok_per_s=100.0)
        base = {"tag": "base", "pass_at_1": 0.5, "decode_tok_s": 160.0, "errors": 0, "runaways": 0}
        d0 = evaluate_pareto(base, [], goal)
        self.assertTrue(d0["promoted"])
        hist = [dict(base, pareto=d0)]

        worse = {"tag": "worse", "pass_at_1": 0.5, "decode_tok_s": 140.0, "errors": 0, "runaways": 0}
        self.assertFalse(evaluate_pareto(worse, hist, goal)["promoted"])

        faster = {"tag": "turbo", "pass_at_1": 0.75, "decode_tok_s": 240.0, "errors": 0, "runaways": 0}
        self.assertTrue(evaluate_pareto(faster, hist, goal)["promoted"])

    def test_anti_forgetting_retention_gate(self) -> None:
        goal = GoalConfig(primary_metric="pass_at_1")
        ctrl = {
            "tag": "base",
            "pass_at_1": 0.0,
            "custom_pass_at_1": 0.0,
            "angelx_pass_at_1": 1.0,
            "decode_tok_s": 92.7,
            "errors": 0,
            "runaways": 0,
        }
        d0 = evaluate_pareto(ctrl, [], goal)
        self.assertTrue(d0["promoted"])
        hist = [dict(ctrl, pareto=d0)]

        overfit = {
            "tag": "lora-overfit",
            "pass_at_1": 1.0,
            "custom_pass_at_1": 1.0,
            "angelx_pass_at_1": 0.0,
            "decode_tok_s": 94.0,
            "errors": 0,
            "runaways": 0,
        }
        d1 = evaluate_pareto(overfit, hist, goal)
        self.assertFalse(d1["promoted"])
        self.assertIn("anti-forgetting", d1["reason"])

        retained = {
            "tag": "lora-retained",
            "pass_at_1": 1.0,
            "custom_pass_at_1": 1.0,
            "angelx_pass_at_1": 1.0,
            "decode_tok_s": 94.0,
            "errors": 0,
            "runaways": 0,
        }
        d2 = evaluate_pareto(retained, hist, goal)
        self.assertTrue(d2["promoted"])

        # Even if a forgotten candidate existed in older history, a fully retained one is not dominated by it.
        legacy_hist = hist + [dict(overfit, decode_tok_s=95.0, pareto={"promoted": True})]
        self.assertTrue(evaluate_pareto(retained, legacy_hist, goal)["promoted"])

    def test_cost_per_improvement_and_harness_compare(self) -> None:
        import json
        import tempfile
        from pathlib import Path
        from supermodal.pareto import compare_harness_arms, compute_efficiency_metrics

        ctrl = {"tag": "baseline", "pass_at_1": 0.50, "decode_tok_s": 150.0, "ttft_p50_ms": 50.0}
        cand = {"tag": "turbo", "pass_at_1": 0.75, "decode_tok_s": 240.0, "ttft_p50_ms": 35.0}
        eff = compute_efficiency_metrics(cand, ctrl, cumulative_usd=2.50)
        self.assertEqual(eff["delta_pass_pts"], 25.0)
        self.assertEqual(eff["delta_tok_s_pct"], 60.0)
        self.assertAlmostEqual(eff["cost_per_pass_pt_usd"], 0.10, places=4)
        self.assertAlmostEqual(eff["pass_pts_per_usd"], 10.0, places=3)
        self.assertAlmostEqual(eff["speedup_pct_per_usd"], 24.0, places=3)

        with tempfile.TemporaryDirectory() as td:
            a1 = Path(td) / "supermodal"
            a2 = Path(td) / "rival"
            for arm, score, tok, bill in ((a1, 0.90, 250.0, 2.0), (a2, 0.70, 180.0, 4.0)):
                (arm / "runs").mkdir(parents=True)
                (arm / "runs" / "frontier.jsonl").write_text(
                    json.dumps({"tag": "baseline", "arm_id": arm.name, "pass_at_1": 0.50, "decode_tok_s": 150.0, "pareto": {"promoted": True}}) + "\n"
                    + json.dumps({"tag": "win", "arm_id": arm.name, "pass_at_1": score, "decode_tok_s": tok, "pareto": {"promoted": True}}) + "\n",
                    encoding="utf-8",
                )
                (arm / "runs" / "ledger.jsonl").write_text(
                    json.dumps({"run_id": "r1", "bill_usd": bill, "final_receipt": True}) + "\n",
                    encoding="utf-8",
                )
            ranked = compare_harness_arms([a2, a1])
            self.assertEqual(ranked["arms_compared"], 2)
            self.assertEqual(ranked["ranking"][0]["arm_id"], "supermodal")


if __name__ == "__main__":
    unittest.main()
