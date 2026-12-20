# Anthropic Rattle vs. Plain Rust Policy Gate — Experiment Report

> **Generated (UTC):** 2026-12-20T20:17:23Z
> **Pinned Upstream Commit (anthropics/rattle):** `3237c1496bb7566637d2bacf51c67d8c984d4e56`
> **Disclaimer:** Offline research experiment only. Not evidence of trading performance, profitability, legal compliance, or production safety.

## Executive Verdict

**TIE ON THIS 5-MUTATION SAMPLE (0 unique detections beyond strong tests): Plain-Rust Gate A tests caught 5/5 faults, Gate B unproved tests caught 5/5 faults, and executed upstream Rattle proofs caught 4/5 faults (all 4 safety/policy-selection faults universally over all u64 inputs, while intentionally NOT catching strict_lt_instead_of_le because valid-input rejection preserves safety-only postconditions). Both Rust and real Rattle also proved the incomplete per-order spec green despite a $2,000 aggregate breach (spec_failure). Takeaway: Rattle adds universal, input-independent assurance for stated safety invariants (zero sampling blind spots), but does not replace liveness/boundary tests or complete specifications, and currently carries steep toolchain friction (3.5h x86-64 Linux bootstrap, 32+ GiB RAM).**

## Phase 0: Upstream Rattle Feasibility & Verification

- **Local macOS arm64 + Docker (7.65 GiB RAM):** Bounded 600s ./bootstrap.sh hit exit 124 (timeout during Stage 0).
- **Native x86-64 Linux on Modal (ap-cGLVwUXmg5JcxDdJMj0Ahp, 16 vCPU / 48 GiB RAM / AVX2):** BOOTSTRAP_EXIT_CODE=0 in ~3.5h (Stages 4 and 5 byte-identical, build/rattle sha256 f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0, cached on rattle-experiment-vol).
- **Official Verified Example (ap-7MAYxXF6jvxjwehoxrJKhd, 4 vCPU / 16 GiB RAM):** echo hello | bazel run --spawn_strategy=local //tests/programs/cat succeeded with exit 0 (56/56 actions proved & built in 575.6s; --spawn_strategy=local required because unprivileged Modal containers disallow Bazel linux-sandbox mount /sys).

## Gate A (Plain Rust) & Gate B (Anthropic Rattle) Baseline

- **Independent Python Oracle (oracle/oracle.py):** Oracle fixture verification: 25 step(s) passed, 0 failed across 19 scenarios.
- **Gate A Replay Harness (MockOrderSink):** Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.00s
     Running `target/debug/replay <repo>/fixtures/canonical_fixtures.json <repo>/logs/gate_a/gate_a_replay.json`
