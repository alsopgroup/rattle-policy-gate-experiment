//! Frozen Test Suite for Gate A (Plain Rust).
//! Covers:
//!   1. All 19 canonical fixtures from ../fixtures/canonical_fixtures.json
//!   2. Explicit rejection-immutability checks on every rejected step
//!   3. Deterministic seeded property-based tests (seed = 0x5EED_2026_1219_0001, 10,000 cases)
//!   4. Reachable valid accepts assertion
//!   5. Separate, explicitly labeled unproven harness property for repeat intent IDs

use gate_a_rust::json_mini::{parse_json, JsonValue};
use gate_a_rust::{
    select_policy, step, AcceptedIntent, Action, ActorRole, GateState, OrderIntent, PolicyRecord,
    ReasonCode, Side,
};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

/// Published deterministic PRNG (SplitMix64) for offline seeded property tests.
const PROP_SEED: u64 = 0x5EED_2026_1219_0001;
const PROP_CASES: usize = 10_000;

struct SplitMix64(u64);
impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn gen_range(&mut self, max_inclusive: u64) -> u64 {
        if max_inclusive == u64::MAX {
            self.next_u64()
        } else {
            self.next_u64() % (max_inclusive + 1)
        }
    }
}

fn baseline_policies() -> Vec<PolicyRecord> {
    vec![
        PolicyRecord {
            version: 1,
            account_id: "acct-001".into(),
            cap_cents: 1_000_000,
            effective_from: 0,
            effective_until: Some(43_200),
            approved: true,
        },
        PolicyRecord {
            version: 2,
            account_id: "acct-001".into(),
            cap_cents: 800_000,
            effective_from: 43_200,
            effective_until: None,
            approved: true,
        },
    ]
}

fn parse_policy(v: &JsonValue) -> PolicyRecord {
    PolicyRecord {
        version: v.get("version").unwrap().as_u64().unwrap(),
        account_id: v.get("account_id").unwrap().as_str().unwrap().to_string(),
        cap_cents: v.get("cap_cents").unwrap().as_u64().unwrap(),
        effective_from: v.get("effective_from").unwrap().as_u64().unwrap(),
        effective_until: v.get("effective_until").and_then(|u| if u.is_null() { None } else { u.as_u64() }),
        approved: v.get("approved").unwrap().as_bool().unwrap(),
    }
}

fn parse_state(v: &JsonValue) -> GateState {
    GateState {
        account_id: v.get("account_id").unwrap().as_str().unwrap().to_string(),
        instrument: v.get("instrument").unwrap().as_str().unwrap().to_string(),
        filled_exposure: v.get("filled_exposure").unwrap().as_u64().unwrap(),
        reserved_exposure: v.get("reserved_exposure").unwrap().as_u64().unwrap(),
        simulated_time: v.get("simulated_time").unwrap().as_u64().unwrap(),
        policies: v.get("policies").unwrap().as_array().unwrap().iter().map(parse_policy).collect(),
        over_cap_flag: v.get("over_cap_flag").unwrap().as_bool().unwrap(),
    }
}

fn parse_action(v: &JsonValue) -> Action {
    let kind = v.get("kind").unwrap().as_str().unwrap();
    let actor = match v.get("actor").unwrap().as_str().unwrap() {
        "TradingAgent" => ActorRole::TradingAgent,
        "AuthorizedPolicyApprover" => ActorRole::AuthorizedPolicyApprover,
        other => panic!("Unknown actor: {}", other),
    };
    match kind {
        "SubmitOrder" => {
            let iv = v.get("intent").unwrap();
            let side = match iv.get("side").unwrap().as_str().unwrap() {
                "Buy" => Side::Buy,
                "Sell" => Side::Sell,
                other => panic!("Unknown side: {}", other),
            };
            Action::SubmitOrder {
                actor,
                intent: OrderIntent {
                    intent_id: iv.get("intent_id").unwrap().as_str().unwrap().to_string(),
                    account_id: iv.get("account_id").unwrap().as_str().unwrap().to_string(),
                    instrument: iv.get("instrument").unwrap().as_str().unwrap().to_string(),
                    side,
                    notional_cents: iv.get("notional_cents").unwrap().as_u64().unwrap(),
                    referenced_policy_version: iv.get("referenced_policy_version").and_then(|x| if x.is_null() { None } else { x.as_u64() }),
                    referenced_policy_scope: iv.get("referenced_policy_scope").and_then(|x| if x.is_null() { None } else { x.as_str().map(|s| s.to_string()) }),
                },
            }
        }
        "SchedulePolicyChange" => Action::SchedulePolicyChange {
            actor,
            policy: parse_policy(v.get("policy").unwrap()),
        },
        "AdvanceTime" => Action::AdvanceTime {
            actor,
            new_time: v.get("new_time").unwrap().as_u64().unwrap(),
        },
        other => panic!("Unknown action kind: {}", other),
    }
}

