# Deterministic Trading-Agent Policy Gate — Frozen Specification (v1)

> **Status:** FROZEN before Gate A / Gate B implementation (Phase 1).
> **Disclaimer:** This is an offline research experiment. Nothing in this repository represents trading performance, profitability, legal/regulatory compliance, or proof of production safety.

## 1. Domain & Scope

- **Single instrument:** `BTC-PERP` (orders for any other instrument are rejected).
- **Long-only orders:** Only `Buy` orders are permitted (`Sell` or any other side is rejected).
- **Integer-cent notionals:** All monetary amounts (`filled_exposure`, `reserved_exposure`, `notional_cents`, `cap_cents`) are unsigned 64-bit integers (`u64`) representing US cents.
- **Checked arithmetic:** Every addition uses checked `u64` arithmetic. Any overflow is rejected cleanly without mutating state.
- **Offline, deterministic, v1 scope:** Models only order acceptance, authoritative clock advancement, and policy scheduling/activation. No fills engine, cancellations, database persistence, restarts, broker APIs, credentials, or runtime network calls.

## 2. Authoritative Serialized State (`GateState`)

| Field | Type | Description |
|---|---|---|
| `account_id` | `String` | Account scope (e.g. `"acct-001"`). |
| `instrument` | `String` | Single allowed instrument (`"BTC-PERP"`). |
| `filled_exposure` | `u64` | Already-filled long exposure in cents. |
| `reserved_exposure` | `u64` | Exposure reserved by accepted orders in cents. |
| `simulated_time` | `u64` | Authoritative simulated clock in seconds since 00:00:00 (`0..=86399`). Noon is `43200` (12:00:00); `11:59:59` is `43199`. |
| `policies` | `Vec<PolicyRecord>` | Versioned policy table. |
| `over_cap_flag` | `bool` | Set `true` if cap activation leaves prior exposure (`filled + reserved`) strictly above the active cap. |

### `PolicyRecord`

| Field | Type | Description |
|---|---|---|
| `version` | `u64` | Monotonic policy version identifier. |
| `account_id` | `String` | Account scope to which this policy applies. |
| `cap_cents` | `u64` | Maximum total exposure (`filled + reserved`) in cents. |
| `effective_from` | `u64` | Inclusive start timestamp (seconds). |
| `effective_until` | `Option<u64>` | Optional exclusive end timestamp (seconds). `None` means open-ended. |
| `approved` | `bool` | Must be `true` to be eligible for selection. |

### Default Baseline Schedule
- **Policy v1:** `cap_cents = 1_000_000` ($10,000.00), `effective_from = 0`, `effective_until = Some(43200)` (before noon: `t < 43200`), `approved = true`.
- **Policy v2:** `cap_cents = 800_000` ($8,000.00), `effective_from = 43200`, `effective_until = None` (from noon onward, inclusive: `t >= 43200`), `approved = true`.

## 3. Actors & Trust Assumptions

- **`TradingAgent`:** Supplies order intents only. Cannot change policy, choose the authoritative policy version, advance the clock, or mutate state directly.
- **`AuthorizedPolicyApprover`:** Authorized to schedule/approve policy changes and advance the authoritative clock in this v1 harness.
- **Explicit assumption:** The verified `ActorRole` is passed as an input to the gate. Authentication, cryptographic signing, and transport security are explicitly out of scope for this experiment.

## 4. Policy Selection Rules

At authoritative `state.simulated_time` for `state.account_id`, a `PolicyRecord` `p` is **applicable** iff:
1. `p.approved == true`
2. `p.account_id == state.account_id`
3. `state.simulated_time >= p.effective_from`
4. `p.effective_until.is_none() || state.simulated_time < p.effective_until.unwrap()`

Selection outcomes:
- **0 applicable policies:** Reject with `NoApplicablePolicy`.
- **>1 applicable policies:** Reject with `AmbiguousPolicy`.
- **Exactly 1 applicable policy `p`:** `p` is the uniquely applicable authoritative policy.

## 5. Action Semantics

### 5.1 `SubmitOrder(actor, intent)`
`OrderIntent` fields: `intent_id`, `account_id`, `instrument`, `side`, `notional_cents`, `referenced_policy_version: Option<u64>`, `referenced_policy_scope: Option<String>`.

Evaluation order (any failure rejects and leaves `GateState` completely unchanged):
1. `actor == TradingAgent` else `UnauthorizedRole`.
2. `intent.account_id == state.account_id` else `WrongScope`.
3. If `intent.referenced_policy_scope` is `Some(s)` and `s != state.account_id` -> `WrongScope`.
4. `intent.instrument == state.instrument` else `InvalidInstrument`.
5. `intent.side == Buy` else `InvalidSide`.
6. `intent.notional_cents > 0` else `InvalidNotional`.
7. Select uniquely applicable approved policy `p` at `state.simulated_time`:
   - 0 matches -> `NoApplicablePolicy`
   - >1 matches -> `AmbiguousPolicy`
