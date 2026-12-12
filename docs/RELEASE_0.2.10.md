# angelX 0.2.10 — The Lean Core & Optical Glass Update

*A sword in modern times, if the pen ever was.*

> **Core download cut by ~88%:** from **569 MB → ~69 MB** compressed (**864 MB → ~138 MB** unpacked). Core `angelX` now ships **Optical Glass + the coding CLI + Mini-Stage** — The Delve (co-op dungeon, kingdom overworld, and game assets) lives in its own optional cartridge.

## Upgrade

```sh
angelX update
```

Or install fresh:

```sh
curl -fsSL https://raw.githubusercontent.com/newjordan/angelX/main/install.sh | sh
```

Want The Delve too? Opt in during install (or plug it in anytime later):

```sh
curl -fsSL https://raw.githubusercontent.com/newjordan/angelX/main/install.sh | sh -s -- --with-delve
```

## What's New

### Optical Glass UI, 4 Themes & Rising-Fire Fantasia
- **Four visual themes (`Frost`, `Dark`, `Neon`, `Matrix`) & `/settings` overlay (`cockpit/src/ui/views/settings_view.rs`):** Switch live between Frost (cool translucent optical glass), Dark (obsidian slate), Neon (frost-glass lighting with crisp luminous edge highlights), and Matrix (phosphor emerald), framed over the translucent Frostmark optical-glass watermark (`brand/frostmark.png`).
- **Fluid rising-fire Fantasia status line (`crates/gpu/src/glass.wgsl`, `cockpit/src/ui/orrery.rs`):** Rebuilt the live status ribbon with asymmetric buoyant rising-flame motion from its initial Core weld, curl-advected harmonic turbulence, upward thermal glow, curve-riding embers, and a fluid rising braided helix during file reads — paired with the borderless frozen-lake Orrery and inset SDF button/pill lighting.
- **Docked tool action tab & upward-expanding drawer (`cockpit/src/ui/toolstrip.rs`):** Compact docked top-left tool control tab with smooth hover-reveal/click drawer expansion, theme-tinted Excalibur and Mountain startup intros, hi-res Bayer dotmax art, and the Camelot `/loop` interface.

### Lean Glass + Coding CLI Core (~88% smaller)
- **Delve split out as a cartridge (`docs/examples/cartridges/delve/`):** `cockpit/Cargo.toml` no longer enables `delve` in `default` features, `angel-web-bundle` WASM is gated behind the `delve` feature, unused `terrain-forge` was removed from core, and release builds strip symbols.
- **Built-in Mini-Stage visual feedback engine (`cockpit/src/console/mini_stage.rs`):** Core `angelX` keeps instant peripheral glanceability without shipping game assets. A lightweight animated agent avatar travels live across the six landmarks of the model's computer (**Scriptorium** [Read], **Smithy** [Edit/Build/Test], **Gatehouse** [Online], **Observatory** [Research/Vision], **Round Table** [Council/Swarm], **Chapel** [Memory/Compaction]) around the central **Keep**, with automatic visual alerts when a model appears stuck.
- **Lean runtime packaging & separate Delve archives:** `scripts/release/package-prebuilt.sh` packages only the runtime files needed by Glass and the coding CLI alongside `angel`, `angel-sandbox`, and `glass`, while `scripts/release/build-delve-cartridge.sh` and `scripts/release/package-delve-cartridge.sh` build standalone `angelX-delve-<platform>.tar.gz` bundles installed into `~/.angelX/cartridges/delve`.
- **Clean launcher routing (`bin/angelX`):** Defaults to `ANGEL_DELVE=0`, supports `--delve` / `--no-delve`, and automatically routes interactive prebuilt sessions to `~/.angelX/cartridges/delve/bin/angel-delve` when the cartridge is plugged in while keeping headless/CLI runs lean.

