"""Image B worker: ultra-fast ZERO-PyTorch Helios (`flare run`) + `angelX` paired verifier.

Strictly Python stdlib ONLY (zero PyTorch, zero numpy, zero third-party packages).
Lifecycle:
  1. Reload Volume v2 & prepare signed SM120 runtime core (direct Volume v2 boot or NVMe fallback).
  2. Cold-boot native Rust `flare run` on 127.0.0.1:8000 with unattended trust flags and
     `--prefix-cache-memory 0 --prefix-cache-disk-limit 0`.
  3. Measure exact cold-start latency (`t_spawn -> /v1/models 200 OK`) and scrape Helios `/metrics`.
  4. Run paired verification:
     a) SSE throughput & latency probe across configured concurrency levels (`C=1`, `C=4`, ...).
     b) Fixed-prefix top-20 logprobs capture for zero-loss parity verification.
     c) Real `angel --task-json` coding verifier tasks in isolated workspaces graded by Python unit tests.
     d) Optional user-defined custom verifier command (`eval.dev_command` / `eval.heldout_command`).
  5. Scrape post-eval Helios `/metrics` delta.
  6. Clean `SIGTERM` process-group teardown of `flare` (verify port 8000 released).
  7. Persist receipt JSON on Volume v2 + `vol.commit()`.
"""
from __future__ import annotations

import concurrent.futures
import errno
import json
import os
import shlex
import shutil
import signal
import socket
import statistics
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from contextlib import contextmanager, suppress
from pathlib import Path
from typing import Any

from .trust_store import prepare_serve_core

FLARE_BIN = os.environ.get("FLARE_BIN", "/usr/local/bin/flare")
ANGEL_BIN = os.environ.get("ANGEL_BIN", "/usr/local/bin/angel")

_METRIC_COUNTERS = (
    "flare_speculative_rounds_total",
    "flare_speculative_gpu_nanoseconds_total",
    "flare_draft_request_rounds_total",
    "flare_accepted_draft_tokens_total",
)
_METRIC_GAUGES = (
    "flare_total_kv_pages",
    "flare_kv_page_tokens",
    "flare_total_kv_tokens",
)

# Built-in deterministic SSE probe prompts (dev / smoke)
SMOKE_PROMPTS = [
    {"id": "p01_algo", "prompt": "Write a concise Python function to compute the edit distance between two strings and state its time complexity.", "max_tokens": 256},
    {"id": "p02_systems", "prompt": "Explain in 4 crisp bullet points why CUDA graphs reduce host launch overhead during autoregressive LLM decode.", "max_tokens": 256},
    {"id": "p03_math", "prompt": "Solve 3x + 7 = 28 and show one verification step. Keep it brief.", "max_tokens": 128},
    {"id": "p04_rust", "prompt": "Write a tiny Rust function that merges two sorted Vec<i32> slices into one sorted Vec<i32>.", "max_tokens": 256},
]

# Fixed deterministic prefixes for zero-loss logit parity verification
LOGIT_PREFIXES = [
    {"name": "p_short_math", "prompt": "Compute 17 * 23 = "},
    {"name": "p_code_py", "prompt": "def fibonacci(n: int) -> int:\n    if n <= 1:\n        return "},
    {"name": "p_systems", "prompt": "In CUDA programming, shared memory is located on-chip inside each "},
    {"name": "p_json", "prompt": '{"status": "ok", "count": 42, "items": ["alpha", "'},
    {"name": "p_rust", "prompt": "fn binary_search(arr: &[i32], target: i32) -> Option<usize> {\n    let mut lo = 0;\n    let mut hi = "},
    {"name": "p_long_ctx", "prompt": ("Blackwell SM120 NVFP4 block-scaled tensor core scheduling and KV cache paging. " * 25) + "Summary:"},
]

