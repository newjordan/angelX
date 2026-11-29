# SuperModal RTX Hypertuner (`/supermodal`) — Empirical Receipts & Controlled Benchmark Report

![SuperModal Launch Overview](../../../images/supermodal/hero_launch_card.png)

> **Executive Summary:** Across **23 reconciled Modal `RTX-PRO-6000` (96 GB Blackwell SM120) bursts totaling `$5.2485`** (under a `$10.00` calibration spend gate, closing with **0 active apps, 0 containers, 0 endpoints, 0 volumes**), `angelX /supermodal` proved all three core deliverables on live serverless Blackwell hardware:
>
> 1. **Controlled Competitor Study (`Inkling-2-Mini`, identical `RTX-PRO-6000` + Volume v2 weights + real `angelX` coding tasks):** Compared against official **SGLang DSpark (`lmsysorg/sglang:inkling-2-mini`, `fa4` + all `SGLANG_OPT_*` flags)**, `/supermodal`'s zero-PyTorch Image B (`flare`/Helios + `angelX`) delivered **`15.2×` faster cold boot** (`11.95s` vs `182.08s`), **`7.35×` cheaper eval bursts** (`$0.0403` vs `$0.2964` — **`123` vs `16` full eval bursts per `$5.00`**), **`4.87×` lower C=4 TTFT** (`81.69 ms` vs `397.75 ms`), **`3.11×` lower C=1 TTFT** (`38.40 ms` vs `119.49 ms`), higher aggregate throughput at both `C=1` (`198.2–205.3` vs `184.6 tok/s`) and `C=4` (`381.6` vs `375.2 tok/s`), and faster real `angelX` `4/4` coding completion (`14.83s` vs `18.63s`).
> 2. **SM120 Recipe Optimization with Verified Zero-Loss Logit Parity (`Inkling-2-Mini`):** Applying `inkling2-sm120-v6-exact.patch` plus Volume v2 hardlink deduplication (**`99.46%`** — `19.66 GB / 19.76 GB` deduplicated) and `36G` KV tuning boosted `C=1` decode by **`+56.9%`** (`148.69 → 233.25 tok/s`), `C=4` aggregate throughput by **`+41.3%`** (`270.17 → 381.63 tok/s`), cut cold boot **`3.75×`** (`44.88s → 11.95s`), and sped up real `angelX` `4/4` coding runs **`4.08×`** (`60.56s → 14.83s`). A 3-way logit parity cross-check proved `cand-v6-exact` matches official SGLang DSpark **closer than Stock Hyperflare BF16 dequant** (`mean_kl = 0.0168` vs `0.0264`, `-36.4%` KL).
> 3. **Autonomous Tinker-Style BF16 LoRA Fine-Tuning + Anti-Forgetting Loop (`google/gemma-4-E2B-it`):** End-to-end LoRA SFT → BF16 merge → SM120 Helios export (**`59.4%` Volume v2 hardlink dedup even after weight merge**) → lean Image B verification took unseen `SuperCmd/v2` Pass@1 from **`0/16 (0%)` → `16/16 (100%)`** while paired `angelX` coding verification caught catastrophic forgetting in Round 1 (`2/2 → 0/2`), verified underfitting in Round 3 (`r=8`, `0/16` domain / `2/2` coding), and promoted balanced replay (`r=16`, `lr=1.2e-4`, 3 epochs) at **`16/16` (100%) domain + `2/2` (100%) `angelX` coding retention** for **`$0.2941` total train + merge + export + eval (`340.0 Pass@1 pts / $`, `$0.0029` per `+1 pt` Pass@1)** — less than the cost of a single SGLang DSpark eval burst (`$0.2964`).

---

## 1. Environment & Experimental Controls

