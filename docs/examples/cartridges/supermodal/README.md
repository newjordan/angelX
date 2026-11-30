# SuperModal RTX Hypertuner (`/supermodal`)

An `angelX` plugin that turns serverless **Modal `RTX-PRO-6000` (96 GB Blackwell SM120)** GPUs + **NVIDIA Hyperflare** (`ignition` + native Rust `flare`/Helios) into a zero-idle-burn autonomous fine-tuning and inference-tuning loop.

Give `angelX` a hard USD budget and a model goal:

```text
/supermodal $5 optimize Inkling-2-Mini on SM120 with zero logit loss and verified angelX Pass@1
/supermodal $5 fine-tune google/gemma-4-E2B-it with LoRA SFT on my domain verifier without forgetting general coding
```

See [RESULTS.md](RESULTS.md) for the full empirical receipts, including:
- **Controlled 3-Engine Pure-Inference Speedup Study (`google/gemma-4-E2B-it` on SM120, `$3.95 / $5.00`):** `432.5 tok/s` C=1 (`4.75×` Stock Hyperflare, `1.96×` Official vLLM `cu130`, `2.09×` Official SGLang `latest-cu130`), `6.35s–10.45s` cold boot (`16.2×–26.6×` faster than vLLM), `$0.072/burst` (`69.5` vs `22.3` bursts/`$5`), and `3.08×` smaller serialized CUDA graphs via [`gemma4-sm120-v2.patch`](supermodal/patches/gemma4-sm120-v2.patch).
- **Controlled Head-to-Head (`Inkling-2-Mini` vs Official SGLang DSpark):** `15.2×` faster cold boot (`11.95s` vs `182.08s`), `7.35×` cheaper bursts (`$0.0403` vs `$0.2964`), `+56.9%` C=1 decode via [`inkling2-sm120-v6-exact.patch`](supermodal/patches/inkling2-sm120-v6-exact.patch), `99.46%` Volume v2 hardlink dedup, and closer logit parity (`mean_kl = 0.0168`).
- **End-to-End BF16 LoRA SFT + Anti-Forgetting Loop (`google/gemma-4-E2B-it`):** `0/16 → 16/16` unseen Pass@1 + `100%` `angelX` coding retention for `$0.2941` (`340 pts/$`).

## Install into `angelX`

From an `angelX` checkout:

```sh
angelX plugin link docs/examples/cartridges/supermodal
angelX plugin check docs/examples/cartridges/supermodal
```

Or once published in the registry:

```sh
angelX plugin install supermodal
```

Prerequisites:
- Python 3.11+
- Modal CLI authenticated (`uv tool install modal && modal setup`)
- Optional `HF_TOKEN` for gated Hugging Face models

## Architecture (3 Decoupled Planes)

1. **Local Control Plane (`$0` GPU burn):**
   - Minimal `hypertuner.toml` config (GPU tier, hard USD budget cap, base model, LoRA/GRPO settings, Hyperflare export flags, paired verifier command).
   - `fcntl`-locked `runs/ledger.jsonl` with pre-launch budget reservation, dynamic GPU timeout caps, and live `modal billing report` reconciliation.
   - Pareto frontier tracker (`runs/frontier.jsonl`) with zero-loss logit parity checks, anti-forgetting retention gates, Cost-per-Improvement (`$/+1pt Pass@1`, `$/+1% speedup`), and controlled multi-harness arm comparison (`supermodal_compare`).
   - 8 deferred `angelX` tools (`supermodal_init`, `supermodal_status`, `supermodal_provision`, `supermodal_train_export`, `supermodal_eval`, `supermodal_promote`, `supermodal_teardown`, `supermodal_compare`).

2. **Shared Persistence Plane (Modal Volume v2):**
   - Single persistent Modal Volume v2 (`version=2`) shared across CPU staging, Image A, and Image B.
   - Stores staged Hugging Face weights, persistent Ed25519 signing/publisher trust credentials (so headless `flare run` never prompts interactively), `shared-kernels.tar` Triton/b12x caches, hardlink-deduplicated SM120 runtime cores (`99.46%` deduplicated on inference sweeps; `59.4%` deduplicated across BF16 LoRA merges), compact LoRA adapters, and receipts.

3. **Two-Image Serverless Compute Plane (Modal `@app.function`):**
   - **Image A (`train-export`):** CUDA 13.2 + PyTorch + PEFT/LoRA/GRPO + `ignition` + `hyperflare-recipes` + gVisor `io_uring` `ENOSYS` patches.
   - **Image B (`serve-eval`):** Multi-stage `debian:trixie-slim` with **zero PyTorch** — stripped native Rust `flare` binary + checksum-verified Linux `x86_64` `angel` binary. Reloads Volume v2, cold-boots the precompiled SM120 core directly off Volume v2 (`11.95s–16.95s` cold boot on `Inkling-2-Mini` — `10.7×–15.2×` faster than SGLang DSpark), serves on `127.0.0.1:8000`, runs paired `angelX` coding verifiers + custom verifiers + SSE throughput probes + fixed-prefix logprobs parity + Helios `/metrics`, shuts down cleanly via `SIGTERM`, and scales to zero (`$0.04–$0.05` per eval burst).

## Hard Cost & Safety Guardrails

- **Default GPU:** `RTX-PRO-6000` (96 GB SM120), configurable in `hypertuner.toml`.
- **No regional pinning:** `modal.region` is rejected by the config validator (avoids regional price multipliers).
- **Standard `@app.function` bursts only:** `single_use_containers=True`, `max_containers=1`, `scaledown_window <= 60`, `retries=0` — never Modal Sandboxes, `modal deploy`, or web endpoints.
- **No `--lock-gpu-clocks`:** Rejected by config validator and runtime guard (`ignition` aborts on Modal without root clock-control).
- **Autotune discipline:** `--autotune-effort off` during iterative sweeps; `default`/`audit` reserved strictly for final `supermodal_promote`.
- **Hard budget guard:** Refuses to launch any burst if projected spend exceeds `budget.max_budget_usd` and reconciles against `modal billing report`.

## Controlled `$5`/Harness Evaluation

See [templates/controlled_study/README.md](templates/controlled_study/README.md) for running apples-to-apples `$5`/harness comparisons across optimization harnesses and ranking arms by **Improvement per Dollar** via `supermodal_compare`.

## Local Self-Test (`$0`)

```sh
python3 -m unittest discover -s tests -v
```