# Built-in deterministic angelX coding verifier tasks (run via real `angel --task-json` against 127.0.0.1:8000!)
BUILTIN_ANGELX_TASKS = [
    {
        "id": "ax_rle_codec",
        "files": {
            "codec.py": (
                "def encode_rle(s: str) -> str:\n"
                "    raise NotImplementedError\n\n"
                "def decode_rle(s: str) -> str:\n"
                "    raise NotImplementedError\n"
            ),
            "test_codec.py": (
                "from codec import encode_rle, decode_rle\n"
                "def test_roundtrip():\n"
                "    for s in ['', 'a', 'aaabbc', 'zzzzzzzzzzxy', 'abbbbbba']:\n"
                "        enc = encode_rle(s)\n"
                "        assert decode_rle(enc) == s, f'failed for {s!r}: {enc!r}'\n"
                "    assert encode_rle('aaabbc') == 'a3b2c1'\n"
                "if __name__ == '__main__':\n"
                "    test_roundtrip()\n"
                "    print('ALL_TESTS_PASSED')\n"
            ),
        },
        "prompt": (
            "Implement `encode_rle(s)` and `decode_rle(s)` in `codec.py` so `python3 test_codec.py` passes. "
            "Format: each contiguous run of char `c` of length `k` encodes as `f'{c}{k}'` (empty string -> ''). "
            "Run `python3 test_codec.py` to verify, then stop."
        ),
        "grade_cmd": ["python3", "test_codec.py"],
    },
    {
        "id": "ax_interval_merge",
        "files": {
            "intervals.py": (
                "def merge_intervals(intervals: list[tuple[int, int]]) -> list[tuple[int, int]]:\n"
                "    raise NotImplementedError\n"
            ),
            "test_intervals.py": (
                "from intervals import merge_intervals\n"
                "assert merge_intervals([]) == []\n"
                "assert merge_intervals([(1, 3), (2, 6), (8, 10), (15, 18)]) == [(1, 6), (8, 10), (15, 18)]\n"
                "assert merge_intervals([(5, 7), (1, 4), (4, 5)]) == [(1, 7)]\n"
                "assert merge_intervals([(2, 3), (2, 2)]) == [(2, 3)]\n"
                "print('ALL_TESTS_PASSED')\n"
            ),
        },
        "prompt": (
            "Implement `merge_intervals` in `intervals.py` to merge all overlapping or touching `[start, end]` "
            "intervals sorted by start. Run `python3 test_intervals.py` to verify, then stop."
        ),
        "grade_cmd": ["python3", "test_intervals.py"],
    },
    {
        "id": "ax_lru_cache",
        "files": {
            "lru.py": (
                "class LRUCache:\n"
                "    def __init__(self, capacity: int):\n"
                "        raise NotImplementedError\n"
                "    def get(self, key: int) -> int:\n"
                "        raise NotImplementedError\n"
                "    def put(self, key: int, value: int) -> None:\n"
                "        raise NotImplementedError\n"
            ),
            "test_lru.py": (
                "from lru import LRUCache\n"
                "c = LRUCache(2)\n"
                "c.put(1, 10); c.put(2, 20)\n"
                "assert c.get(1) == 10\n"
                "c.put(3, 30)\n"
                "assert c.get(2) == -1\n"
                "c.put(4, 40)\n"
                "assert c.get(1) == -1 and c.get(3) == 30 and c.get(4) == 40\n"
                "c.put(3, 300)\n"
                "assert c.get(3) == 300\n"
                "print('ALL_TESTS_PASSED')\n"
            ),
        },
        "prompt": (
            "Implement O(1) `LRUCache` in `lru.py` (`get` returns `-1` if missing). "
            "Run `python3 test_lru.py` to verify, then stop."
        ),
        "grade_cmd": ["python3", "test_lru.py"],
    },
    {
        "id": "ax_topo_sort",
        "files": {
            "dag.py": (
                "def topo_sort(nodes: list[str], edges: list[tuple[str, str]]) -> list[str]:\n"
                "    '''Return deterministic lexicographically smallest topological order, or raise ValueError on cycle.'''\n"
                "    raise NotImplementedError\n"
            ),
            "test_dag.py": (
                "from dag import topo_sort\n"
                "assert topo_sort(['c', 'a', 'b'], [('a', 'c'), ('b', 'c')]) == ['a', 'b', 'c']\n"
                "assert topo_sort(['x', 'y', 'z'], [('z', 'x'), ('y', 'x')]) == ['y', 'z', 'x']\n"
                "try:\n"
                "    topo_sort(['a', 'b'], [('a', 'b'), ('b', 'a')])\n"
                "    raise AssertionError('expected ValueError on cycle')\n"
                "except ValueError:\n"
                "    pass\n"
                "print('ALL_TESTS_PASSED')\n"
            ),
        },
        "prompt": (
            "Implement `topo_sort(nodes, edges)` in `dag.py` returning the lexicographically smallest "
            "topological order (Kahn's algorithm with a min-heap) and raising `ValueError` on cycles. "
            "Run `python3 test_dag.py` to verify, then stop."
        ),
        "grade_cmd": ["python3", "test_dag.py"],
    },
]