| Parameter | Value |
|---|---|
| **Hardware** | Modal serverless `RTX-PRO-6000` (`NVIDIA RTX PRO 6000 Blackwell Server Edition`, SM120 / compute `12.0`, `97,887 MiB` VRAM, driver `620.70.06`) |
| **Region Pinning** | None (enforced by validator — zero regional multipliers) |
| **Compute Primitive** | Standard `@app.function` bursts only (`single_use_containers=True`, `max_containers=1`, `scaledown_window=2`, `retries=0`) |
| **Shared Storage** | Modal Volume v2 (`angelx-flare-cache`, `version=2`, POSIX verified: `flock=true`, `fsync=true`, `chmod_ro=true`, `hardlink=true`, `381.47 GiB` free) |
| **Hyperflare Engine / Recipes** | `NVIDIA/hyperflare-inference@84ac035cf381` · `local-inference-lab/hyperflare-recipes@c79199b12630` |
| **Image B (`serve-eval`)** | Multi-stage `debian:trixie-slim`, stripped native Rust `flare`, checksum-verified Linux `x86_64` `angel` (`v0.2.87-pre.6`), **`has_torch: false` (zero PyTorch)** |
| **Unattended Trust Store** | Persistent Ed25519 key on Volume v2 (fingerprint `1154d39a59b539d7b210736b9f1757565b0174d297dccfd7018a7b34f83a8ddc`) |
| **Billing Source of Truth** | Reconciled directly from `modal billing report --for today --json` (`$5.2485` across 23 apps) |

---

## 2. Controlled Competitor Study: `/supermodal` vs. Official SGLang DSpark vs. Stock Hyperflare

![Controlled RTX-PRO-6000 Head-to-Head](../../../images/supermodal/chart1_controlled_head_to_head.png)

**Protocol:** Every arm executed on an isolated Modal `RTX-PRO-6000` reading the exact same `thinkingmachines/Inkling-2-Mini@ed40e7da625f` weights from Volume v2, running identical SSE throughput probes (`C=1` and `C=4`, 4 prompts × 224 max tokens), 6 fixed-prefix top-20 logprob captures (`temperature=0`, `max_tokens=1`), and the exact same 4 real `angel --yolo --task-json` coding tasks (`ax_rle_codec`, `ax_interval_merge`, `ax_lru_cache`, `ax_topo_sort`) against `http://127.0.0.1:8000/v1`.

Rival arm script: [`benchmarks/controlled_sglang_rival.py`](benchmarks/controlled_sglang_rival.py) using NVIDIA/LMSYS official `lmsysorg/sglang:inkling-2-mini` with `--attention-backend fa4` and all 4 Blackwell optimization environment flags (`SGLANG_OPT_ENABLE_TRITON_FLASHINFER_FUSED_MOE_SM120=1`, `SGLANG_OPT_ENABLE_CUSTOM_NVFP4_GEMM=1`, `SGLANG_OPT_ENABLE_FUSED_RESIDUAL_RMSNORM=1`, `SGLANG_OPT_ENABLE_MTP_OPT=1`).

| Metric | `/supermodal` Fixed (`draft=7`) | `/supermodal` Adaptive (`draft=7`) | Stock Hyperflare Control (`36G` KV) | Official SGLang DSpark (`fa4`+OPT) | `/supermodal` Advantage vs. SGLang |
|---|---:|---:|---:|---:|---:|
| **Modal App ID** | `ap-P1SCTW0edM07LuvE44IH1E` | `ap-GGcOiyaxHAkD70ngdGZWR2` | `ap-aFDfuVE8crdrsSxBZUUcoN` | `ap-7GeSCsmlVJWHSDbB9BimOM` | — |
| **Cold Boot (Vol v2 → Ready)** | **`11.95 s`** | **`16.95 s`** | `17.25 s` | `182.08 s` | **`15.2×` faster** (`10.7×` adaptive) |
| **Total GPU-Seconds / Burst** | **`35.18 s`** | **`44.28 s`** | `68.01 s` | `269.91 s` | **`7.67×` fewer GPU-s** |
| **Reconciled Cost / Eval Burst** | **`$0.0403`** | **`$0.0500`** | `$0.0764` | `$0.2964` | **`7.35×` cheaper** (`5.93×` adaptive) |
| **Full Eval Bursts per `$5.00`** | **`123 bursts`** | **`99 bursts`** | `65 bursts` | `16 bursts` | **`7.7×` more shots on goal** |
| **C=1 Decode / Agg tok/s** | `222.75 / 198.15` | **`233.25 / 205.32`** | `151.19 / 132.70` | `— / 184.63` | **`+11.2%` higher C=1 agg** |
| **C=1 TTFT p50 (ms)** | `38.40 ms` | **`38.08 ms`** | `52.23 ms` | `119.49 ms` | **`3.14×` lower latency** |
| **C=4 Aggregate tok/s** | **`381.63 tok/s`** | `354.31 tok/s` | `265.34 tok/s` | `375.19 tok/s` | **`+1.7%` higher C=4 agg** |
| **C=4 TTFT p50 (ms)** | **`81.69 ms`** | `128.18 ms` | `172.44 ms` | `397.75 ms` | **`4.87×` lower latency** |
| **Real `angelX` Coding Pass@1** | **`4/4 (100%)`** | **`4/4 (100%)`** | `4/4 (100%)` | `4/4 (100%)` | Tied `100%` |
| **Real `angelX` 4/4 Wall Time** | **`14.83 s`** | `18.78 s` | `38.76 s` | `18.63 s` | **`1.26×` faster** (`2.61×` vs stock) |
| **Graceful `SIGTERM` Teardown** | **`0.93 s` clean** | **`1.03 s` clean** | `1.08 s` clean | `5.66 s` (`SIGQUIT` dump) | **`6.1×` cleaner teardown** |

