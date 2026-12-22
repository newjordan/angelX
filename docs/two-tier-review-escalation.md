# Two-tier review escalation

Doctrine ported from the opencode ECC harness review gate (see
lazarus-parity-memory knowledge/angel-harness-scan-2026-12.md). This is a
practice, not new code: it maps onto angelX's existing `code_review` and
`consult_model` tools.

## The gate

1. **First pass — session model.** Every non-trivial change gets a review by
   the model that made it, with a fresh context: `code_review` (self) or a
   `spawn` seat. The mandate is breadth: correctness, safety, obvious drift.
2. **Escalation — fresh second pass.** When the first pass raises a judgement
   call (a design trade-off, a subtle invariant, a contested diff), escalate
   to a second reviewer with a *narrower* mandate: `consult_model` or a
   `spawn` seat with the `reviewer` persona. The value is the separate
   context, not a different model — "a fresh second pass with a narrower
   mandate, not a different model."

## Rules

- Escalation is mandatory for judgement calls, optional for mechanical ones.
- The second pass sees the diff and the first pass's findings, not the whole
  session.
- A second pass that disagrees does not auto-win: the disagreement is
  reported to the operator with both readings.
- Never review with the same context that wrote the code and call it done.

## Why

The ECC harness learned this the hard way: a single reviewer sharing the
author's context ratifies the author's blind spots. A separate context with a
narrow mandate catches what the author's context cannot see.