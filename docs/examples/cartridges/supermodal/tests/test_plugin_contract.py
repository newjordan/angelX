"""End-to-end contract tests for angelX JSON-stdin/stdout plugin tools & Volume v2 trust helpers ($0 CPU)."""
from __future__ import annotations

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from supermodal.workers.trust_store import persist_signed_core, prepare_serve_core, probe_filesystem

PLUGIN_ROOT = Path(__file__).resolve().parents[1]


class TestPluginContract(unittest.TestCase):
    def test_init_and_status_stdin_tools(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            env = os.environ.copy()
            env["ANGEL_CARTRIDGE_DIR"] = str(PLUGIN_ROOT)
            env["ANGEL_WORKSPACE"] = td

            p1 = subprocess.run(
                [str(PLUGIN_ROOT / "bin" / "supermodal-init")],
                input=json.dumps({"budget_usd": 10.0, "base_model": "thinkingmachines/Inkling-2-Mini", "mode": "inference"}),
                text=True,
                capture_output=True,
                env=env,
                check=True,
            )
            out1 = json.loads(p1.stdout)
            self.assertEqual(out1["status"], "created")
            self.assertTrue((Path(td) / "hypertuner.toml").is_file())

            p2 = subprocess.run(
                [str(PLUGIN_ROOT / "bin" / "supermodal-train-export")],
                input=json.dumps({"tag": "dry", "execute": False}),
                text=True,
                capture_output=True,
                env=env,
                check=True,
            )
            out2 = json.loads(p2.stdout)
            self.assertTrue(out2["dry_run"])
            self.assertEqual(out2["gpu"], "RTX-PRO-6000")

    def test_trust_store_probe_and_hardlink_dedup(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            probe = probe_filesystem(root / "cores")
            self.assertTrue(probe["ok"])

            # Fake exported core + publisher profile
            entry = root / "src_entry"
            entry.mkdir()
            (entry / "model.safetensors").write_bytes(b"weights-bytes-0123456789")
            (entry / "meta.json").write_text('{"ok": true}', encoding="utf-8")
            pub = root / "development-publisher.json"
            pub.write_text(
                json.dumps([{"namespace": "local-development", "development": True, "public_key": list(range(32))}]),
                encoding="utf-8",
            )
            persisted = persist_signed_core(
                entry_dir=entry,
                publisher_path=pub,
                dest_dir=root / "bundles" / "v1",
                blob_pool=root / "blobs",
                use_hardlinks=True,
            )
            self.assertEqual(persisted["tree"]["files"], 2)
            direct = prepare_serve_core(persisted, direct_from_volume=True, local_scratch=root / "serve_a")
            self.assertEqual(direct["mode"], "direct_volume_v2")
            copied = prepare_serve_core(persisted, direct_from_volume=False, local_scratch=root / "serve_b")
            self.assertEqual(copied["mode"], "local_nvme_copy")


if __name__ == "__main__":
    unittest.main()