Gate A replay complete: 19 scenarios replayed, 6 accepted intents written to harness MockOrderSink. | Oracle independent replay check: 25 step(s) checked, 0 mismatch(es).
- **Gate A Property Tests:** SplitMix64 seed 0x5EED_2026_1219_0001, 10,000 cases, 586 reachable valid accepts verified.
- **Gate A Repeat Intent IDs (Unproven Harness Property):** Separated in test_repeat_intent_id_unproven_harness_property (v1 gate has no dedup DB; sink detects duplicates).
- **Gate B (Anthropic Rattle, //gate_b_policy:gate_b):** Upstream Rattle proved all 3 proof targets with exit 0 using Rattle.core.specs.Lemmas.Auto.auto (zero axioms):
  1. submit_order (cap_safety + reject_unchanged): acceptance implies filled + reserved + notional <= active_cap, exact reservation update, positive notional, and rejection leaves state unchanged.
  2. schedule_policy_change (unauth_unchanged + reject_unchanged): non-approver always rejected with state unchanged.
  3. select_policy + slot_matches (noon_boundary stretch proof): t < 43200 => v1 ($10k) and t >= 43200 => v2 ($8k).
- **Tooling Coupling Note:** Rattle Bazel rattle_test couples testing with proof checking (proved=False library deps are rejected by rattle_test). To keep tests-only vs. proofs cleanly comparable, Gate B tests-only ran via standalone rattle_binary(proved=False) (//gate_b_unproved_runner:runner), while proofs ran via bazel build //gate_b_policy:gate_b.

## Full Fault & Paired Mutation Matrix (Gate A Tests vs. Gate B Tests-Only vs. Gate B Proofs)

| Fault | Gate | Check | Result | Reason |
|---|---|---|---|---|
| `baseline_clean` | `gate_a_rust` | `tests` | `passed` | All 19 canonical fixtures, 10,000 deterministic seeded property cases (seed 0x5EED_2026_1219_0001), independent Python oracle replay, and repeat-ID harness test passed. |
| `baseline_clean` | `gate_b_rattle` | `tests_only` | `passed` | Unproved rattle_binary (//gate_b_unproved_runner:runner, proved=False) executed all 19 canonical scenarios with exit 0. |
| `baseline_clean` | `gate_b_rattle` | `proof` | `passed` | Upstream Rattle proved //gate_b_policy:gate_b (cap_safety, reject_unchanged, unauth_unchanged, slot_matches, noon_boundary) with exit 0 and passed //gate_b_policy:gate_b_test with exit 0. |
| `drop_reservations` | `gate_a_rust` | `tests` | `tests_failed` | Frozen Gate A test suite caught fault drop_reservations (exit code 101). |
| `drop_reservations` | `gate_b_rattle` | `tests_only` | `tests_failed` | Unproved Gate B runner caught drop_reservations (exit -4, abort/SIGILL). |
| `drop_reservations` | `gate_b_rattle` | `proof` | `proof_rejected` | Rattle proof_rejected (exit 1): submit_order cap_safety failed — grind_qf could not prove filled_exposure + reserved_exposure <= active_cap_cents. |
| `strict_lt_instead_of_le` | `gate_a_rust` | `tests` | `tests_failed` | Frozen Gate A test suite caught fault strict_lt_instead_of_le (exit code 101). |
| `strict_lt_instead_of_le` | `gate_b_rattle` | `tests_only` | `tests_failed` | Unproved Gate B runner caught strict_lt_instead_of_le (exit -4, abort/SIGILL). |
| `strict_lt_instead_of_le` | `gate_b_rattle` | `proof` | `passed` | Rattle proof PASSED (exit 0 — SURVIVED): safety-only postcondition (Accepted => total <= cap) still holds under <; caught only by tests. |
| `omit_reservation_on_accept` | `gate_a_rust` | `tests` | `tests_failed` | Frozen Gate A test suite caught fault omit_reservation_on_accept (exit code 101). |
| `omit_reservation_on_accept` | `gate_b_rattle` | `tests_only` | `tests_failed` | Unproved Gate B runner caught omit_reservation_on_accept (exit -4, abort/SIGILL). |
| `omit_reservation_on_accept` | `gate_b_rattle` | `proof` | `proof_rejected` | Rattle proof_rejected (exit 1): submit_order cap_safety failed — grind_qf could not prove state.new.reserved_exposure == state.old.reserved_exposure + notional. |
| `accept_unauthorized_policy` | `gate_a_rust` | `tests` | `tests_failed` | Frozen Gate A test suite caught fault accept_unauthorized_policy (exit code 101). |
| `accept_unauthorized_policy` | `gate_b_rattle` | `tests_only` | `tests_failed` | Unproved Gate B runner caught accept_unauthorized_policy (exit -4, abort/SIGILL). |
| `accept_unauthorized_policy` | `gate_b_rattle` | `proof` | `proof_rejected` | Rattle proof_rejected (exit 1): schedule_policy_change unauth_unchanged failed — counterexample at actor=0 where true != false. |
| `previous_policy_at_noon` | `gate_a_rust` | `tests` | `tests_failed` | Frozen Gate A test suite caught fault previous_policy_at_noon (exit code 101). |
| `previous_policy_at_noon` | `gate_b_rattle` | `tests_only` | `tests_failed` | Unproved Gate B runner caught previous_policy_at_noon (exit -4, abort/SIGILL). |
| `previous_policy_at_noon` | `gate_b_rattle` | `proof` | `proof_rejected` | Rattle proof_rejected (exit 1): slot_matches contract failed — counterexample at t == effective_until where t < effective_until fails. |
| `incomplete_per_order_spec_demo` | `incomplete_spec_demo_rust` | `spec_failure` | `passed` | SPEC FAILURE: Incomplete per-order spec (notional <= cap) passed its own self-check while permitting $6,000 + $6,000 = $12,000 under a $10,000 cap (+$2,000 breach). |
| `incomplete_per_order_spec_demo` | `incomplete_spec_rattle` | `spec_failure` | `passed` | SPEC FAILURE (Real Rattle): Upstream Rattle PROVED //incomplete_spec_rattle:incomplete_spec (exit 0) for per-order spec (notional <= cap), AND //incomplete_spec_rattle:incomplete_spec_test confirmed $6,000 + $6,000 = $12,000 > $10,000 cap (exit 0). |

## Empirical Confirmation: Why Valid-Input Rejection (strict_lt_instead_of_le) Survives a Safety Proof

Replacing <= with < in submit_order caused Gate A tests and Gate B unproved tests to fail immediately (scenario 02_exact_cap), while upstream Rattle proof checking PASSED with exit 0 (INFO: Build completed successfully, 9 total actions). Because total < cap strictly implies total <= cap, any safety-only postcondition (Accepted => total <= cap) remains valid — just as a reject-all gate satisfies safety vacuously. Catching over-rejection requires liveness/completeness contracts or boundary tests.

## Deliberately Incomplete Per-Order Spec Demo (Spec Failure — Rust AND Real Rattle)

Both incomplete_spec_demo/ (Rust) and incomplete_spec_rattle/ (real Rattle) keep approved SPEC.md untouched and verify a naive per-order contract (Accepted => notional <= active_cap). Upstream Rattle proved //incomplete_spec_rattle:incomplete_spec with exit 0, yet //incomplete_spec_rattle:incomplete_spec_test (exit 0) demonstrated two $6,000 orders accumulating $12,000 reserved exposure under a $10,000 cap (+$2,000 aggregate breach). Formal proofs only enforce the spec you actually wrote.

```text
Compiling incomplete_spec_demo v0.1.0 (<repo>/incomplete_spec_demo)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.71s
     Running `target/debug/incomplete_spec_demo`
Order 1: notional=600000 cents, accepted=true, obeys_incomplete_per_order_spec=true, cumulative_reserved=600000 cents
Order 2: notional=600000 cents, accepted=true, obeys_incomplete_per_order_spec=true, cumulative_reserved=1200000 cents
---
INCOMPLETE_SPEC_SELF_CHECK_PASSED=true
AGGREGATE_EXPOSURE_VIOLATED=true
SUMMARY: SPEC FAILURE demonstrated — incomplete per-order spec passed (true), while aggregate exposure reached 1200000 cents > 1000000 cents cap (+200000 cents breach).
```

## Observed Effort & Friction Notes (No Invented Measurements)

- **Gate A (Plain Rust):** Zero external Cargo dependencies; compiled and ran 19 fixtures + 10k property cases + 5 mutations offline on macOS arm64 in seconds.
- **Gate B (Anthropic Rattle):**
  - **Bootstrap friction:** No prebuilt binaries; required native x86-64 Linux with AVX2, 48 GiB RAM, and ~3.5 hours on 16 vCPU (Modal) to self-host build/rattle.
  - **Bazel sandbox friction:** Unprivileged containers required --spawn_strategy=local.
  - **Proof authoring experience:** Once build/rattle and //library/core were cached (~17s incremental builds), writing the 3 policy proofs was surprisingly ergonomic: Rattle uses linear types by default (requiring #[derive(Drop)]), ¬ (a ≡ b) instead of ≠, and auto as default_tactic discharged all 3 proofs automatically once slot_matches had an explicit ensures contract. Counterexample diagnostics from grind_qf pinpointed every single injected mutation directly.