### Harness Speedups, Persistent WebSocket & Loop Hardening
- **Persistent OpenAI Responses WebSocket transport (`cockpit/src/agent/openai_codex/ws.rs`, `crates/serve/src/ws.rs`):** Zero-dependency `wss://chatgpt.com/backend-api/codex/responses` (`OpenAI-Beta: responses_websockets=2026-02-06`) over `rustls` + `ring`, with incremental `previous_response_id` delta chaining, sticky `__oailb`/`__cflb` cookies, 16 KiB chunked TLS writes, `EINTR`-safe socket IO, RFC 6455 Ping/Pong keepalive + `TCP_USER_TIMEOUT` dead-socket detection (`0` silent WS hangs across 89 live TB2 trials with 44 live `ws_pong` replies), proactive 45-minute max-age socket rotation, and transparent HTTP SSE fallback.
- **ChatGPT OAuth prompt caching (`role: "developer"` promotion):** Moving large system instructions into `input[0]` (`role: "developer"`) with a short constant top-level `"instructions"` lifts TB2 prompt cache hit rate from **`61.4% → 83.9%`** (full 89) / **`85.5%`** (paired 58) while cutting uncached input tokens **`-34.8%`** vs Codex CLI.
- **Small-workspace essential tool profile & local-model latency recovery:** Automatically trims Hop-0 tool schemas on compact single-exercise repos (saving ~1,195 tokens on Hop 1), restores Qwen4 low-effort think-abort ceilings, prevents `cd <dir> && <test> | tail` shell verification false negatives, and fixes stale command/state tracking.
- **Autonomous `/loop` & nested-repo hardening (`cockpit/src/drive/loop_ctl.rs`, `cockpit/src/drive/loop_ctl/evidence.rs`):** Fixed workspace edit/fingerprint detection inside nested `.git` directories, added exponential backoff on unreachable external compactors with clean in-process fallback, and removed rigid global gain thresholds from Search Wheel directives.
- **First-class Daybreak Blue option (`--daybreak`, `ANGEL_DAYBREAK=1`, `/daybreak`):** Supports authorized Daybreak Blue routing across WSS and HTTP with permanent fail-fast classification when a session requires hardware-key re-authentication (`0` retry loops).

### Verified Zero-Caveat Benchmarks (`2026-12-10`, final `0.2.10` release binary)
Both suites ran end-to-end on the exact same portable `0.2.10` release binary with stock unprimed containers and official graders:

- **Terminal-Bench 2.0 (full 89 tasks, `gpt-6.2-sol`, `medium`, Harbor `0.27.0`, stock unprimed Docker, `n=6`):**
  - **Full-89:** **`69 / 86` (`80.2%`)** excluding 3 OpenAI server-side Daybreak Blue hardware-key auth blocks (`69 / 89` = `77.5%` raw), **`0 / 89` exceptions**, **`0` WS hangs**, **`1h 02m 26s`** wall time, **`13.09 M`** total input (`83.9%` cache), **`359.1k`** output.
  - **Paired `58 / 58` clean-valid vs Codex CLI `0.174.0`** (excl. 2 Daybreak Blue server auth blocks):
    - **Pass rate:** **`49 / 58` (`84.5%`) = Codex `49 / 58` (`84.5%`)** — exact tie (`0 / 89` exceptions vs Codex `4 / 64` `AgentSetupTimeoutError`).
    - **Speed:** Total wall (`exec + setup`) **`2.15 h` vs `7.85 h` (`-72.6%`, `3.66×` faster)**; setup sum **`44.1 s` vs `20,945.7 s` (`475×` faster)**; total `p50` **`82.0 s` vs `453.6 s` (`5.53×` faster)**; bare exec `p50` **`81.1 s` vs `81.1 s` (exact tie)**.
    - **Tokens:** Total input **`9.56 M` vs `26.54 M` (`-64.0%`)**, uncached input **`1.38 M` vs `2.12 M` (`-34.8%`)**, output **`235.1k` vs `243.0k` (`-3.2%`)**, cache hit **`85.5%`** vs `92.0%`.