def _port_free(port: int, timeout_s: float = 5.0) -> None:
    deadline = time.monotonic() + timeout_s
    with socket.socket() as sock:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        while True:
            try:
                sock.bind(("127.0.0.1", port))
                return
            except OSError as exc:
                if exc.errno != errno.EADDRINUSE or time.monotonic() >= deadline:
                    raise
                time.sleep(0.05)


@contextmanager
def _flare_server(cmd: list[str], env: dict[str, str], port: int, log_path: Path):
    _port_free(port, 0.5)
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
        yield proc, teardown_info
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
            teardown_info["sigterm_clean"] = False
        _port_free(port, 5.0)
        teardown_info["shutdown_secs"] = round(time.perf_counter() - t_sd, 3)


def _read_log_tail(log_path: Path, max_bytes: int = 4000) -> str:
    try:
        with log_path.open("rb") as f:
            size = f.seek(0, os.SEEK_END)
            f.seek(max(0, size - max_bytes))
            return f.read(max_bytes).decode("utf-8", errors="replace").strip()
    except OSError as exc:
        return f"(log unreadable: {exc})"


def _wait_ready(proc: subprocess.Popen[Any], port: int, timeout_s: float, log_path: Path) -> tuple[float, str]:
    t0 = time.perf_counter()
    while time.perf_counter() - t0 < timeout_s:
        if proc.poll() is not None:
            raise RuntimeError(
                f"flare exited early with rc={proc.returncode} before readiness:\n{_read_log_tail(log_path)}"
            )
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/v1/models", timeout=2.0) as resp:
                data = json.load(resp)
            model_id = data["data"][0]["id"]
            if model_id and proc.poll() is None:
                return round(time.perf_counter() - t0, 3), str(model_id)
        except Exception:  # noqa: BLE001
            pass
        time.sleep(0.15)
    raise TimeoutError(f"flare did not become ready on port {port} within {timeout_s}s:\n{_read_log_tail(log_path)}")


def _scrape_metrics(port: int) -> tuple[dict[str, int], dict[str, int]]:
    counters: dict[str, int] = {}
    gauges: dict[str, int] = {}
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/metrics", timeout=10) as resp:
            for line in resp.read().decode("utf-8", errors="replace").splitlines():
                if not line or line.startswith("#"):
                    continue
                series, _, val = line.partition(" ")
                name = series.partition("{")[0]
                if name in _METRIC_COUNTERS:
                    counters[series] = int(float(val))
                elif name in _METRIC_GAUGES:
                    gauges[name] = int(float(val))
    except Exception:  # noqa: BLE001
        pass
    return counters, gauges


def _metrics_delta(before: dict[str, int], after: dict[str, int]) -> dict[str, Any]:
    if not before or not after:
        return {}
    d = {k: after[k] - before[k] for k in before if k in after}
    rounds_name, ns_name = _METRIC_COUNTERS[:2]
    total_rounds = 0
    total_ns = 0
    for series, val in d.items():
        if series.startswith(rounds_name + "{"):
            labels = series[len(rounds_name) :]
            total_rounds += val
            total_ns += d.get(ns_name + labels, 0)
    dr = d.get("flare_draft_request_rounds_total", 0)
    acc = d.get("flare_accepted_draft_tokens_total", 0)
    return {
        "spec_rounds": total_rounds,
        "spec_gpu_rounds_per_sec": round(total_rounds * 1e9 / total_ns, 2) if total_ns > 0 else None,
        "draft_request_rounds": dr,
        "accepted_draft_tokens": acc,
        "mean_accepted_draft_tokens": round(acc / dr, 3) if dr > 0 else None,
    }