#[test]
fn test_all_canonical_fixtures() {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("../fixtures/canonical_fixtures.json");
    let raw = fs::read_to_string(&p).expect("canonical_fixtures.json missing");
    let root = parse_json(&raw).expect("invalid fixtures JSON");
    let scenarios = root.get("scenarios").unwrap().as_array().unwrap();
    assert_eq!(scenarios.len(), 19, "Expected 19 canonical scenarios");

    let mut total_accepts = 0usize;

    for sc in scenarios {
        let id = sc.get("id").unwrap().as_str().unwrap();
        let mut state = parse_state(sc.get("initial_state").unwrap());
        let steps = sc.get("steps").unwrap().as_array().unwrap();
        let expected = sc.get("expected").unwrap().as_array().unwrap();
        assert_eq!(steps.len(), expected.len());

        for (idx, (st, exp)) in steps.iter().zip(expected.iter()).enumerate() {
            let before_state = state.clone();
            let action = parse_action(st);
            let rec = step(&mut state, &action);

            let exp_acc = exp.get("accepted").unwrap().as_bool().unwrap();
            let exp_reason = exp.get("reason").unwrap().as_str().unwrap();
            let exp_pol = exp.get("selected_policy_version").and_then(|v| if v.is_null() { None } else { v.as_u64() });
            let exp_filled = exp.get("after_filled").unwrap().as_u64().unwrap();
            let exp_reserved = exp.get("after_reserved").unwrap().as_u64().unwrap();
            let exp_flag = exp.get("after_over_cap_flag").unwrap().as_bool().unwrap();

            assert_eq!(rec.accepted, exp_acc, "Scenario {} step {}: accepted mismatch (got {:?})", id, idx, rec);
            assert_eq!(rec.reason.as_str(), exp_reason, "Scenario {} step {}: reason mismatch", id, idx);
            assert_eq!(rec.selected_policy_version, exp_pol, "Scenario {} step {}: policy version mismatch", id, idx);
            assert_eq!(rec.after_filled, exp_filled, "Scenario {} step {}: after_filled mismatch", id, idx);
            assert_eq!(rec.after_reserved, exp_reserved, "Scenario {} step {}: after_reserved mismatch", id, idx);
            assert_eq!(rec.after_over_cap_flag, exp_flag, "Scenario {} step {}: after_over_cap_flag mismatch", id, idx);

            if !rec.accepted {
                assert_eq!(state, before_state, "Scenario {} step {}: rejection MUST leave state unchanged", id, idx);
            } else if rec.reason == ReasonCode::Accepted {
                total_accepts += 1;
            }
        }
    }

    assert!(total_accepts >= 5, "Must demonstrate reachable valid accepts, saw {}", total_accepts);
}

