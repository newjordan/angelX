# angelX 0.2.88

Native multimodal tool vision, incremental process inspection, detached
`proc_run` daemon survival, the `v1–v28` coding-harness upgrades, the
`polyglot-v1` regression kit, and the `/supermodal` GPU tuning cartridge.

## Upgrade

```sh
angelX update
```

Or install fresh with the one line in the [README](../README.md). From a source
checkout, `git pull` and run `./bin/angelX` again.

## Coding harness & runtime

- **Native multimodal tool attachments (`ANGEL_VISION_NATIVE=1`).** Image reads
  and tool visuals normalize in pure Rust (`<=1280px` JPEG) and attach cleanly
  across supported providers, with optional sliding-window capping via
  `ANGEL_VISION_NATIVE_MAX_IMAGES` (defaults to `0` to preserve prompt cache).
- **Incremental `proc_status` and resilient `proc_run` daemons.** Background
  process output streams incrementally through `proc_status`. Persistent servers
  and daemons launched via `proc_run` run in env-scrubbed detached sessions so
  they survive turn boundaries, while `stopped_background_notice` points
  background `&` shell jobs directly toward `proc_run`.
- **Harness `v1–v28` upgrades.** Tighter recovery, trajectory and compaction
  handling, search wheel improvements, `deli` loop runway guardrails, Codex
  ImageGen preview integration, and `agy_delegate` support.
- **`polyglot-v1` regression kit (`bench/polyglot`).** Reproducible 136-task
  multilingual suite with metering proxy, grader, compare gate, and published
  DeepSeek baseline. Verified zero-regression (`8/8` lean gate pass, `-30%`
  calls, `-25%` input tokens vs `0.1.91` baseline).

## Plugins & Knights Wish

- **SuperModal RTX Hypertuner (`/supermodal`).** Cartridge and serving study
  including Gemma-4 SM120 cuBLAS/Triton patches and controlled SGLang receipts.
- **Strata & caves polish.** Unified cave movement, strata tuning, and
  realm-host / web fixes on top of [0.2.87](RELEASE_0.2.87.md).
