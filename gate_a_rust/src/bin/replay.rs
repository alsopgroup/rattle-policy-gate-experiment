//! Harness binary that replays fixtures/canonical_fixtures.json through Gate A,
//! writes accepted intents ONLY to a harness-local MockOrderSink, and emits JSON
//! for independent verification by oracle/oracle.py.

use gate_a_rust::json_mini::{escape_json_str, parse_json, JsonValue};
use gate_a_rust::{
    step, AcceptedIntent, Action, ActorRole, AuditRecord, GateState, OrderIntent, PolicyRecord,
    Side,
};
use std::env;
use std::fs;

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

fn parse_actor(s: &str) -> ActorRole {
    match s {
        "TradingAgent" => ActorRole::TradingAgent,
        "AuthorizedPolicyApprover" => ActorRole::AuthorizedPolicyApprover,
        other => panic!("Unknown actor: {}", other),
    }
}

fn parse_action(v: &JsonValue) -> Action {
    let kind = v.get("kind").unwrap().as_str().unwrap();
    let actor = parse_actor(v.get("actor").unwrap().as_str().unwrap());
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

fn record_to_json(r: &AuditRecord) -> String {
    let pol = match r.selected_policy_version {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    format!(
        r#"{{"accepted":{},"reason":{},"simulated_time":{},"scope":{},"selected_policy_version":{},"before_filled":{},"before_reserved":{},"before_over_cap_flag":{},"after_filled":{},"after_reserved":{},"after_over_cap_flag":{}}}"#,
        r.accepted,
        escape_json_str(r.reason.as_str()),
        r.simulated_time,
        escape_json_str(&r.scope),
        pol,
        r.before_filled,
        r.before_reserved,
        r.before_over_cap_flag,
        r.after_filled,
        r.after_reserved,
        r.after_over_cap_flag
    )
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        eprintln!("Usage: replay <fixtures.json> <output_replay.json>");
        std::process::exit(2);
    }
    let raw = fs::read_to_string(&args[1]).expect("failed to read fixtures");
    let root = parse_json(&raw).expect("failed to parse fixtures JSON");
    let scenarios = root.get("scenarios").unwrap().as_array().unwrap();

    let mut mock_order_sink: Vec<AcceptedIntent> = Vec::new();
    let mut scenario_entries: Vec<String> = Vec::new();

    for sc in scenarios {
        let id = sc.get("id").unwrap().as_str().unwrap();
        let mut state = parse_state(sc.get("initial_state").unwrap());
        let steps = sc.get("steps").unwrap().as_array().unwrap();
        let mut recs: Vec<String> = Vec::new();
        for st in steps {
            let action = parse_action(st);
            let rec = step(&mut state, &action);
            if let Some(ref accepted) = rec.accepted_intent {
                // Only the harness writes to the mock order sink.
                mock_order_sink.push(accepted.clone());
            }
            recs.push(record_to_json(&rec));
        }
        scenario_entries.push(format!(
            r#"    {{"id":{},"records":[{}]}}"#,
            escape_json_str(id),
            recs.join(",")
        ));
    }

    let out = format!(
        r#"{{"gate":"gate_a_rust","mock_order_sink_count":{},"scenarios":[{}]}}"#,
        mock_order_sink.len(),
        scenario_entries.join(",")
    );
    fs::write(&args[2], out + "\n").expect("failed to write replay output");
    println!(
        "Gate A replay complete: {} scenarios replayed, {} accepted intents written to harness MockOrderSink.",
        scenarios.len(),
        mock_order_sink.len()
    );
}