- **Polyglot-136 — Local `Qwen4-35B-A3B` (`vLLM`, `effort=low`, `--jobs 1`, `600s` limit, official `grade.py`):**
  - **`133 / 136` (`97.8%`)** with **`34 / 34` (`100%`) Python sweep**, **`221.5 min`** total agent time (`-10.7 min` / `-4.6%` faster than `0.2.9`'s `232.2 min`; C++ `p50` **`28.1 s`**, `-33.9%`; TTFT `p50` **`848 ms`**, `-24.4%`), **`4.05 M`** input tokens (`-20.8%` vs `0.2.9`'s `5.11 M`), **`341.9k`** output (`-4.0%`), **`479`** API calls (`-10.8%`), **`0` bad args**, **`0` non-zero exits**.
- **Polyglot-136 — DeepSeek V4.1 Flash (`thinking: off`, `--jobs 1`, `2026-12-07`):** **`136 / 136` (100%)** in **`19.7 min`** (`-23%` vs `0.1.91`'s `25.7 min`; `6.4s` median), **`2.88 M`** input (`-60%`, `80%` cached), **`326`** calls (`-56%`), **`127k`** output (`-32%`), **`$0.17` total**.
- **Polyglot-136 — GLM-5.3-Flash (`thinking: low`, `--jobs 1`, `2026-12-07`):** **`136 / 136` (100%)** (up from `135/136` on `0.1.91` and `132/136` on ZCode) in **`44.6 min`** (**`3.77×` faster** than `168.1 min`), **`3.29 M`** input (**`3.24×` fewer** than `10.66 M`).

<p align="center">
  <img alt="Terminal-Bench 2.0 — angelX 0.2.10" src="images/bench/tb2-v0210-sol62.png" width="100%">
</p>
<p align="center">
  <img alt="Polyglot-136 Local Qwen4-35B-A3B — angelX 0.2.10" src="images/bench/polyglot136-qwen4.png" width="100%">
</p>
<p align="center">
  <img alt="Polyglot-136 DeepSeek V4.1 Flash — angelX 0.2.10" src="images/bench/polyglot136-v0210-deepseek.png" width="100%">
</p>
<p align="center">
  <img alt="Polyglot-136 GLM-5.3-Flash — angelX 0.2.10" src="images/bench/polyglot136-v0210-glm.png" width="100%">
</p>

### Community Contributions (thanks `@tryingET`!)
- **Local `0600` control socket & `SessionStart` announcement (#32 / #35, `cockpit/src/app/control_socket.rs`):** Live cockpit sessions expose a per-PID Unix domain socket (`0600`) for external `state`, `submit_turn` (with idempotency key deduplication), and `subscribe` live state streaming, announced through the `SessionStart` hook (`ANGEL_CONTROL_SOCKET`). Includes cross-platform POSIX `libc::kill(pid, 0)` liveness probing for macOS & Linux and byte-bounded UTF-8 line framing across buffer boundaries.
- **Single-hop symlinked skill directories in user skill roots (#36):** Absolute user-owned skill roots (`~/.claude/skills`, `~/.config/opencode/skills`, `~/.agents/skills`, `ANGEL_SKILLS_DIR` / `~/.angelX/skills`) now resolve single-hop top-level symlinked skill directories (supporting dotfile managers like `stow` / Nix / chezmoi), while strictly confining `SKILL.md` and supporting files inside the canonicalized target directory and keeping `RESOLVE_BENEATH` intact on workspace/untrusted roots and nested symlinks.

### Prebuilt Release Polish
- **Canonical path remapping on macOS:** `scripts/release/build-prebuilt.sh` and `scripts/release/build-delve-cartridge.sh` resolve checkout roots with `pwd -P` so macOS `/tmp` → `/private/tmp` symlinks never leak host paths into release binaries.
