<p align="center">
  <img alt="angelX — Excalibur rising above the ANGELX chrome wordmark" src="brand/angelx-header.png" width="440">
</p>

<p align="center">
  <img alt="angelX — multi-scale 1-bit monochrome Camelot citadel" src="docs/images/ui/camelot-loop.gif" width="100%">
</p>

<p align="center">
  <em>A sword in modern times, if the pen ever was.</em><br>
  <strong>The open-source Rust terminal cockpit for coding and research agents — built to unlock local models and outperform every frontier harness.</strong>
</p>

<p align="center">
  <a href="https://arena.frontierharness.org/deepseek-v4.1-flash-1017/" target="_blank" rel="noopener noreferrer"><img alt="1st Place — Runta FrontierHarness Arena (DeepSeek-V4.1-Flash, 92%)" src="brand/badges/runta-deepseek-v41-flash-1st.svg" width="272" height="42"></a>&nbsp;&nbsp;
  <a href="https://arena.frontierharness.org/glm-5.3/" target="_blank" rel="noopener noreferrer"><img alt="1st Place — Runta FrontierHarness Arena (GLM-5.3, 81%)" src="brand/badges/runta-glm-53-1st.svg" width="256" height="42"></a>&nbsp;&nbsp;
  <a href="https://www.yukon.org/openrsi" target="_blank" rel="noopener noreferrer"><img alt="1st Place — OpenRSI by Yukon" src="brand/badges/openrsi-1st.svg" width="256" height="42"></a>&nbsp;&nbsp;
  <a href="https://www.nvidia.com/en-us/startups/" target="_blank" rel="noopener noreferrer"><img alt="NVIDIA Inception Program" src="brand/badges/nvidia-inception.svg" width="97" height="42"></a>
</p>

<p align="center">
  <a href="https://angelx.dev"><strong>angelx.dev</strong></a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#benchmarks">Benchmarks</a> ·
  <a href="#models">Models</a> ·
  <a href="#cockpit">Cockpit</a> ·
  <a href="docs/RELEASE_0.2.9.md">v0.2.9 Notes</a> ·
  <a href="https://github.com/newjordan/angelX/releases">Releases</a>
</p>

---

## Quick Start

Install on **Linux (`x86_64` / `arm64`)** or **macOS (Apple silicon)**:

```sh
curl -fsSL https://raw.githubusercontent.com/newjordan/angelX/main/install.sh | sh
```

Open a new terminal inside any repository:

```sh
cd your-project && angelX
```

- **Local models first:** `/setup` auto-detects **`vLLM`**, **`llama.cpp`**, **`Ollama`**, **`LM Studio`**, and **`SGLang`** — taking local `Qwen4-35B-A3B` to **133/136 (97.8%)** with **0 wire errors** (`2026-12-06`).
- **Any model in the world:** OAuth where approved/supported (ChatGPT & Grok plans), any API provider (`OpenAI`, `Anthropic`, `Groq`, `xAI`, `DeepSeek`, `Z.ai`, `OpenRouter`, or custom OpenAI/Anthropic endpoints), or any local server — switch live with `/model` and `/think`.
- **Ships with `glass`:** Every install includes angelX's native Rust GPU terminal (`31 ms` cold open, `3.0 ms` input latency under flood). Update anytime with `angelX update`.

<p align="center">
  <img alt="angelX 0.2.9 in glass — monochrome Rust GPU terminal cockpit" src="docs/images/intro.png" width="100%">
</p>

---

## Architecture

| System | What it does |
|---|---|
| **Local-first harness, frontier speed** | Turns open local weights into reliable repository engineers while cutting tokens **1.35×–4.0×** and wall time up to **3.2×** across both local and frontier models. |
| **Hybrid Hashline & `CACHE_LOCK`** | Content-hashed `[path#tag]` anchors bind edits directly to verified file snapshots with stale-anchor recovery, while append-only `CACHE_LOCK` prefix preservation and forward tail dedup keep local KV caches and provider prompt caches hot across turns. |
| **Embedded V8 runtime (`code_mode`)** | Executes loops, filters, and batched repo queries in-process via `rusty_v8` instead of burning LLM round-trips on raw tool chatter, with dependency-aware parallel dispatch. |
| **Dynamic Braille, Atlas & Cartridges** | Compact 2-cell dynamic Braille encoding (`⣿`) steers long trajectories across compaction; **Atlas** retains reviewed repository memory across sessions; pluggable **Cartridges** extend angelX for custom research loops. |
| **Verified receipts & `/loop`** | Runs your test suite and prints timing, cache, and verdict receipts on every turn. `/goal` pins acceptance checks; `/loop` runs autonomously inside strict time, iteration, and token limits. |

