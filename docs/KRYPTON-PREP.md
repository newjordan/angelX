# Krypton Update — Architecture & Readiness Ledger

**Baseline:** `angelX 0.2.9`
**Purpose:** Keep the runway for the upcoming **Krypton** update clean,
decoupled, and measurable so Krypton lands directly on a Pareto-verified
harness and unified visual shell without fighting legacy debt or incomplete
game prototypes.

## 1. Clean seams established in 0.2.9

| Subsystem | 0.2.9 Seam | Why it matters for Krypton |
| --- | --- | --- |
| **Guarded dispatch** | `batch_segments_for_dispatch` + `ActionCapsuleMode::Approve` read parallelism | Frontier Krypton runs fan out 4–12 inspections per hop (code, web, browser, desktop, fleet). Reads now run concurrently even with human-in-the-loop approvals enabled; mutations remain serialized and capsule-gated. |
| **Prompt-cache stability** | Append-only `maybe_auto_recall` + forward tail dedup (`maybe_dedupe_tail_inspection_results`) + O(1) SHA-256 `HandleStore` | Long Krypton sessions live or die by prefix-cache hit rate. Both recall injection and duplicate-read folding now preserve byte-identical cached prefixes while keeping context lean. |
| **Tool-call resilience** | 6-class salvage in `tool_parse.rs` + indexless SSE `tool_calls` accumulation + `lift_tool_images_to_user` | Tolerates streaming quirks, wrapped JSON strings, unclosed fences, XML-ish prose parameters, and native multimodal tool outputs across diverse provider relays. |
| **Model's Computer bus** | `ComputerSubsystem` (`READ · NET · BUILD · VIS · TEAM · MEM`) in `agent_view.rs` + `world_viz::activity` in `crates/realm-host` | Any new Krypton tool or remote worker plugs into one classifier and immediately drives the Agent Bay radar, dynamic bay title, and Mini-World landmark/herald footer. |
| **Decoupled visual shell** | Self-contained `night_watch` art in `loop_card.rs`, unified `hud_modal_block`, floating `/` palette | Flagship coding surfaces (`/loop`, `/setup`, `/browser`, `/moa`, approvals) no longer depend on unfinished `delve` / planet art or rogue palettes, and compile cleanly with `--no-default-features`, `--features delve`, and `--features glass,delve`. |
| **Release & supply chain** | `cockpit/Cargo.toml`, `package.json`, lockfile SHA-256 digests in `release/supply-chain-policy.json`, `scripts/release/release-evidence.mjs` | Version bumping, public allow-list curation are reproducible and automated. |

## 2. Krypton landing checklist

Before tagging or promoting Krypton on top of `0.2.9`:

1. **Route & calibration profiles**
   - Add Krypton model route slugs, context ceilings, and reasoning-effort ladders
     to the club registry and `lib/control/` calibration tables (keep prompt-cache
     stability default-on and verify with `http__prefix_stability_tests`).
   - Run the offline `bench/polyglot` compare gate against the `0.2.9` baseline
     before opening paid live-API sweeps.
2. **Parallel & computer-use verification**
   - Register any new Krypton read-only tools in `footprint.rs` (`is_parallel_safe`
     or `is_read_only_dynamic_call`) so they automatically join concurrent read
     segments in `Approve` mode.
   - Map any new Krypton tools in both `crates/realm-host/src/world_viz/activity.rs`
     and `cockpit/src/ui/views/agent_view.rs` (`classify_computer_activity`) so the
     6-lamp Model's Computer radar reflects every active capability.
3. **Hard repository gates (all must stay green)**
   - `bash scripts/check/check-locks.sh` (locked harness files untouched)
   - `bash scripts/check/check-plug-boundary.sh` (`<= 5` delve gates, 0 stray game names)
   - `bash scripts/check/check-legacy-terminal-boundary.sh`
   - `python3 scripts/check/check-active-connections.py`
   - `npm run test:release`
   - `cargo check --locked --manifest-path cockpit/Cargo.toml --no-default-features`
   - `cargo test --locked --profile devfast --manifest-path cockpit/Cargo.toml --no-default-features --features delve --bin angel`
   - `cargo test --locked --profile devfast --manifest-path cockpit/Cargo.toml --no-default-features --features glass,delve --bin angel -- loop_card approval_view setup_view`
4. **Launch media & visual proof**
   - Regenerate campaign posters via `node scripts/release-report/render-excalibur-posters.cjs`
     with Krypton telemetry figures and visually inspect every PNG before release.
   - Capture live Glass + Terminal screenshots via `ANGEL_PARETO_VISUAL_DUMP_DIR`
     and inspect every updated surface.
