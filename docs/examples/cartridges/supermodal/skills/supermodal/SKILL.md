---
name: supermodal
description: Autonomous Tinker-on-Modal RTX Hypertuner powered by Modal RTX-PRO-6000 bursts and NVIDIA Hyperflare (ignition + native Rust Helios). Sets a hard USD budget and model goal, then runs zero-idle-burn SFT/GRPO fine-tuning and inference-recipe optimization loops with angelX paired verification.
---

# `/supermodal` — angelX RTX Hypertuner Playbook

You are operating the **SuperModal RTX Hypertuner** plugin inside `angelX`. Your mission is to deliver maximum verified model quality (`Pass@1` / behavioral verifier score, zero-loss logit parity where lossless is required) AND maximum serving efficiency (`tok/s`, cold-start latency, `$/round`) within a **strict USD budget cap**, with **zero idle GPU burn**.

All plugin tools (`supermodal_init`, `supermodal_status`, `supermodal_provision`, `supermodal_train_export`, `supermodal_eval`, `supermodal_promote`, `supermodal_teardown`) are deferred — discover them via `tool_search` if not yet loaded. The unified CLI is `${ANGEL_CARTRIDGE_DIR}/bin/supermodal-cli`.

## Hard Invariants (Never Violate)
1. **Zero idle GPU burn:** Do ALL planning, diff inspection, data curation, failure analysis, and config mutation locally (`$0`). Dispatch Modal GPUs ONLY for bounded `@app.function` bursts that immediately scale to zero (`scaledown_window=2`).
2. **Hard budget ceiling:** Always check `supermodal_status` before launching a paid burst. Never exceed `budget.max_budget_usd`. Preserve `budget.harden_reserve_ratio` (default 25%) strictly for final `--autotune-effort default` export + untouched held-out evaluation.
3. **No Modal region pinning, no Sandboxes, no `--lock-gpu-clocks`:** Enforced automatically by `supermodal/config.py`; never bypass.
4. **Fast sweeps vs. final promotion:** Use `--autotune-effort off` during iterative sweeps; reserve `--autotune-effort default` or `audit` strictly for `supermodal_promote`. When sweeping only inference recipes/MTP/graph settings without weight changes, set `reuse_weights: true` to avoid re-copying static weights on Volume v2.
5. **Strict train / dev / held-out isolation (Tinker discipline):**
   - Never train SFT or run GRPO rollouts on any task/prompt in the held-out suite.
   - Keep `dev` for iterative rounds; open `heldout` ONLY once in `supermodal_promote`.
   - Every candidate must be verified with executable checks (and logit top-1/KL parity in lossless inference-tuning mode).

## Execution Loop

### Phase 0 — Scope & Initialize (`$0`)
1. Extract the user's **USD budget** and **model goal** from their `/supermodal` prompt.
2. Call `supermodal_init` to create or validate `hypertuner.toml`.
3. Inspect existing datasets, verifiers, and held-out splits in the workspace. If building a Tinker-style fine-tuning loop, construct/verify strictly disjoint `train`, `dev`, and `heldout` splits locally and verify every verifier runs cleanly at `$0`.

### Phase 1 — Provision & Baseline
1. Call `supermodal_provision` (`execute: true`) to create Volume v2 (`angelx-flare-cache`), build/verify Image A (`train-export`) and lean Image B (`serve-eval`), and stage base HF weights on CPU.
2. Export the starting baseline core with `supermodal_train_export` (`tag: "baseline"`, `train: false`, `autotune_effort: "off"`, `execute: true`).
3. Measure the exact baseline with `supermodal_eval` (`tag: "baseline"`, `suite: "dev"`, `execute: true`). Record baseline `Pass@1`, `decode_tok_s`, `ttft_p50_ms`, `flare_cold_boot_s`, and exact `$/round`.

### Phase 2 — Autonomous Outer Hypertuning Loop
Repeat until target goal is met, `max_rounds` reached, or remaining budget hits the hardening reserve:
1. **Diagnose locally (`$0`):** Read the previous round's failure traces, verifier errors, `angel --task-json` transcripts, and Helios `/metrics` counters (`mean_accepted_draft_tokens`, `spec_gpu_rounds_per_sec`, `ttft_p50_ms`).
2. **Select ONE high-leverage hypothesis:**
   - *Fine-tuning (`mode = "finetune"` / `"joint"`):* Targeted precision SFT data slice fixing observed failure clusters, LoRA rank/alpha/LR/epoch adjustment, or on-policy multi-verifier GRPO round.
   - *Inference/kernel tuning (`mode = "inference"` / `"joint"`):* Recipe/kernel patch (`recipe_patch`), MTP draft depth (`draft_tokens` / `fixed_drafts` — test via `supermodal_eval` alone with ZERO re-export!), prefill chunk size, or graph budget sweep with `reuse_weights: true`.
3. **Budget gate (`$0`):** Call `supermodal_status` and confirm `projected_burst_usd <= sweep_remaining_usd`.
4. **Burst Execute:**
   - If weights or compiled graphs changed: `supermodal_train_export` (Image A) → `supermodal_eval` (Image B, passing `baseline_tag: "baseline"`).
   - If only serving flags (`draft_tokens`, `fixed_drafts`) changed: call `supermodal_eval` directly (skipping Image A completely!).
5. **Pareto Filter:** Only promote candidates that strictly advance the Pareto frontier (higher verified `Pass@1` without violating `min_tok_per_s`, or higher `tok/s` with zero-loss parity). Discard regressions immediately; never compound on an unverified delta.

### Phase 3 — Hardening, Billing Reconciliation & Closeout
1. Call `supermodal_promote` on the Pareto champion (`autotune_effort: "default"`, untouched `heldout` suite).
2. Call `supermodal_teardown` (`sync_receipts: true`, `delete_volume: true` once final artifacts are saved locally) and verify `Apps: 0, Containers: 0, Endpoints: 0`.
3. Present the exact scorecard: Baseline vs. Champion (`Pass@1`, `tok/s`, `TTFT`, `cold_boot_s`, logit parity), exact reconciled Modal spend from `modal billing report`, **Cost-per-Improvement (`$/+1pt Pass@1`, `$/+1% tok/s`, improvement per `$`)**, and the 4-line reproduction command.

### Controlled Multi-Harness Benchmarking (`$5`/harness Scientific Mode)
When running empirical head-to-head studies against competitor harnesses or controls:
- Lock identical `[model]`, `[modal]`, and frozen SHA-256 `dev`/`heldout` suites across all arms, setting `[experiment] arm_id` and `budget.max_budget_usd = 5.00` per arm.
- Always record the unmodified `baseline` control first inside each arm.
- Call `supermodal_compare` across arm directories to publish the apples-to-apples **Improvement per `$`** ranking.
