"""Unit tests for hard budget guardrails, reservations, and timeout math ($0 CPU)."""
from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from supermodal.budget import (
    admit_burst,
    compute_safe_timeout_s,
    container_hourly_usd,
    ledger_path_for,
    ledger_summary,
)
from supermodal.config import build_scaffold_config


class TestBudget(unittest.TestCase):
    def test_rtx_pro_6000_rate_and_timeout(self) -> None:
        hourly, gpus = container_hourly_usd("RTX-PRO-6000", cpu=16, memory_gib=128)
        self.assertEqual(gpus, 1)
        # 3.03 + 16*0.0473 + 128*0.008 = 4.8108
        self.assertAlmostEqual(hourly, 4.8108, places=3)
        timeout = compute_safe_timeout_s("RTX-PRO-6000", cap_usd=3.50, cpu=16, memory_gib=128)
        self.assertGreaterEqual(timeout, 90)
        self.assertLessEqual(timeout * hourly / 3600.0, 3.50)

    def test_dry_run_makes_zero_modal_calls(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            cfg = build_scaffold_config(budget_usd=5.0)
            cfg.workspace_dir = td
            with admit_burst(
                cfg,
                action="eval",
                tag="smoke",
                phase="sweep",
                gpu="RTX-PRO-6000",
                cpu=8,
                memory_gib=64,
                cap_usd=1.0,
                execute=False,
            ) as rec:
                self.assertTrue(rec["dry_run"])
                self.assertEqual(rec["burst_cap_usd"], 1.0)
            self.assertFalse(ledger_path_for(cfg).exists())

    def test_refuses_launch_when_projected_exceeds_budget(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            cfg = build_scaffold_config(budget_usd=4.0)
            cfg.budget.harden_reserve_ratio = 0.25  # sweep cap = $3.00
            cfg.workspace_dir = td
            ledger = ledger_path_for(cfg)
            ledger.write_text(
                json.dumps({"run_id": "r1", "phase": "sweep", "reserved_usd": 2.50}) + "\n",
                encoding="utf-8",
            )
            with mock.patch("supermodal.budget.reconcile_ledger", return_value={"settled_now": [], "still_pending": []}):
                with self.assertRaisesRegex(RuntimeError, "BUDGET_GUARD_STOP"):
                    with admit_burst(
                        cfg,
                        action="eval",
                        tag="r2",
                        phase="sweep",
                        gpu="RTX-PRO-6000",
                        cpu=8,
                        memory_gib=64,
                        cap_usd=1.00,
                        execute=True,
                    ):
                        pass

    def test_settled_receipt_releases_reservation_excess(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            ledger = Path(td) / "ledger.jsonl"
            rows = [
                {"run_id": "r1", "phase": "sweep", "reserved_usd": 3.00},
                {"run_id": "r1", "phase": "sweep", "bill_usd": 0.42, "final_receipt": True},
            ]
            ledger.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
            s = ledger_summary(ledger, max_budget_usd=10.0, harden_reserve_ratio=0.25)
            self.assertAlmostEqual(s["spent_usd"], 0.42, places=4)
            self.assertAlmostEqual(s["reserved_usd"], 0.0, places=4)
            self.assertAlmostEqual(s["remaining_total_usd"], 9.58, places=4)
            self.assertAlmostEqual(s["remaining_sweep_usd"], 7.08, places=4)


if __name__ == "__main__":
    unittest.main()