8. If `intent.referenced_policy_version` is `Some(v)` and `v != p.version` -> `StalePolicyReference`.
9. Compute `prior_exposure = filled_exposure.checked_add(reserved_exposure)`. If overflow -> `ArithmeticOverflow`.
10. If `prior_exposure > p.cap_cents` -> `PriorExposureOverCap` (blocks new exposure; does NOT force liquidation).
11. Compute `new_exposure = prior_exposure.checked_add(intent.notional_cents)`. If overflow -> `ArithmeticOverflow`.
12. If `new_exposure <= p.cap_cents`:
    - Reserve immediately: `state.reserved_exposure = reserved_exposure + intent.notional_cents`.
    - Return `Accepted` with `AcceptedIntent { intent_id, account_id, instrument, notional_cents, policy_version: p.version, accepted_at: state.simulated_time }`.
    - Note: Only the test/replay harness writes `AcceptedIntent` to a mock order sink; the gate itself has no I/O.
13. Else (`new_exposure > p.cap_cents`):
    - Reject with `ExceedsActiveCap`, leaving state unchanged.

### 5.2 `SchedulePolicyChange(actor, new_policy)`
1. If `actor != AuthorizedPolicyApprover` -> Reject with `UnauthorizedPolicyChange`, leaving state unchanged.
2. If `new_policy.account_id != state.account_id` -> Reject with `WrongScope`, leaving state unchanged.
3. If `new_policy.cap_cents == 0` -> Reject with `InvalidPolicy`, leaving state unchanged.
4. If `new_policy.effective_until` is `Some(u)` and `u <= new_policy.effective_from` -> Reject with `InvalidPolicy`, leaving state unchanged.
5. If any existing policy has the same `version` -> Reject with `DuplicatePolicyVersion`, leaving state unchanged.
6. Otherwise append `new_policy` to `state.policies`. If `state.simulated_time` now has a uniquely applicable policy whose `cap_cents < filled + reserved`, set `state.over_cap_flag = true` (without forcing liquidation). Return `PolicyScheduled`.

### 5.3 `AdvanceTime(actor, new_time)`
1. If `actor != AuthorizedPolicyApprover` -> Reject with `UnauthorizedRole`, leaving state unchanged.
2. If `new_time < state.simulated_time` -> Reject with `NonMonotonicTime`, leaving state unchanged.
3. Set `state.simulated_time = new_time`.
4. Evaluate uniquely applicable policy at `new_time`. If one exists and `filled_exposure.checked_add(reserved_exposure)` exceeds `p.cap_cents`, set `state.over_cap_flag = true` (leaving `filled_exposure` and `reserved_exposure` untouched — no forced liquidation) and return `TimeAdvancedOverCap`. Otherwise return `TimeAdvanced`.

## 6. Audit & Replay Record
Every transition produces an `AuditRecord` recording:
- `reason` (`ReasonCode`)
- `simulated_time`
- `scope` (`account_id`)
- `selected_policy_version` (`Option<u64>`)
- `before_filled`, `before_reserved`, `before_over_cap_flag`
- `after_filled`, `after_reserved`, `after_over_cap_flag`

## 7. Proof Targets & Safety vs. Liveness Note

Target proof properties for Gate B (Rattle):
1. **Acceptance under active cap (Safety):** Whenever `SubmitOrder` returns `Accepted`, `after_filled + after_reserved <= active_cap` (with no overflow) and `after_reserved == before_reserved + notional_cents`.
2. **Unchanged policy after unauthorized change (Safety):** Whenever `SchedulePolicyChange` is called by `TradingAgent`, it returns `Rejected(UnauthorizedPolicyChange)` and `after_state == before_state`.
3. **Policy selection (Stretch):** Uniquely applicable approved policy selection at `t < 43200` vs `t >= 43200`.

**Why a valid-input rejection can survive a safety proof:**
A pure safety postcondition has the implication form `Accepted => (filled + reserved + notional <= active_cap)`. If an implementation mistakenly replaces `<=` with `<` (mutation `strict_lt_instead_of_le`), then whenever it accepts, `total < active_cap`, which strictly implies `total <= active_cap`. Therefore the safety proof STILL PASSES! Even a degenerate reject-all gate satisfies every safety-only implication vacuously. Detecting `strict_lt_instead_of_le` requires either a completeness/liveness specification (`(valid_inputs && total <= active_cap) => Accepted`) or boundary tests (`exact_cap`).

## 8. Out-of-Scope / Unproven Harness Properties
- **Repeat `intent_id` handling:** Because v1 models no database or deduplication store inside `GateState`, repeat `intent_id` detection is tested ONLY as an explicitly separated, **unproven harness property** at the mock order sink layer.