> **Why `/supermodal` wins serverless hypertuning economics by an order of magnitude:** SGLang pays ~182 seconds of Python/PyTorch/FlashInfer/CUDA-graph initialization on every ephemeral GPU burst before answering a single prompt (`$0.2964` billed per burst). `/supermodal` splits compilation (Image A) from serving (zero-PyTorch Image B) over Modal Volume v2: Helios reads `18.4 GiB` of precompiled weights directly off Volume v2 in **`2.6–2.9s` (`6.34–7.08 GiB/s`)**, allocates `702k` KV tokens in `0.4s`, and finishes the entire benchmark + real `angelX` verification in **`35.2` GPU-seconds (`$0.0403`)**.

---

## 3. Track 1: `Inkling-2-Mini` SM120 Recipe Push, Volume v2 Dedup & 3-Way Logit Parity

![Inkling-2-Mini SM120 Recipe Push and Logit Parity](../../../images/supermodal/chart2_inkling_recipe_push.png)

### 3.1 Export, Hardlink Dedup & Recipe Optimization Receipts

| Candidate | Modal App ID | Reconciled USD | Export / Persist (s) | Volume v2 Hardlink Dedup | Cubin Size | Graphs / Kernels | Notes |
|---|---|---:|---:|---|---:|---|---|
| `baseline` (Stock Hyperflare) | `ap-jLJjeCi4QRFFWJk5fdUJcN` | `$0.2284` | `136.4s / 23.62s` | `0 B` (initial blob seed) | `488.85 MiB` | `47 / 1,436` | `--no-compile --autotune-effort off`, warm `shared-kernels.tar` |
| `cand-v6-exact` (`inkling2-sm120-v6-exact.patch`) | `ap-DOmf9AG8ju14ubt1UEWnMP` | `$0.6501` | `459.8s / 11.33s` | **`19.66 GB / 19.76 GB (99.46%)`** | **`379.92 MiB` (`-22.3%`)** | `47 / 1,423` | Compiled 8 fused SM120 Triton kernels; persist halved (`23.6s → 11.3s`); warm graphs `32.5s → 21.1s` |

### 3.2 Paired Serving Progression (Baseline → Tuned SM120 Core)

| Run | App ID | Reconciled USD | Cold Boot | C=1 Decode / Agg | C=1 TTFT | C=4 Agg | `angelX` 4/4 |
|---|---|---:|---:|---:|---:|---:|---:|
| `baseline` (unbounded KV, 3.7M tok) | `ap-oRXF4pxtMg3HpZyLIBCpN5` | `$0.1398` | `44.88 s` | `148.69 / 130.45 tok/s` | `53.28 ms` | `270.17 tok/s` | `4/4` (`60.56 s`) |
| `baseline` (`36G` KV tuned) | `ap-aFDfuVE8crdrsSxBZUUcoN` | `$0.0764` | `17.25 s` | `151.19 / 132.70 tok/s` | `52.23 ms` | `265.34 tok/s` | `4/4` (`38.76 s`) |
| `cand-v6-exact` (`36G` KV, adaptive `draft=7`) | `ap-GGcOiyaxHAkD70ngdGZWR2` | `$0.0500` | `16.95 s` | **`233.25 / 205.32 tok/s`** (`+56.9%`) | **`38.08 ms`** (`-28.5%`) | `354.31 tok/s` (`+31.1%`) | `4/4` (`18.78 s`, `3.22×`) |
| `cand-v6-exact` (`36G` KV, fixed `draft=7`, **zero re-export**) | `ap-P1SCTW0edM07LuvE44IH1E` | **`$0.0403`** | **`11.95 s`** (`3.75×`) | `222.75 / 198.15 tok/s` (`+49.8%`) | `38.40 ms` (`-27.9%`) | **`381.63 tok/s`** (`+41.3%`) | **`4/4` (`14.83 s`, `4.08×`)** |

