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
  <a href="https://discord.gg/eF9hDysJa"><strong>Discord</strong></a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#benchmarks">Benchmarks</a> ·
  <a href="#models">Models</a> ·
  <a href="#cockpit">Cockpit</a> ·
  <a href="docs/RELEASE_0.2.10.md">v0.2.10 Notes</a> ·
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

- **Local models first:** `/setup` auto-detects **`vLLM`**, **`llama.cpp`**, **`Ollama`**, **`LM Studio`**, and **`SGLang`** — taking local `Qwen4-35B-A3B` to **133/136 (97.8%, 100% Python)** in **221.5 min** with **4.05 M** input tokens and **0 bad args** (`2026-12-10`).
- **Any model in the world:** OAuth where approved/supported (ChatGPT & Grok plans), any API provider (`OpenAI`, `Anthropic`, `Groq`, `xAI`, `DeepSeek`, `Z.ai`, `OpenRouter`, or custom OpenAI/Anthropic endpoints), or any local server — switch live with `/model` and `/think`.
- **Optical Glass UI & 4 themes:** Switch live between **Frost**, **Dark**, **Neon**, and **Matrix** in `/settings`, with the borderless Orrery, rising-fire Fantasia status line, docked tool action tab, and Camelot `/loop` view.
- **Lean core (~43–69 MB) + Mini-Stage + optional Delve cartridge:** Core `angelX` ships **Glass + the coding CLI + the built-in Mini-Stage** (`~88%` smaller than `0.2.9`). Want the full co-op dungeon & kingdom? Add `--with-delve` to the installer (`... | sh -s -- --with-delve`).
- **Ships with `glass`:** Every install includes angelX's native Rust GPU terminal (`31 ms` cold open, `3.0 ms` input latency under flood). Update anytime with `angelX update`.

<p align="center">
  <img alt="angelX 0.2.10 in glass — Rust GPU terminal cockpit" src="docs/images/intro.png" width="100%">
</p>

---

## Architecture

| System | What it does |
|---|---|
| **Local-first harness, frontier speed** | Turns open local weights into reliable repository engineers while cutting tokens **1.35×–4.0×** and wall time up to **3.77×** across both local and frontier models. |
| **Optical Glass UI & 4 themes** | Native GPU cockpit with **Frost**, **Dark**, **Neon**, and **Matrix** themes in `/settings`, borderless Core circuit Orrery, rising-fire Fantasia status line, docked tool action tab, and built-in **Mini-Stage**. |
| **Hybrid Hashline & `CACHE_LOCK`** | Content-hashed `[path#tag]` anchors bind edits directly to verified file snapshots with stale-anchor recovery, while append-only `CACHE_LOCK` prefix preservation and forward tail dedup keep local KV caches and provider prompt caches hot across turns. |
| **Embedded V8 runtime (`code_mode`)** | Executes loops, filters, and batched repo queries in-process via `rusty_v8` instead of burning LLM round-trips on raw tool chatter, with dependency-aware parallel dispatch. |
| **Dynamic Braille, Atlas & Cartridges** | Compact 2-cell dynamic Braille encoding (`⣿`) steers long trajectories across compaction; **Atlas** retains reviewed repository memory across sessions; pluggable **Cartridges** extend angelX for custom research loops. |
| **Verified receipts & `/loop`** | Runs your test suite and prints timing, cache, and verdict receipts on every turn. `/goal` pins acceptance checks; `/loop` runs autonomously inside strict time, iteration, and token limits. |