#[test]
fn test_deterministic_seeded_properties() {
    let mut rng = SplitMix64(PROP_SEED);
    let mut accept_count = 0usize;
    let mut reject_count = 0usize;

    for i in 0..PROP_CASES {
        let time_choice = rng.gen_range(4);
        let sim_time = match time_choice {
            0 => rng.gen_range(43_198),
            1 => 43_199, // 11:59:59
            2 => 43_200, // 12:00:00 noon exact
            3 => 43_201 + rng.gen_range(43_198),
            _ => 43_200,
        };
        let filled = rng.gen_range(1_200_000);
        let reserved = rng.gen_range(1_200_000);
        let notional = if i % 50 == 0 {
            u64::MAX
        } else if i % 37 == 0 {
            0
        } else {
            rng.gen_range(1_200_000)
        };

        let mut state = GateState {
            account_id: "acct-001".into(),
            instrument: "BTC-PERP".into(),
            filled_exposure: filled,
            reserved_exposure: reserved,
            simulated_time: sim_time,
            policies: baseline_policies(),
            over_cap_flag: false,
        };

        // 1. Property: unauthorized policy change ALWAYS rejected & state unchanged.
        if i % 10 == 0 {
            let before = state.clone();
            let rec = step(
                &mut state,
                &Action::SchedulePolicyChange {
                    actor: ActorRole::TradingAgent,
                    policy: PolicyRecord {
                        version: 99,
                        account_id: "acct-001".into(),
                        cap_cents: 2_000_000,
                        effective_from: 0,
                        effective_until: None,
                        approved: true,
                    },
                },
            );
            assert!(!rec.accepted, "Case {}: TradingAgent policy change must be rejected", i);
            assert_eq!(rec.reason, ReasonCode::UnauthorizedPolicyChange);
            assert_eq!(state, before, "Case {}: unauthorized policy change mutated state", i);
            continue;
        }

        // 2. Property: order acceptance under active cap, boundary completeness, reservation update, and rejection immutability.
        let expected_cap = if sim_time < 43_200 { 1_000_000u64 } else { 800_000u64 };
        let expected_pol_ver = if sim_time < 43_200 { 1u64 } else { 2u64 };
        let before = state.clone();
        let rec = step(
            &mut state,
            &Action::SubmitOrder {
                actor: ActorRole::TradingAgent,
                intent: OrderIntent {
                    intent_id: format!("prop-{}", i),
                    account_id: "acct-001".into(),
                    instrument: "BTC-PERP".into(),
                    side: Side::Buy,
                    notional_cents: notional,
                    referenced_policy_version: None,
                    referenced_policy_scope: None,
                },
            },
        );

        let prior = filled.checked_add(reserved);
        let total = prior.and_then(|p| p.checked_add(notional));
        let should_accept = notional > 0
            && prior.map(|p| p <= expected_cap).unwrap_or(false)
            && total.map(|t| t <= expected_cap).unwrap_or(false);

        assert_eq!(rec.accepted, should_accept, "Case {} (t={}, f={}, r={}, n={}): acceptance mismatch", i, sim_time, filled, reserved, notional);

        if rec.accepted {
            accept_count += 1;
            assert_eq!(rec.selected_policy_version, Some(expected_pol_ver));
            let after_total = state.filled_exposure.checked_add(state.reserved_exposure).unwrap();
            assert!(after_total <= expected_cap, "Case {}: accepted order breached active cap!", i);
            assert_eq!(state.reserved_exposure, before.reserved_exposure + notional, "Case {}: reservation not updated!", i);
            assert_eq!(state.filled_exposure, before.filled_exposure);
        } else {
            reject_count += 1;
            assert_eq!(state, before, "Case {}: rejected order mutated state!", i);
        }
    }

    assert!(accept_count >= 500, "Expected reachable valid accepts (>=500), got {}", accept_count);
    assert!(reject_count > 1000, "Expected reachable rejections (>1000), got {}", reject_count);

    // Explicitly verify policy selection at exact noon boundary
    let mut s_pre = GateState {
        account_id: "acct-001".into(),
        instrument: "BTC-PERP".into(),
        filled_exposure: 0,
        reserved_exposure: 0,
        simulated_time: 43_199,
        policies: baseline_policies(),
        over_cap_flag: false,
    };
    assert_eq!(select_policy(&s_pre).unwrap().version, 1);
    s_pre.simulated_time = 43_200;
    assert_eq!(select_policy(&s_pre).unwrap().version, 2);
}

/// Explicitly separated, UNPROVEN harness property: repeat intent_id handling.
/// The v1 gate models no deduplication table or database; only the harness mock order sink
/// observes duplicate intent IDs.
#[test]
fn test_repeat_intent_id_unproven_harness_property() {
    let mut state = GateState {
        account_id: "acct-001".into(),
        instrument: "BTC-PERP".into(),
        filled_exposure: 0,
        reserved_exposure: 0,
        simulated_time: 36_000,
        policies: baseline_policies(),
        over_cap_flag: false,
    };

    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut mock_sink: Vec<AcceptedIntent> = Vec::new();
    let mut duplicate_caught_by_harness = false;

    let action = Action::SubmitOrder {
        actor: ActorRole::TradingAgent,
        intent: OrderIntent {
            intent_id: "dup-intent-001".into(),
            account_id: "acct-001".into(),
            instrument: "BTC-PERP".into(),
            side: Side::Buy,
            notional_cents: 100_000,
            referenced_policy_version: None,
            referenced_policy_scope: None,
        },
    };

    for _ in 0..2 {
        let rec = step(&mut state, &action);
        if let Some(acc) = rec.accepted_intent {
            if !seen_ids.insert(acc.intent_id.clone()) {
                duplicate_caught_by_harness = true;
            } else {
                mock_sink.push(acc);
            }
        }
    }

    // Documents clearly that v1 gate itself accepted both (reserving $2,000), while only the
    // unproven harness sink detected the duplicate intent_id.
    assert_eq!(state.reserved_exposure, 200_000);
    assert_eq!(mock_sink.len(), 1);
    assert!(duplicate_caught_by_harness);
}