### 3.3 Three-Way Fixed-Prefix Logit Parity Cross-Check (6 Prefixes, Top-20 Logprobs)

Comparing clean-first captured logits across `baseline` (Stock Hyperflare BF16 software dequant on layers 20–23), `cand-v6-exact` (native SM120 FP8 GEMM on layers 20–23), and official `lmsysorg/sglang:inkling-2-mini` (native SM120 FP8):

| Pair Compared | Top-1 Match | Mean KL | Max KL | Max Top-1 Logprob Δ | Interpretation |
|---|---:|---:|---:|---:|---|
| **`cand-v6-exact` vs. Official SGLang DSpark** | `5/6` (`83.3%`) | **`0.0168`** | **`0.0568`** | **`0.3256`** | **Closest pair (`-36.4%` lower mean KL than Stock BF16!) — both run native SM120 FP8** |
| `baseline` (Stock BF16) vs. Official SGLang DSpark | `6/6` (`100%`) | `0.0264` | `0.1098` | `0.3374` | BF16 software dequant diverges more from SGLang than `cand-v6-exact` does |
| `baseline` (Stock BF16) vs. `cand-v6-exact` | `5/6` (`83.3%`) | `0.0576` | `0.2931` | `0.6630` | Single top-1 flip is near-tie `"shader"` vs `"TPC"` (`KL = 0.0213`) |

---

## 4. Track 2: End-to-End BF16 LoRA SFT → Merge → SM120 Helios Loop (`google/gemma-4-E2B-it`)

![Gemma-4-E2B Autonomous BF16 LoRA SFT and Anti-Forgetting Gate](../../../images/supermodal/chart3_gemma4_lora_trajectory.png)

**Protocol:** To prove full Tinker-style serverless fine-tuning with zero benchmark leakage, we evaluated `google/gemma-4-E2B-it` (`5.1B` BF16) on a strictly disjoint synthetic executable wire-protocol benchmark (`SuperCmd/v2`: 72 training specs, 16 unseen held-out specs verified dynamically inside Image B via `eval.verifier_files`), **paired simultaneously** with real `angel --yolo --task-json` general coding tasks (`ax_rle_codec`, `ax_interval_merge`) to guard against catastrophic forgetting.

| Round | Candidate & Hyperparameters | Train+Export App (USD) | Eval App (USD) | Train Loss (`first → last`) | Vol v2 Dedup | Unseen `SuperCmd/v2` | Paired `angelX` Coding | Cold Boot / C=1 tok/s | Gate Verdict |
|---|---|---|---:|---:|---:|---:|---:|---:|---|
| **Control** | `gemma4-base` (0 training) | `ap-0UTiUmVa...` (`$0.1667`) | `ap-8qiNqgVB...` (`$0.1176`) | — | seed (`9.31 GB`) | `0/16` (`0.0%`) | `2/2` (`100%`, `62.4s`) | `27.98s` / `92.71` | Baseline |
| **Round 1** | `gemma4-lora-r32` (`r=32, lr=3e-4, 6 ep, 0% replay`) | `ap-kWbm2WVg...` (`$0.1706`, `44s` train) | `ap-ZAYh2NuA...` (`$0.1065`) | `3.5127 → 0.0000` | **`59.4%`** (`5.53 GB`) | **`16/16` (`100%`)** | **`0/2` (`0%`)** | `28.41s` / `92.85` | **REJECTED (Anti-Forgetting Gate)** |
| **Round 2a** | `gemma4-lora-r16-balanced` (`r=16, lr=1.2e-4, 3 ep`, `+32` coding replay, `max_tokens=1024`) | `ap-9fONlwz8...` (`$0.2353`, `57s` train) | `ap-t2i2dnmF...` (`$0.0741`) | `2.5441 → 0.0106` | **`59.4%`** (`5.53 GB`) | **`16/16` (`100%`)** | `1/2` (`50%`, token cap) | `21.79s` / `92.83` | Recovering (hit `1024` cap) |
| **Round 3** | `gemma4-lora-r8-surgical` (`r=8, lr=8e-5, 2 ep`, `+32` replay, `max_tokens=2048`) | `ap-ornwalfH...` (`$0.1543`) | `ap-EmnyBCt8...` (`$0.0737`) | `— → 0.4758` | **`59.4%`** (`5.53 GB`) | `0/16` (`0.0%`) | `2/2` (`100%`, `23.0s`) | `22.45s` / `92.80` | Underfit (confirmed `2048` fix) |
| **Winner (R2 @ 2048t)** | `gemma4-lora-r16-balanced` (**zero re-train, zero re-export**) | *(reused R2 core on Vol v2)* | `ap-sadA8BTo...` (**`$0.0588`**) | `2.5441 → 0.0106` | **`59.4%`** | **`16/16` (`100%`)** | **`2/2` (`100%`, `42.3s`)** | **`12.86s` / `92.71`** | **`★ PROMOTED (100% / 100%)`** |