> First place on **Runta FrontierHarness Arena** for [**DeepSeek-V4.1-Flash** (`92%`, #1/26)](https://arena.frontierharness.org/deepseek-v4.1-flash-1017/) and [**GLM-5.3** (`81%`, #1/24)](https://arena.frontierharness.org/glm-5.3/) plus [**OpenRSI** by Yukon](https://www.yukon.org/openrsi), backed by [OmniSpace Technologies](https://omni-space.tech)' membership in the **NVIDIA Inception Program**, with **100+ records on Yukon public research leaderboards** across GPU kernels, LLM inference, and cryptography.

---

## Benchmarks

### Terminal-Bench 2.0 · Full 89 Tasks (`gpt-6.2-sol`, `medium`, `2026-12-10`)

Full 89-task Harbor 0.27.0 sweep (`terminal-bench@2.0`, `k=1`, stock unprimed Docker, official per-task timeouts) on the final **`angelX 0.2.10`** lean core binary vs. **`angelX 0.2.9`** and **`Codex CLI 0.174.0`**:

<p align="center">
  <img alt="Terminal-Bench 2.0 Measured Harness Benchmark on gpt-6.2-sol (2026-12-10) — angelX 0.2.10 69/86 (80.2%), 3.66x faster total wall, -64% input tokens vs Codex CLI" src="docs/images/bench/tb2-v0210-sol62.png" width="100%">
</p>

| Metric (`gpt-6.2-sol · medium · 2026-12-10`) | **angelX 0.2.10** *(WSS · unprimed)* | **angelX 0.2.9** | **Codex CLI 0.174.0** *(58 paired)* |
|---|---:|---:|---:|
| **Full 89 Solved (excl. Daybreak Blue auth blocks)** | **69 / 86 (80.2%) · 0 exc** *(69/89 raw)* | 64 / 89 (71.9%) · 4 exc | — |
| **Paired 58 Clean-Valid Solved** | **49 / 58 (84.5%)** *(exact tie)* | 46 / 58 (79.3%) | 49 / 58 (84.5%) |
| **Total Wall Time (`exec + setup`, 58 paired)** | **2.15 h** (`-72.6%`, **`3.66×` faster**) | — | 7.85 h *(4/64 setup timeouts)* |
| **Median Task Speed (`total p50` / `bare exec p50`)** | **82.0 s** (`5.53×`) / **81.1 s** *(exact tie)* | 77.8 s *(89)* | 453.6 s / 81.1 s |
| **Setup Sum (58 paired)** | **44.1 s** (**`475×` faster**) | — | 20,945.7 s (`5.82 h`) |
| **Total Input Tokens (58 paired)** | **9.56 M** (**`-64.0%`**; `13.09 M` full 89) | 7.61 M | 26.54 M |
| **Uncached Input Tokens (58 paired)** | **1.38 M** (**`-34.8%`** vs Codex) | — | 2.12 M |
| **Output Tokens (58 paired)** | **235.1k** (`-3.2%` vs Codex) | 200.7k | 243.0k |
| **Prompt Cache Hit Rate (58 paired / full 89)** | **85.5% / 83.9%** *(0 WS hangs · 44 `ws_pong`)* | 61.4% *(89)* | 92.0% |

> **Methodology note:** OpenAI's server rejected 3 security tasks (`2` in the paired Codex set) before emitting a token because the OAuth session was not hardware-key authenticated for Daybreak Blue; those server-side auth blocks are excluded/scored as ties rather than harness losses. For authorized security workloads, launch with `angel --daybreak`, set `ANGEL_DAYBREAK=1`, or toggle `/daybreak [on|off|status|<model>]` inside the cockpit.

### Polyglot-136 · `DeepSeek V4.1 Flash` & `GLM-5.3-Flash` (`2026-12-07`)

Full 136-task sequential sweeps (`polyglot-v1`, `--jobs 1`, `temperature=0.0`, external `grade.py`) — **`272 / 272` (100%)** across both models with **zero regressions**:

<p align="center">
  <img alt="Polyglot-136 Measured Harness Benchmark on DeepSeek V4.1 Flash (2026-12-07) — angelX 0.2.10 136/136, 19.7 min (-23%), 2.88M input (-60%)" src="docs/images/bench/polyglot136-v0210-deepseek.png" width="100%">
</p>

<p align="center">
  <img alt="Polyglot-136 Measured Harness Benchmark on GLM-5.3-Flash (2026-12-07) — angelX 0.2.10 136/136, 44.6 min (3.77x faster), 3.29M input (3.24x fewer)" src="docs/images/bench/polyglot136-v0210-glm.png" width="100%">
</p>

### Polyglot-136 · Local `Qwen4-35B-A3B` (`2026-12-10`)

Uncapped 136-task sequential sweep (`polyglot-v1`, Python / JavaScript / Rust / C++, `600s` limit, external `grade.py`) on identical local **`Qwen4-35B-A3B`** (`vllm/vllm-openai:qwen4` BF16 + Engram + MTP3, `effort=low`):

<p align="center">
  <img alt="Polyglot-136 Measured Harness Benchmark on Local Qwen4-35B-A3B (2026-12-10) — angelX 0.2.10 #1 across every metric" src="docs/images/bench/polyglot136-qwen4.png" width="100%">
</p>

| Metric (`Local Qwen4-35B-A3B · 2026-12-10`) | **angelX 0.2.10** | **Pi 1.8.0** | **OpenCode 2.4.5** | **OMP 19.4.4** |
|---|---:|---:|---:|---:|
| **Solved (of 136)** | **133 / 136 (97.8%)** *(Py 34/34 · 100%)* | 132 / 136 (97.1%) | 127 / 136 (93.4%) | 126 / 136 (92.7%) |
| **Total Agent Time** | **221.5 min** (`-10.7 m` vs `0.2.9`) | 254.1 min (`1.15×`) | 380.6 min (`1.72×`) | 424.1 min (`1.91×`) |
| **Median Wall (post-TB2 / C++ p50)** | **44.1s** / **28.1s** *(TTFT 848 ms)* | 66.6s / 63.1s | 102.3s / 99.5s | 123.2s / 113.8s |
| **API Calls / Task (total)** | **3.52 (`479`)** (`-10.8%` vs `0.2.9`) | 7.44 (`1,012`) | 8.01 (`1,089`) | 7.33 (`997`) |
| **Total Tokens (In + Out)** | **4.39M** (`4.05M` in · `148k` think) | 7.37M (`1.68×`) | 10.66M (`2.43×`) | 15.85M (`3.61×`) |
| **Tool & Exit Reliability** | **0 bad args · 0 non-zero exits** | 2 wire errs · 4 exits | 15 wire errs · 9 exits | 12 wire errs · 12 exits |

### Frontier Model Cohorts (`polyglot-v1`)

| Cohort & Date | Solved | Agent Time | Median Task | Input Tokens |
|---|---:|---:|---:|---:|
| **angelX 0.2.10** · DeepSeek V4.1 Flash (`2026-12-07`, vs. `0.1.91` / `pi` / `dsh`) | **136 / 136 (100%)** | **19.7 min** (`-23%` vs. 25.7 min) | **6.4 s** (`0.73×`) | **2.88 M** (`-60%`, `80%` cached, `$0.17`) |
| **angelX 0.2.10** · GLM-5.3-Flash low (`2026-12-07`, vs. `0.1.91` / `ZCode`) | **136 / 136 (100%)** | **44.6 min** (`3.77×` vs. 168.1 min) | **11.5 s** | **3.29 M** (`3.24×` less, `55%` cached) |
| **angelX 0.2.7** · Muse Spark 1.3 vs. Muse Code 1.4.14 (`2026-11-01`) | **136 / 136** vs. 136 / 136 | **37.2 min** vs. 119.8 min (`3.2×`) | **14.3 s** vs. 41.9 s | **6.58 M** vs. 26.33 M (`4.0×` less) |
| **angelX 0.2.7** · Grok 4.7 low vs. Grok CLI 1.0.70 (`2026-11-01`) | **136 / 136** vs. 135 / 136 | **45.6 min** vs. 74.9 min (`1.6×`) | **16.9 s** vs. 28.3 s | **5.38 M** vs. 13.68 M (`2.5×` less) |

Interactive plots, methodology, and `v0.2.10` release notes: **[angelx.dev/benchmarks.html](https://angelx.dev/benchmarks.html)** · [docs/RELEASE_0.2.10.md](docs/RELEASE_0.2.10.md).

---

## Models

**Works with any model in the world** — OAuth where approved/supported (ChatGPT & Grok plans), any API key or OpenAI/Anthropic-compatible endpoint (`OpenAI`, `Anthropic`, `Groq`, `xAI`, `DeepSeek`, `Z.ai`, `OpenRouter`, `Together`, `Fireworks`, `Nebius`, custom gateways), or any local server (`vLLM`, `llama.cpp`, `Ollama`, `LM Studio`, `SGLang`).

- **Native Rust wire layer:** Speaks **OpenAI Responses API** (persistent WebSocket `responses_websockets` with Ping/Pong keepalive, `role: "developer"` prompt caching, sticky `prompt_cache_key`, `reasoning.encrypted_content` replay, `x-codex-turn-state` sticky routing, `--daybreak` routing, original-detail vision), **OpenAI Chat Completions**, and **Anthropic Messages API** (prompt caching + adaptive thinking) directly — no third-party proxy.
- **Live catalog discovery (`/setup`, `/model`, `/think`):** Probes local ports, reads provider context windows (`500k` / `272k` / custom local lengths) and effort tiers, and hot-swaps mid-session without resetting conversation or Atlas state.
- **Per-family guardrails:** Automatic `effective_context_window_percent` compaction budgets, append-only `CACHE_LOCK` prefix preservation, XML/JSON tool-argument repair, and runaway-thinking rescue for local reasoning models.
- **Formations (`/moa`):** Combine local and frontier models into specialized seats inside a single session or declared agent graph.

Configuration and custom local TOML routes: [docs/MODELS.md](docs/MODELS.md).

---

## Cockpit

<p align="center">
  <img alt="angelX 0.2.10 Optical Glass cockpit — live verified patch, docked tool tab, and Core circuit Orrery" src="docs/images/ui/conversation.png" width="100%">
</p>

<p align="center">
  <img alt="angelX 0.2.10 Optical Glass themes — Frost, Dark, Neon, and Matrix (switch live in /settings)" src="docs/images/ui/themes-0210.png" width="100%">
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
  <a href="https://discord.gg/eF9hDysJa"><strong>Discord</strong></a> ·
  <a href="docs/MODELS.md">Models</a> ·
  <a href="docs/COMMANDS.md">Commands</a> ·
  <a href="docs/GLASS_TERM.md">glass Terminal</a> ·
  <a href="docs/HANDS.md">Hands</a> ·
  <a href="docs/CARTRIDGES.md">Cartridges</a> ·
  <a href="docs/PLUGINS.md">Plugins</a> ·
  <a href="docs/RELEASE_0.2.10.md">v0.2.10 Notes</a> ·
  <a href="THIRD_PARTY_NOTICES.md">Attributions</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a> ·
  <a href="LICENSE">MITNC-1.0 License</a>
</p>

<p align="center">
  <sub>Created by Jordan Newman (<a href="https://github.com/newjordan">@newjordan</a> · <a href="https://x.com/frostforger">@frostforger</a>). Fork and open a PR against <code>main</code>.</sub>
</p>

<p align="center">
  <sub>Support angelX development on <a href="https://lotusmake.com/c/frosty40/projects/angelx" target="_blank" rel="noopener noreferrer"><strong>LotusMake</strong></a> (<a href="https://lotusmake.com/c/frosty40/projects/angelx/fund" target="_blank" rel="noopener noreferrer">donate</a>).</sub>
</p>
