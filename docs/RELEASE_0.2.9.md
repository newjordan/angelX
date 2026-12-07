# angelX 0.2.9

*A sword in modern times, if the pen ever was.*

> **Recognition & Standing:** **#1 Runta FrontierHarness Arena — [DeepSeek-V4.1-Flash (92%)](https://arena.frontierharness.org/deepseek-v4.1-flash-1017/) & [GLM-5.3 (81%)](https://arena.frontierharness.org/glm-5.3/)** · **#1 [OpenRSI (Yukon)](https://www.yukon.org/openrsi)** · **NVIDIA Inception Program Member**

Pareto-frontier coding harness upgrades, **The Window Into the Model's
Computer** across the Agent Bay and Mini-World, the redesigned Arthurian-cyber
**Autonomous Loop Console** (`/loop`) with bespoke Night-Watch procedural art,
a unified modal HUD with a live floating `/` command palette, the clean architectural runway for the
upcoming **Krypton** update.

## Upgrade

```sh
angelX update
```

Or install fresh with the one line in the [README](../README.md). From a source
checkout, `git pull` and run `./bin/angelX` again.

## Coding harness — Pareto frontier

- **Guarded-mode read parallelism & segmented dispatch.** In default approval
  mode (`ActionCapsuleMode::Approve`), approval-free read-only tool batches now
  execute concurrently instead of serializing behind action-capsule checks, and
  mixed read/write turns automatically segment into concurrent read waves around
  serialized mutations (`batch_segments_for_dispatch`). Expanded parallel-safe
  footprints cover `web_fetch`, `self_map`, `proc_list`, `proc_status`,
  `gpu_stat`, `fleet_status`, `vast_instances`, GET/HEAD `http_request`, and
  observe-only `browser`/`desktop` inspections.
- **Full `dispatch_parallel_segment` parity.** Parallel segments now inherit
  `deny_actions`, `hop`, `formation_budget`, `formation_role`,
  `formation_request_wall`, and `SubcallDepthGuard::inherit`, record per-call
  timing, honor tool-idle and watchdog escalations, preserve full `"tool
  error:"` summaries, and emit `TurnEvent::Media`.
- **Cache-stable prompt prefix preservation.** `maybe_auto_recall` no longer
  strips prior turns' recall notes out of the already-cached prefix when Turn 2+
  fires — only the recall note immediately before the latest user anchor is
  replaced, preserving byte-exact provider prompt-cache hits across multi-turn
  sessions.
- **Cache-safe forward tail inspection dedup.** Under `cache_stable` mode,
  `maybe_dedupe_tail_inspection_results` collapses repeated identical read-only
  inspections in the newly appended hop tail (`>= tail_start`) without mutating
  a single byte of the cached prefix, while respecting `effect_epoch` so reads
  after any mutating call are never collapsed.
- **Zero-churn `HandleStore` & token accounting.** `HandleStore::put` now
  indexes payloads by `(HandleKind, sha256)` for O(1) deduplication without
  duplicate storage or unnecessary evictions. Removed a redundant full-history
  plus tool-schema token re-scan at the compaction boundary in `turn/mod.rs`.
- **Six-class tool-call salvage & SSE stream hardening.** Fixed unclosed
  markdown fences, trailing escapes and stray closers in `close_and_clean`,
  double-encoded JSON string arguments (`UnwrappedString`), XML
  `<parameter=k>v</parameter>` prose calls, scavenged-call repair routing, and
  index-less `delta.tool_calls` collisions in `StreamAccumulator::apply_chunk`
  (plus restored `lift_tool_images_to_user` for native tool vision).

- **Zero-blocking cloud startup metadata fast-path.** `HttpClub` resolves
  context windows directly from `static_model_window` in `0 ms` for known cloud
  models and closed-weight seats behind uncontracted loopback metering proxies
  (such as FrontierHarness / Runta / polyglot harnesses), eliminating `400–1,200 ms`
  of blocking `/props` and `/v1/models` HTTP round trips before Hop 1 while
  keeping live probing intact for local llama.cpp/vLLM servers.
- **Compaction cache-prefix protection & Responses replay hygiene.**
  `maybe_start_bg_compact`, `maybe_compact_measured`, and
  `maybe_compact_for_turn_measured` no longer strip auto-recall notes before a
  splice actually commits (`compaction_summary_window` filters them from the
  summarizer instead), preventing prompt-cache invalidation during background
  compaction or anti-thrash bailouts. `clear_tail_responses_replay` now clears
  orphaned OpenAI Responses replay blobs across background splice,
  reservation-compact, and history prune paths.
- **O(N) Anthropic thinking capture, pre-populated tool inputs & sub-second retry.**
  `ThinkingCapture::append` mutates thinking/signature strings in place instead
  of O(N²) cloning per SSE delta; `deepseek_messages` preserves pre-populated
  `tool_use.input` objects on `content_block_start`; `retry_after_from_headers`
  honors sub-second `retry-after-ms` and fractional `retry-after` seconds; and
  `parse_rate_limit_headers` parses Anthropic RFC 3339 reset timestamps and
  token-bucket headers.
