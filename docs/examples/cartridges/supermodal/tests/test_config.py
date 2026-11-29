"""Unit tests for hypertuner.toml validation and hard constraints ($0 CPU)."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from supermodal.config import (
    build_scaffold_config,
    load_config,
    render_toml,
    validate_config,
)


class TestConfig(unittest.TestCase):
    def test_scaffold_roundtrip_inkling_and_gemma(self) -> None:
        for base, mode in (("thinkingmachines/Inkling-2-Mini", "inference"), ("google/gemma-4-E2B-it", "finetune")):
            cfg = build_scaffold_config(budget_usd=10.0, base_model=base, mode=mode)
            with tempfile.TemporaryDirectory() as td:
                p = Path(td) / "hypertuner.toml"
                p.write_text(render_toml(cfg), encoding="utf-8")
                loaded = load_config(p)
                self.assertEqual(loaded.model.base_id, base)
                self.assertEqual(loaded.modal.gpu, "RTX-PRO-6000")
                self.assertEqual(loaded.modal.volume_version, 2)
                self.assertEqual(loaded.hyperflare.sweep_autotune_effort, "off")

    def test_rejects_region_pinning(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "hypertuner.toml"
            p.write_text(
                'schema_version = 1\nname = "bad"\nmode = "inference"\n[modal]\nregion = "us-east"\n',
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "modal.region is forbidden"):
                load_config(p)

    def test_rejects_lock_gpu_clocks(self) -> None:
        cfg = build_scaffold_config()
        cfg.hyperflare.extra_export_args = "--verbose --lock-gpu-clocks"
        with self.assertRaisesRegex(ValueError, "lock-gpu-clocks"):
            validate_config(cfg)

    def test_rejects_non_off_sweep_autotune(self) -> None:
        cfg = build_scaffold_config()
        cfg.hyperflare.sweep_autotune_effort = "default"
        with self.assertRaisesRegex(ValueError, "sweep_autotune_effort"):
            validate_config(cfg)

    def test_rejects_volume_v1(self) -> None:
        cfg = build_scaffold_config()
        cfg.modal.volume_version = 1
        with self.assertRaisesRegex(ValueError, "volume_version"):
            validate_config(cfg)

    def test_rejects_unknown_gpu_or_excess_count(self) -> None:
        cfg = build_scaffold_config()
        cfg.modal.gpu = "RTX-PRO-6000:8"
        with self.assertRaises(ValueError):
            validate_config(cfg)

    def test_smoke_template_valid(self) -> None:
        tpl = Path(__file__).resolve().parents[1] / "templates" / "hypertuner.smoke.toml"
        cfg = load_config(tpl)
        self.assertEqual(cfg.budget.max_budget_usd, 10.0)
        self.assertEqual(cfg.modal.gpu, "RTX-PRO-6000")


if __name__ == "__main__":
    unittest.main()