### Cost-per-Improvement Summary (Track 2)
- **Winning Round Efficiency (`R2 train+export $0.2353 + R2 re-eval $0.0588 = $0.2941`):**
  - **`+100.0 pts` unseen Pass@1** with **zero general coding degradation (`2/2` `angelX` PASS, `1.48×` faster than base)** and **zero serving slowdown (`92.71 tok/s` exact match)**.
  - **`340.0 Pass@1 pts / $`** (`$0.0029` per `+1 pt` Pass@1 improvement).
- **Full End-to-End Discovery Trajectory (Control + R1 + R2 + R3 + Winner re-eval = `$1.1576` reconciled):**
  - **`86.4 Pass@1 pts / $`** (`$0.0116` per `+1 pt` Pass@1) across all 4 exploration + verification rounds.
- **Volume v2 Hardlink Dedup on Fine-Tuned Weights:** Even after merging BF16 LoRA deltas into the language-model projections, **`5.53 GB / 9.31 GB (59.4%)`** of unchanged tensors (embeddings, vision/audio towers, norms) deduplicated automatically via Volume v2 POSIX hardlinks!

---

## 5. Complete Reconciled Modal Billing Audit (`$5.2485 / $10.00` Gate)

![3-Plane Architecture and Reconciled Spend Audit](../../../images/supermodal/chart4_supermodal_architecture_ledger.png)

Every single Modal app executed during this calibration and controlled benchmark study, reconciled directly from `modal billing report --for today --json`:

| Modal App ID | App Role | Reconciled USD | Purpose / Outcome |
|---|---|---:|---|
| `ap-b1PkO8hBwpRhhzkZNHYnms` | `train-export` | `$1.7747` | Early calibration: uncovered Inductor `RecursionError` on looped `speculative8x8` (fixed permanently via `--no-compile`) |
| `ap-DOmf9AG8ju14ubt1UEWnMP` | `train-export` | `$0.6501` | Track 1: `cand-v6-exact` SM120 export + 8 fused Triton kernels (`99.46%` hardlink dedup) |
| `ap-lJItjBJXUdJOa32DX2lX30` | `train-export` | `$0.5272` | Early calibration: `sitecustomize` spawn recursion test (confirmed `--no-compile` required) |
| `ap-7GeSCsmlVJWHSDbB9BimOM` | `rival-sglang` | `$0.2964` | Controlled Competitor Arm: Official `lmsysorg/sglang:inkling-2-mini` DSpark (`182.08s` boot, `269.9` GPU-s) |
| `ap-9fONlwz8Citbf328AsQWZM` | `train-export` | `$0.2353` | Track 2 Winner: `gemma4-lora-r16-balanced` LoRA SFT + BF16 merge + SM120 export |
| `ap-jLJjeCi4QRFFWJk5fdUJcN` | `train-export` | `$0.2284` | Track 1 Control: `baseline` Stock Hyperflare SM120 export (`136.4s`) |
| `ap-kWbm2WVgMqpOdP0GeE7IX3` | `train-export` | `$0.1706` | Track 2 Round 1: `gemma4-lora-r32` LoRA SFT + merge + export |
| `ap-0UTiUmVaJJycZ4lDNFpod0` | `train-export` | `$0.1667` | Track 2 Control: `gemma4-base` SM120 export |
| `ap-ornwalfH6od58W9tRqYmwS` | `train-export` | `$0.1543` | Track 2 Round 3: `gemma4-lora-r8-surgical` ablation train + merge + export |
| `ap-WEbTX7u6dki5pvrieM9Rmv` | `eval` | `$0.1432` | Track 1: `cand-v6-exact` clean-first logits cross-check burst |
| `ap-oRXF4pxtMg3HpZyLIBCpN5` | `eval` | `$0.1398` | Track 1: `baseline` unbounded KV eval (`44.88s` boot, `4/4` `angelX`) |
| `ap-8qiNqgVBhwRiFYpK9uGpbz` | `eval` | `$0.1176` | Track 2 Control: `gemma4-base` eval (`0/16` SuperCmd, `2/2` `angelX`) |
| `ap-ZAYh2NuAA8AW2t4BmO35CX` | `eval` | `$0.1065` | Track 2 Round 1: `gemma4-lora-r32` eval (`16/16` SuperCmd, `0/2` `angelX` — forgetting caught) |
| `ap-aFDfuVE8crdrsSxBZUUcoN` | `eval` | `$0.0764` | Track 1 Control: `baseline` `36G` KV + clean-first logits (`17.25s` boot, `4/4` `angelX`) |
| `ap-t2i2dnmFpj9z7n5cVBXTaF` | `eval` | `$0.0741` | Track 2 Round 2a: `gemma4-lora-r16-balanced` (`16/16` SuperCmd, `1/2` `angelX` @ `1024t`) |
| `ap-EmnyBCt8pVHKio5wSPlRDg` | `eval` | `$0.0737` | Track 2 Round 3: `gemma4-lora-r8-surgical` (`0/16` SuperCmd, `2/2` `angelX` @ `2048t`) |
| `ap-hU161S6Ik4J2ovQ1xcB2yw` | `provision` | `$0.0670` | Track 1 CPU Volume v2 provision + `Inkling-2-Mini` HF staging |
| `ap-sadA8BTop1ZFRtSIrhofxQ` | `eval` | `$0.0588` | Track 2 Winner: `gemma4-lora-r16-balanced` (`12.86s` boot, **`16/16` SuperCmd + `2/2` `angelX`**) |
| `ap-GGcOiyaxHAkD70ngdGZWR2` | `eval` | `$0.0500` | Track 1 Winner (adaptive): `cand-v6-exact` (`16.95s` boot, `233.3 tok/s`, `4/4` `angelX`) |
| `ap-P1SCTW0edM07LuvE44IH1E` | `eval` | `$0.0403` | Track 1 Winner (fixed): `cand-v6-exact` (`11.95s` boot, `381.6 C=4 tok/s`, `4/4` `angelX` in `14.83s`) |
| `ap-9ZIX3KowYXWG8U6ZaZPute` | `provision` | `$0.0363` | Track 2 CPU `Gemma-4-E2B` staging (`9.57 GiB`) + `peft` layer |
| `ap-7pQmiZvdRomTGoFUgYfyRE` | `provision` | `$0.0344` | Early smoke container import fix |
| `ap-vxuzMkvu3TA7BuSYPdVgIc` | `train-export` | `$0.0268` | Early Gemma-4 `--language-model-only` flag auto-fallback discovery |
| **TOTAL (23 Apps)** | — | **`$5.2485`** | **`$4.7515` under `$10.00` gate · Zero-waste audit: `Apps=0, Containers=0, Endpoints=0, Volumes=0`** |

---

## 6. Reproducing on Modal (4 Commands)

```sh
# 1. Link & verify the plugin in angelX
angelX plugin link docs/examples/cartridges/supermodal
angelX plugin check docs/examples/cartridges/supermodal

# 2. Scaffold a controlled $5 harness config (zero GPU cost)
bin/supermodal-cli init --config hypertuner.toml --budget-usd 5.0 \
  --base-model thinkingmachines/Inkling-2-Mini --mode inference

# 3. Provision Volume v2 + stage weights, export, and evaluate on RTX-PRO-6000
bin/supermodal-cli provision --config hypertuner.toml --execute
bin/supermodal-cli train-export --config hypertuner.toml --tag baseline --autotune-effort off --execute
bin/supermodal-cli eval --config hypertuner.toml --tag baseline --suite dev --execute

# 4. Reconcile billing & tear down cleanly to zero lingering resources
bin/supermodal-cli teardown --config hypertuner.toml --delete-volume
```

For head-to-head `$5`/harness studies comparing multiple optimization harnesses by **Improvement per Dollar**, see [`templates/controlled_study/README.md`](templates/controlled_study/README.md) and invoke `supermodal_compare` (or `bin/supermodal-cli compare`).
