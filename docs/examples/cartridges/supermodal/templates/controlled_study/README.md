# Controlled `$5`/Harness Scientific Comparison Protocol

Use this template kit to run apples-to-apples **Improvement per Dollar (`ΔPass@1/$`, `% tok/s gain/$`, `$/+1% gain`)** studies comparing `/supermodal` (`angelX` + Modal + Hyperflare) against a locked Control and competitor harnesses under an identical `$5.00` hard cap per arm.

## Protocol Rules
1. **Shared Frozen Control:** Every arm starts from the exact same base model revision, GPU (`RTX-PRO-6000`), and SHA-256-locked dev + held-out verifier suites.
2. **Equal Budget Cap:** Every arm enforces `budget.max_budget_usd = 5.00` via `ledger.jsonl` + reconciled `modal billing report`.
3. **Zero Leakage:** Iterative mutations evaluate only on `dev`; final scoring runs once on untouched `heldout` inside `promote`.
4. **Apples-to-Apples Ranking:** After all arms finish and reconcile billing, run:
   ```sh
   supermodal-cli compare arms/control arms/supermodal-angelx arms/rival-harness
   ```
   to emit the empirical **Improvement per Dollar** leaderboard.