- **Memoized `.gitignore` walks, SIMD grep prefiltering & Unicode-safe fuzzy search.**
  `nav::discovery::Policy` memoizes per-directory allow decisions to avoid
  O(depth² × files × rules) `.gitignore` re-walks; `grep` uses a whole-file
  multiline SIMD prefilter plus zero-allocation `context == 0` scanning;
  `fuzzy_score` handles multi-character Unicode lowercasing (`İ` U+0130) without
  panicking; and `apply_freeform_patch` records `hashline` snapshots after clean
  commits so follow-up edits skip redundant `read_file` hops.
- **Zero-waste task-mode execution (`post_write_verdict`, `call_autotest`, `str_replace` recovery & preread/recon dedup).**
  `post_write_verdict` (`cargo check`/`node --check`/`py_compile`) now skips
  redundant syntax checks whenever a later tool call in the same batch already
  runs tests (`batch_tested_after`), cutting harness tool overhead by **99.7%**
  (`13,816 ms → 40 ms` on Block 1; `71 ms` total across all 10 polyglot tasks);
  `call_autotest` skips wasted test runs when no preceding write call in the
  batch succeeded; `infer_missing_str_replace_paths` safely recovers omitted
  `"path"` arguments when `"old"` matches uniquely in one recently edited
  workspace file; and small workspaces already loaded verbatim by
  `preread_small_workspace` skip duplicate V8 `task_recon_message` runs (`0 ms`
  recon overhead, cutting Hop-1 prompt tokens ~25% while keeping `task_recon`
  intact on large repositories).
- **Verified live head-to-head on Z.AI `glm-5.3-flash` (Prime Verifiers `polyglot-20260921`, 10 tasks across Blocks 1 & 2).**
  Across all 10 polyglot tasks (Rust, C++, Python, JavaScript; `temperature=0.0`,
  `reasoning_effort=low`), `angelX 0.2.9` passed **10/10 in `154.1 s`**
  (`107.2 s` model, `46.8 s` harness with `71 ms` total tool overhead, `20`
  turns, `121,788` total input / `78,012` uncached / `6,966` output tokens)
  versus `pi` v1.8.0's **10/10 in `247.5 s`** (`177.1 s` model, `70.3 s`
  harness, `75` turns, `248,970` total input / `131,722` uncached / `7,677`
  output tokens) — **1.61× faster wall time (`1.86×` on unseen Block 2), 3.75×
  fewer turns, 51% fewer total input tokens, 41% fewer uncached input tokens,
  and 9% fewer output tokens** (and **1.63× faster / 4.0× fewer turns / 79%
  fewer input tokens** than pinned `angelX 0.1.2` on Block 1).
- **Qwen4 native effort ladder, universal reasoning-loop protection & cleaner test diffs.**
  Added native Qwen4 model detection (`is_qwen4_model`, `QWEN4_HTTP_EFFORT_LEVELS`
  `["none", "low", "high", "xhigh"]`, `docs/telemetry/model-calibration.toml`
  `Qwen4-35B-A3B` default `low`), enabled streaming verbatim reasoning-loop
  detection (`detect_reasoning_repetition_loop`) universally across all models,
  added low-effort Qwen4 runaway-thinking abort with automatic `none` +
  `tool_choice="required"` retry recovery (`ANGEL_QWEN4_THINK_ABORT_SECS`),
  stopped replaying prior-turn `reasoning_content` on Qwen4 by default
  (`ANGEL_QWEN4_REPLAY_REASONING_MAX_BYTES=0`) to prevent multi-turn `<think>`
  length imitation and context bloat, and raised `run_tests` failure detail from
  `1,500` to `3,200` bytes so Jest/pytest/Cargo assertion diffs land on Hop 1.
  On the 10-task `Qwen4-35B-A3B` killer set (Toymaker BF16 + Engram + MTP3 —
  targeting the exact tasks where `0.2.88` lost 26 minutes to `pi` on
  Polyglot-136), `angelX 0.2.9` jumped from `0.2.88`'s **8/10 in `2,902.6 s`
  (`48.4 min`, `680k` in, `73.4k` out, `56.9k` reasoning)** to **10/10 in
  `976.9 s` (`16.3 min`, `53.2 s` median wall vs live `pi` v1.8.0's `55.0 s`,
  `43` turns vs `84` (`1.95×` fewer), `374k` input vs `473k` (`-21%`), `25.1k`
  output vs `27.4k` (`-8%`), and `9.2k` reasoning (`-84%` vs `0.2.88`))**,
  winning 6 of 10 tasks head-to-head and solving 4 of 10 in a single turn.