def _detect_runaway(text: str, min_unit: int = 16, min_repeats: int = 4) -> bool:
    if len(text) < min_unit * min_repeats:
        return False
    tail = text[-80 * min_repeats :]
    for u in range(min_unit, min(80, len(tail) // min_repeats) + 1):
        chunk = tail[-u:]
        if chunk.strip() and tail.endswith(chunk * min_repeats):
            return True
    return False


def _stream_chat(base_url: str, model: str, row: dict[str, Any], *, timeout_s: float = 120.0) -> dict[str, Any]:
    payload = {
        "model": model,
        "messages": [{"role": "user", "content": row["prompt"]}],
        "temperature": 0.0,
        "top_p": 1.0,
        "seed": 42,
        "max_tokens": int(row.get("max_tokens", 256)),
        "stream": True,
        "stream_options": {"include_usage": True},
    }
    req = urllib.request.Request(
        f"{base_url}/v1/chat/completions",
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    t0 = time.perf_counter()
    first_t: float | None = None
    chunk_times: list[float] = []
    parts: list[str] = []
    comp_tokens: int | None = None
    error: str | None = None
    done = False

    try:
        with urllib.request.urlopen(req, timeout=timeout_s) as resp:
            for raw_line in resp:
                line = raw_line.decode("utf-8", errors="replace").strip()
                if not line or not line.startswith("data:"):
                    continue
                data_s = line[5:].strip()
                if data_s == "[DONE]":
                    done = True
                    break
                ev = json.loads(data_s)
                if ev.get("error"):
                    raise ValueError(f"Server error: {ev['error']}")
                if ev.get("usage") and ev["usage"].get("completion_tokens") is not None:
                    comp_tokens = int(ev["usage"]["completion_tokens"])
                choices = ev.get("choices") or []
                if choices:
                    delta = choices[0].get("delta") or {}
                    piece = (delta.get("reasoning_content") or delta.get("reasoning") or "") + (delta.get("content") or "")
                    if piece:
                        now = time.perf_counter()
                        if first_t is None:
                            first_t = now
                        chunk_times.append(now)
                        parts.append(piece)
            if not done:
                raise ValueError("Stream closed before [DONE]")
    except Exception as exc:  # noqa: BLE001
        error = f"{type(exc).__name__}: {exc}"

    t1 = time.perf_counter()
    text = "".join(parts)
    tokens = comp_tokens if comp_tokens is not None else max(len(chunk_times), len(text.split()))
    ttft_ms = round((first_t - t0) * 1000.0, 2) if first_t is not None else None
    gen_s = max(1e-6, (t1 - first_t) if first_t is not None else (t1 - t0))
    tok_s = round(tokens / gen_s, 2) if error is None and tokens > 0 else 0.0
    itl_ms = None
    if len(chunk_times) >= 2:
        diffs = [(chunk_times[i] - chunk_times[i - 1]) * 1000.0 for i in range(1, len(chunk_times))]
        itl_ms = round(statistics.median(diffs), 2)
    return {
        "id": row["id"],
        "tokens": tokens,
        "wall_s": round(t1 - t0, 3),
        "ttft_ms": ttft_ms,
        "itl_p50_ms": itl_ms,
        "tok_s": tok_s,
        "runaway": _detect_runaway(text),
        "error": error,
    }


def _run_throughput_probe(base_url: str, model: str, concurrencies: list[int]) -> dict[str, Any]:
    results: dict[str, Any] = {}
    for c in concurrencies:
        # Tile prompts to at least `c` requests so C=8 / C=16 truly saturate concurrency
        n_reqs = max(len(SMOKE_PROMPTS), int(c))
        batch_prompts = [
            dict(SMOKE_PROMPTS[i % len(SMOKE_PROMPTS)], id=f"{SMOKE_PROMPTS[i % len(SMOKE_PROMPTS)]['id']}_r{i}")
            for i in range(n_reqs)
        ]
        t0 = time.perf_counter()
        if c == 1:
            rows = [_stream_chat(base_url, model, p) for p in batch_prompts]
        else:
            with concurrent.futures.ThreadPoolExecutor(max_workers=c) as ex:
                rows = list(ex.map(lambda p: _stream_chat(base_url, model, p), batch_prompts))
        wall_s = max(1e-6, time.perf_counter() - t0)
        ok_rows = [r for r in rows if r["error"] is None]
        tot_toks = sum(r["tokens"] for r in ok_rows)
        ttfts = [r["ttft_ms"] for r in ok_rows if r["ttft_ms"] is not None]
        itls = [r["itl_p50_ms"] for r in ok_rows if r["itl_p50_ms"] is not None]
        results[f"c{c}"] = {
            "concurrency": c,
            "prompts": len(rows),
            "errors": sum(1 for r in rows if r["error"] is not None),
            "runaways": sum(1 for r in rows if r["runaway"]),
            "total_tokens": tot_toks,
            "wall_s": round(wall_s, 3),
            "agg_tok_s": round(tot_toks / wall_s, 2),
            "mean_stream_tok_s": round(statistics.mean(r["tok_s"] for r in ok_rows), 2) if ok_rows else 0.0,
            "ttft_p50_ms": round(statistics.median(ttfts), 2) if ttfts else None,
            "ttft_p95_ms": round(sorted(ttfts)[max(0, int(0.95 * len(ttfts)) - 1)], 2) if ttfts else None,
            "itl_p50_ms": round(statistics.median(itls), 2) if itls else None,
            "error_samples": [r["error"] for r in rows if r["error"]][:2],
        }
    return results


def _capture_fixed_logits(base_url: str, model: str) -> list[dict[str, Any]]:
    out = []
    for p in LOGIT_PREFIXES:
        body = {
            "model": model,
            "prompt": p["prompt"],
            "max_tokens": 1,
            "temperature": 0.0,
            "seed": 1234,
            "logprobs": 20,
            "ignore_eos": True,
        }
        req = urllib.request.Request(
            f"{base_url}/v1/completions",
            data=json.dumps(body).encode("utf-8"),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=60) as resp:
                data = json.load(resp)
            lp = ((data.get("choices") or [{}])[0].get("logprobs") or {}).get("top_logprobs") or []
            top_lp = lp[0] if lp else {}
            out.append({"name": p["name"], "top_logprobs": top_lp, "error": None})
        except Exception as exc:  # noqa: BLE001
            out.append({"name": p["name"], "top_logprobs": {}, "error": f"{type(exc).__name__}: {exc}"})
    return out


def _run_angelx_coding_suite(base_url: str, model: str, limit: int = 4, max_tokens: int = 2048) -> dict[str, Any]:
    """Execute real `angel --task-json` agent sessions against 127.0.0.1:8000 and grade deterministically."""
    tasks = BUILTIN_ANGELX_TASKS[: max(1, min(limit, len(BUILTIN_ANGELX_TASKS)))]
    results = []
    passed = 0
    t_suite = time.perf_counter()

    for task in tasks:
        with tempfile.TemporaryDirectory(prefix=f"ax-{task['id']}-") as tmpdir:
            ws = Path(tmpdir) / "repo"
            home = Path(tmpdir) / "home"
            ws.mkdir(parents=True)
            home.mkdir(parents=True)
            for fname, content in task["files"].items():
                (ws / fname).write_text(content, encoding="utf-8")
            subprocess.run(["git", "init", "-q"], cwd=str(ws), check=True)
            subprocess.run(["git", "config", "user.email", "eval@supermodal.local"], cwd=str(ws), check=True)
            subprocess.run(["git", "config", "user.name", "supermodal"], cwd=str(ws), check=True)
            subprocess.run(["git", "add", "."], cwd=str(ws), check=True)
            subprocess.run(["git", "commit", "-q", "-m", "stub"], cwd=str(ws), check=True)

            env = os.environ.copy()
            env.update(
                {
                    "HOME": str(home),
                    "ANGEL_DRIVER": "openrouter",
                    "ANGEL_API_CLUBS": "openrouter",
                    "ANGEL_OPENROUTER_URL": f"{base_url}/v1",
                    "ANGEL_OPENROUTER_KEY": "supermodal-local",
                    "OPENROUTER_API_KEY": "supermodal-local",
                    "ANGEL_OPENROUTER_MODEL": model,
                    "ANGEL_OPENROUTER_MAX_TOKENS": str(max_tokens),
                    "ANGEL_HTTP_TIMEOUT": "120",
                    "ANGEL_HTTP_RETRIES": "1",
                    "ANGEL_TOOL_SCHEMA_PROFILE": "essential",
                    "ANGEL_PROJECT_DOC": "0",
                    "ANGEL_ALLOW_SOTA_DELEGATE": "0",
                    "ANGEL_MAX_HOPS": "16",
                    "ANGEL_TASK_WALL_SECS": "90",
                    "RUST_LOG": "warn",
                }
            )
            t_task = time.perf_counter()
            proc = subprocess.run(
                [
                    ANGEL_BIN,
                    "--yolo",
                    "--task-json",
                    "--workspace",
                    str(ws),
                    "--task-id",
                    task["id"],
                    "--max-hops",
                    "16",
                    "--deadline-secs",
                    "90",
                    task["prompt"],
                ],
                cwd=str(ws),
                env=env,
                capture_output=True,
                text=True,
                timeout=110,
            )
            agent_s = round(time.perf_counter() - t_task, 2)

            # Re-write pristine test file before grading so agent cannot alter tests
            for fname, content in task["files"].items():
                if fname.startswith("test_"):
                    (ws / fname).write_text(content, encoding="utf-8")

            grade = subprocess.run(
                task["grade_cmd"],
                cwd=str(ws),
                capture_output=True,
                text=True,
                timeout=20,
            )
            ok = grade.returncode == 0 and "ALL_TESTS_PASSED" in (grade.stdout or "")
            if ok:
                passed += 1

            envelope = None
            for line in reversed((proc.stdout or "").splitlines()):
                line = line.strip()
                if line.startswith("{") and line.endswith("}"):
                    try:
                        envelope = json.loads(line)
                        break
                    except json.JSONDecodeError:
                        pass

            results.append(
                {
                    "task_id": task["id"],
                    "passed": ok,
                    "agent_wall_s": agent_s,
                    "angel_rc": proc.returncode,
                    "grade_rc": grade.returncode,
                    "grade_tail": ((grade.stdout or "") + "\n" + (grade.stderr or "")).strip()[-300:],
                    "angel_stderr_tail": (proc.stderr or "").strip()[-300:] if not ok else "",
                    "turns": envelope.get("turns") if isinstance(envelope, dict) else None,
                    "tool_calls": envelope.get("tool_calls") if isinstance(envelope, dict) else None,
                }
            )
            print(
                f"[angelx-eval] {task['id']}: {'PASS' if ok else 'FAIL'} "
                f"(agent={agent_s}s, angel_rc={proc.returncode}, grade_rc={grade.returncode})",
                flush=True,
            )

    return {
        "passed": passed,
        "total": len(tasks),
        "pass_at_1": round(passed / max(1, len(tasks)), 4),
        "wall_s": round(time.perf_counter() - t_suite, 2),
        "tasks": results,
    }


def _run_custom_eval_command(
    cmd_str: str,
    base_url: str,
    model: str,
    timeout_s: int,
    verifier_blobs: dict[str, str] | None = None,
) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="sm-custom-eval-") as td:
        ws = Path(td)
        for rel, content in (verifier_blobs or {}).items():
            dest = ws / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(content, encoding="utf-8")
        out_file = ws / "eval_out.json"
        env = os.environ.copy()
        env.update(
            {
                "HYPERFLARE_URL": base_url,
                "OPENAI_BASE_URL": f"{base_url}/v1",
                "OPENAI_API_KEY": "supermodal-local",
                "HYPERFLARE_MODEL": model,
                "ANGEL_BIN": ANGEL_BIN,
                "EVAL_OUT": str(out_file),
            }
        )
        t0 = time.perf_counter()
        proc = subprocess.run(
            cmd_str,
            shell=True,
            cwd=str(ws),
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout_s,
        )
        parsed = None
        if out_file.is_file():
            parsed = json.loads(out_file.read_text(encoding="utf-8"))
        else:
            for line in reversed((proc.stdout or "").splitlines()):
                s = line.strip()
                if s.startswith("{") and s.endswith("}"):
                    try:
                        parsed = json.loads(s)
                        break
                    except json.JSONDecodeError:
                        pass
        return {
            "command": cmd_str,
            "returncode": proc.returncode,
            "wall_s": round(time.perf_counter() - t0, 2),
            "parsed": parsed,
            "stdout_tail": (proc.stdout or "").splitlines()[-20:],
            "stderr_tail": (proc.stderr or "").splitlines()[-20:],
        }


def run_serve_and_eval(
    *,
    vol_root: Path,
    run_id: str,
    tag: str,
    suite: str = "dev",
    draft_tokens: int = 7,
    fixed_drafts: bool = False,
    kv_memory_limit: str = "",
    extra_serve_args: str = "",
    run_throughput_probe: bool = True,
    concurrency_levels: list[int] | None = None,
    capture_logits: bool = True,
    run_angelx_tasks: bool = True,
    angelx_task_limit: int = 4,
    custom_command: str = "",
    verifier_blobs: dict[str, str] | None = None,
    server_ready_timeout_s: int = 120,
    eval_timeout_s: int = 420,
    max_tokens: int = 2048,
    direct_from_volume: bool = True,
    volume=None,
) -> dict[str, Any]:
    """Cold-boot Helios in lean Image B, run paired evals on 127.0.0.1:8000, tear down cleanly."""
    t_all = time.perf_counter()
    if volume is not None:
        volume.reload()

    manifest_path = vol_root / "flare-cache" / "exports" / f"{tag}.json"
    if not manifest_path.is_file():
        raise FileNotFoundError(f"No exported core manifest for tag={tag!r} at {manifest_path}")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    export_meta = manifest["export"]

    smi = subprocess.check_output(
        ["nvidia-smi", "--query-gpu=name,compute_cap,memory.total,driver_version", "--format=csv,noheader"],
        text=True,
    ).strip()

    core = prepare_serve_core(export_meta, direct_from_volume=direct_from_volume)
    port = 8000
    base_url = f"http://127.0.0.1:{port}"
    log_path = Path(f"/tmp/flare-{run_id}.log")
    trust_store_path = Path(f"/tmp/flare-{run_id}.trust.toml")

    cmd = [
        FLARE_BIN,
        "run",
        core["core_dir"],
        "--offline",
        "--core-cache",
        core["core_cache"],
        "--publisher-keys",
        core["publisher"],
        "--dangerously-approve-key",
        core["fingerprint"],
        "--dangerously-accept-publisher",
        "local-development",
        "--trust-store",
        str(trust_store_path),
        "--gpus",
        "0",
        "--host",
        "127.0.0.1",
        "--port",
        str(port),
        "--prefix-cache-memory",
        "0",
        "--prefix-cache-disk-limit",
        "0",
        "--embedding-table-storage",
        "ram",
    ]
    def _core_supports_mtp(entry_dir: Path, m_settings: dict[str, Any]) -> bool:
        if m_settings.get("mtp_only"):
            return True
        if "mtp_draft_tokens" in m_settings:
            return int(m_settings["mtp_draft_tokens"]) > 0
        # Inspect exported core metadata for speculative/draft graphs when manifest predates mtp_draft_tokens
        for meta_file in entry_dir.rglob("*.json"):
            try:
                txt = meta_file.read_text(encoding="utf-8", errors="ignore")
                if '"draft"' in txt or '"speculative"' in txt or "draft_tokens" in txt:
                    return True
            except OSError:
                continue
        return False

    if draft_tokens > 0 or (draft_tokens == 0 and _core_supports_mtp(Path(core["core_dir"]), manifest.get("settings", {}))):
        cmd.extend(["--mtp-draft-tokens", str(draft_tokens)])
    if fixed_drafts and draft_tokens > 0:
        cmd.append("--no-mtp-adaptive-verification")
    if kv_memory_limit.strip():
        cmd.append(f"--memory-limit={kv_memory_limit.strip()}")
    if extra_serve_args.strip():
        cmd.extend(shlex.split(extra_serve_args))

    mtp_args = [a for a in cmd if "mtp" in a] or (
        cmd[cmd.index("--mtp-draft-tokens") : cmd.index("--mtp-draft-tokens") + 2]
        if "--mtp-draft-tokens" in cmd
        else []
    )
    print(f"[supermodal-eval] Booting Helios ({core['mode']}): tag={tag}, draft={draft_tokens}, fixed={fixed_drafts}, mtp_cmd={mtp_args}", flush=True)

    probe_res: dict[str, Any] = {}
    logits_res: list[dict[str, Any]] = []
    angelx_res: dict[str, Any] = {}
    custom_res: dict[str, Any] | None = None
    kv_gauges: dict[str, int] = {}
    metrics_delta: dict[str, Any] = {}
    cold_boot_s = 0.0
    served_model = ""

    with _flare_server(cmd, os.environ.copy(), port, log_path) as (proc, teardown_info):
        cold_boot_s, served_model = _wait_ready(proc, port, server_ready_timeout_s, log_path)
        print(f"[supermodal-eval] Helios READY in {cold_boot_s:.2f}s (model={served_model})", flush=True)

        m_before, kv_gauges = _scrape_metrics(port)

        # Capture fixed-prefix logprobs FIRST on a clean prefix-cache state before timed probes
        if capture_logits:
            logits_res = _capture_fixed_logits(base_url, served_model)

        if run_throughput_probe:
            concs = concurrency_levels or [1, 4]
            probe_res = _run_throughput_probe(base_url, served_model, concs)
            print(f"[supermodal-eval] Throughput probe: {json.dumps({k: v['agg_tok_s'] for k, v in probe_res.items()})}", flush=True)

        if run_angelx_tasks:
            angelx_res = _run_angelx_coding_suite(base_url, served_model, limit=angelx_task_limit, max_tokens=max_tokens)

        if custom_command.strip():
            custom_res = _run_custom_eval_command(
                custom_command, base_url, served_model, eval_timeout_s, verifier_blobs=verifier_blobs
            )

        m_after, _ = _scrape_metrics(port)
        metrics_delta = _metrics_delta(m_before, m_after)

    # Aggregate headline metrics
    c1 = probe_res.get("c1") or next(iter(probe_res.values()), {})
    decode_tok_s = float(c1.get("mean_stream_tok_s", 0.0) or 0.0)
    ttft_p50_ms = c1.get("ttft_p50_ms")
    errors = sum(int(v.get("errors", 0)) for v in probe_res.values())
    runaways = sum(int(v.get("runaways", 0)) for v in probe_res.values())

    angelx_pass = float(angelx_res.get("pass_at_1", 0.0)) if angelx_res else None
    custom_pass = (
        float(custom_res["parsed"]["pass_at_1"])
        if (custom_res and isinstance(custom_res.get("parsed"), dict) and "pass_at_1" in custom_res["parsed"])
        else None
    )
    pass_at_1 = custom_pass if custom_pass is not None else (angelx_pass or 0.0)

    receipt = {
        "run_id": run_id,
        "tag": tag,
        "suite": suite,
        "served_model": served_model,
        "gpu_smi": smi,
        "serve_mode": core["mode"],
        "restore_secs": core["restore_secs"],
        "flare_cold_boot_s": cold_boot_s,
        "draft_tokens": draft_tokens,
        "fixed_drafts": fixed_drafts,
        "teardown": teardown_info,
        "metrics": {
            "pass_at_1": pass_at_1,
            "custom_pass_at_1": custom_pass,
            "angelx_pass_at_1": angelx_pass,
            "decode_tok_s": decode_tok_s,
            "ttft_p50_ms": ttft_p50_ms,
            "errors": errors,
            "runaways": runaways,
            "kv_gauges": kv_gauges,
            "helios_delta": metrics_delta,
        },
        "throughput_probe": probe_res,
        "angelx_eval": angelx_res,
        "custom_eval": custom_res,
        "logits": logits_res,
        "timing": {
            "total_gpu_secs": round(time.perf_counter() - t_all, 2),
        },
        "flare_log_tail": _read_log_tail(log_path, 2000).splitlines()[-25:],
    }

    rdir = vol_root / "receipts" / run_id
    rdir.mkdir(parents=True, exist_ok=True)
    (rdir / "eval.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    if volume is not None:
        volume.commit()
    return receipt