> First place on **Runta FrontierHarness Arena** for [**DeepSeek-V4.1-Flash** (`92%`, #1/26)](https://arena.frontierharness.org/deepseek-v4.1-flash-1017/) and [**GLM-5.3** (`81%`, #1/24)](https://arena.frontierharness.org/glm-5.3/) plus [**OpenRSI** by Yukon](https://www.yukon.org/openrsi), backed by [OmniSpace Technologies](https://omni-space.tech)' membership in the **NVIDIA Inception Program**, with **100+ records on Yukon public research leaderboards** across GPU kernels, LLM inference, and cryptography.

---

## Benchmarks

### Polyglot-136 · Local `Qwen4-35B-A3B` (`2026-12-06`)

Uncapped 136-task sequential sweep (`polyglot-v1`, Python / JavaScript / Rust / C++, `600s` limit, external `grade.py`) on identical local **`Qwen4-35B-A3B`** (`vllm/vllm-openai:qwen4` BF16 + Engram + MTP3, `effort=low`):

<p align="center">
  <img alt="Polyglot-136 Measured Harness Benchmark on Local Qwen4-35B-A3B (2026-12-06) — angelX 0.2.9 #1 across every metric" src="docs/images/bench/polyglot136-qwen4.png" width="100%">
</p>

| Metric (`Local Qwen4-35B-A3B · 2026-12-06`) | **angelX 0.2.9** | **Pi 1.8.0** | **OpenCode 2.4.5** | **OMP 19.4.4** |
|---|---:|---:|---:|---:|
| **Solved (of 136)** | **133 / 136 (97.8%)** | 132 / 136 (97.1%) | 127 / 136 (93.4%) | 126 / 136 (92.7%) |
| **Total Agent Time** | **232.2 min** | 254.1 min (`1.09×`) | 380.6 min (`1.64×`) | 424.1 min (`1.83×`) |
| **Median Wall (all / solved)** | **46.7s / 44.0s** | 66.6s / 63.1s | 102.3s / 99.5s | 123.2s / 113.8s |
| **API Calls / Task (total)** | **3.95 (`537`)** | 7.44 (`1,012`) | 8.01 (`1,089`) | 7.33 (`997`) |
| **Total Tokens (In + Out)** | **5.47M** (`148k` think) | 7.37M (`1.35×`) | 10.66M (`1.95×`) | 15.85M (`2.90×`) |
| **Wire & Tool Reliability** | **0 wire errs · 0 bad args** | 2 wire errs · 4 exits | 15 wire errs · 9 exits | 12 wire errs · 12 exits |

### Frontier Model Cohorts (`polyglot-v1`)

| Cohort & Date | Solved | Agent Time | Median Task | Input Tokens |
|---|---:|---:|---:|---:|
| **angelX 0.2.7** · Muse Spark 1.3 vs. Muse Code 1.4.14 (`2026-11-01`) | **136 / 136** vs. 136 / 136 | **37.2 min** vs. 119.8 min (`3.2×`) | **14.3 s** vs. 41.9 s | **6.58 M** vs. 26.33 M (`4.0×` less) |
| **angelX 0.2.7** · Grok 4.7 low vs. Grok CLI 1.0.70 (`2026-11-01`) | **136 / 136** vs. 135 / 136 | **45.6 min** vs. 74.9 min (`1.6×`) | **16.9 s** vs. 28.3 s | **5.38 M** vs. 13.68 M (`2.5×` less) |
| **angelX 0.2.9** · GLM-5.3-Flash 10-task shootout (`2026-12-06`) | **10 / 10 (100%)** | **260.1 s** (`-37.3%` vs. 0.2.88) | **21.4 s** | **0** bad tool args |

Interactive plots, methodology, and `v0.2.9` release notes: **[angelx.dev/benchmarks.html](https://angelx.dev/benchmarks.html)** · [docs/RELEASE_0.2.9.md](docs/RELEASE_0.2.9.md).

---

## Models

**Works with any model in the world** — OAuth where approved/supported (ChatGPT & Grok plans), any API key or OpenAI/Anthropic-compatible endpoint (`OpenAI`, `Anthropic`, `Groq`, `xAI`, `DeepSeek`, `Z.ai`, `OpenRouter`, `Together`, `Fireworks`, `Nebius`, custom gateways), or any local server (`vLLM`, `llama.cpp`, `Ollama`, `LM Studio`, `SGLang`).

- **Native Rust wire layer:** Speaks **OpenAI Responses API** (sticky `prompt_cache_key`, `reasoning.encrypted_content` replay, `x-codex-turn-state` sticky routing, original-detail vision), **OpenAI Chat Completions**, and **Anthropic Messages API** (prompt caching + adaptive thinking) directly — no third-party proxy.
- **Live catalog discovery (`/setup`, `/model`, `/think`):** Probes local ports, reads provider context windows (`500k` / `272k` / custom local lengths) and effort tiers, and hot-swaps mid-session without resetting conversation or Atlas state.
- **Per-family guardrails:** Automatic `effective_context_window_percent` compaction budgets, append-only `CACHE_LOCK` prefix preservation, XML/JSON tool-argument repair, and runaway-thinking rescue for local reasoning models.
- **Formations (`/moa`):** Combine local and frontier models into specialized seats inside a single session or declared agent graph.

Configuration and custom local TOML routes: [docs/MODELS.md](docs/MODELS.md).

---

## Cockpit

<p align="center">
  <img alt="angelX 0.2.9 monochrome cockpit — verified Hashline patch and test receipt" src="docs/images/ui/conversation.png" width="100%">
</p>

<details>
<summary><b>Build from source</b></summary>

Requires Rust/Cargo, C/C++ toolchain, Bash, Node.js, and Python 3 (on macOS: `xcode-select --install`, then [rustup.rs](https://rustup.rs)).

```sh
git clone https://github.com/newjordan/angelX.git
cd angelX
./bin/angelX
```

See [CONTRIBUTING.md](CONTRIBUTING.md#setup).

</details>

<details>
<summary><b>Knights Wish (optional built-in co-op dungeon)</b></summary>

`/dungeon` walks your knight into the Delve — an optional pixel-art co-op dungeon built right into the cockpit, completely out of your way while you ship. See [docs/DELVE.md](docs/DELVE.md).

</details>

---

<p align="center">
  <a href="https://angelx.dev"><strong>angelx.dev</strong></a> ·
  <a href="docs/MODELS.md">Models</a> ·
  <a href="docs/COMMANDS.md">Commands</a> ·
  <a href="docs/GLASS_TERM.md">glass Terminal</a> ·
  <a href="docs/HANDS.md">Hands</a> ·
  <a href="docs/CARTRIDGES.md">Cartridges</a> ·
  <a href="docs/PLUGINS.md">Plugins</a> ·
  <a href="docs/RELEASE_0.2.9.md">v0.2.9 Notes</a> ·
  <a href="THIRD_PARTY_NOTICES.md">Attributions</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a> ·
  <a href="LICENSE">MIT License</a>
</p>

<p align="center">
  <sub>Created by Jordan Newman (<a href="https://github.com/newjordan">@newjordan</a> · <a href="https://x.com/frostforger">@frostforger</a>). Fork and open a PR against <code>main</code>.</sub>
</p>

<p align="center">
  <sub>Support angelX development on <a href="https://lotusmake.com/c/frosty40/projects/angelx" target="_blank" rel="noopener noreferrer"><strong>LotusMake</strong></a> (<a href="https://lotusmake.com/c/frosty40/projects/angelx/fund" target="_blank" rel="noopener noreferrer">donate</a>).</sub>
</p>