- **Full Polyglot-136 (`Qwen4-35B-A3B`) sweep — outright #1 on accuracy, speed, and token efficiency.**
  Across all 136 tasks (Toymaker BF16 + Engram + MTP3, `effort=low`, `-c 1`, 600s deadline, external `grade.py`), `angelX 0.2.9` solved **133 / 136 (`97.8%`)** — **Python `33/34`, JavaScript `48/48 (100%)`, C++ `23/24`, Rust `29/30 (96.7%)`** — finishing in **`232.2 min` (`3h 52m`)** at **`46.7 s` median wall (`44.0 s` solved)** across **`537` API calls (`3.95`/task)**, **`5.47M` total tokens** (`148.5k` reasoning, `-45.2%` vs `0.2.88`), **`0` malformed tool args**, **`0` non-zero exits**, and **`0` wire/HTTP errors** (`35` intentional runaway-thinking guard rescues). That beats prior `angelX 0.2.88` (`132/136`, `253.4 min`, `55.1 s` median), `Pi 1.8.0` (`132/136`, `254.1 min`, `66.6 s` median, `1,012` API calls, `7.37M` tokens), `OpenCode 2.4.5` (`127/136`, `380.6 min`, `102.3 s` median, `10.66M` tokens), and `OMP 19.4.4` (`126/136`, `424.1 min`, `123.2 s` median, `15.85M` tokens) on every single axis.

## Braille Book Legend — Volume X Combos (`⣿`)

- **Compound multi-discipline chords (`⣿⠁`..`⣿⠓`).** Expanded the Braille
  routing tree with 8-dot chapter **`⣿` (`combos`)**: single-stamp chords
  (`⣿⠁` `parallel-fan`, `⣿⠃` `surgical-patch`, `⣿⠉` `green-stop`, `⣿⠙`
  `cache-lock`, `⣿⠑` `narrow-probe`, `⣿⠋` `krypton-sprint`, `⣿⠛`
  `compact-receipt`, `⣿⠓` `parallel-verify`) whose pages compose live book
  routes (`⠺⠉`, `⠍⠙`, `⠧⠊`, `⠺⠓`, …) that `read_file ledger://⣿<digit>`
  expands dynamically through the active catalog. `book::introduction` introduces
  each combo once on first sighting so repeat stamps ride as two braille cells;
  `⣿⠙` (`cache-lock`) fires automatically when cache-safe forward tail dedup
  folds an unchanged repeated read.

## The Window Into the Model's Computer

- **Six-channel live subsystem radar.** The Agent Bay now surfaces a real-time
  **Model's Computer** indicator (`READ · NET · BUILD · VIS · TEAM · MEM`) with
  dynamic bay titles (`Browsing`, `Searching`, `Testing`, `Building`, `Inspecting`,
  `Consulting`, `Editing`) and a plain-English readout of what the model is
  actively doing on its machine right now.
- **Modern tool coverage in Realm telemetry.** `crates/realm-host` activity
  classification now maps `browser`, `desktop`, `vision_look`, `imagegen`,
  `video`, `code_mode`, `graph`, `consult_model`, `code_review`,
  `agy_delegate`, `gpu_stat`, `fleet_status`, `vast_instances`, `proc_*`,
  `lsp_*`, and search/build/test `shell` commands to attributable Realm
  landmarks and heralds, mirrored directly on the Mini-World frame header and
  live caption footer.

## Cockpit craft & visual identity

- **Autonomous Loop Console (`/loop`) & Night-Watch art.** Replaced the
  mismatched racing menu with an Arthurian-cyber Autonomous Loop Console in
  angelX's steel-blue & phosphor HUD palette: clear `ITERATIONS`/`ROLLS`,
  `TIME LIMIT`, and `TOKEN CAP` controls, a live run-envelope summary row, a
  bespoke self-contained `night_watch` procedural art layer (moonlit Keep,
  phosphor orbital arc, illuminated Excalibur crest, and orbital watch ticker in
  both Glass RGBA and Terminal Braille — cleanly decoupled from incomplete
  delve modules), and an upgraded running ticker with clipped objective and
  progress bar.
- **Unified modal HUD, interactive `/` palette & semantic transcript.**
  Standardized `/setup`, `/browser`, Formation THINK pickers, and Action Approval
  cards onto `hud_modal_block` (`HUD_MODAL_BG` / `HUD_PICK_BG`), added scroll
  windowing to `/browser` and Formation THINK pickers, added semantic urgency
  tints to Action Approvals (`Approve` emerald, `Allow all` & border gold, `Deny`
  crimson), and upgraded the floating `/` command palette with `↑`/`↓` row
  selection, `Tab` completion, `Enter` auto-commit on incomplete prefixes, and
  `(6 of N)` match counts. Unified diffs in `Role::System` (`/diff`) and fenced
  ```` ```diff ```` blocks now render with semantic emerald/crimson/gold/blue
  highlighting, live tool-strip heralds show `▸`/`▾` disclosure cues beside the
  rail clock, and the Agent Bay reasoning scrollbar uses the unified HUD `·`/`●`
  rail.

## Preparing for the Krypton update

`0.2.9` establishes the clean structural runway for the upcoming **Krypton**
update — decoupled from incomplete delve/planet prototypes, verified against
every repository lock and boundary gate, and ready for Krypton-class frontier
model routes, parallel computer-use fans, and live subsystem telemetry. See
[KRYPTON-PREP.md](KRYPTON-PREP.md) for the full readiness ledger and landing
checklist.
