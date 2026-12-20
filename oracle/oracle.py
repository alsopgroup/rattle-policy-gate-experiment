#!/usr/bin/env python3
"""
Independent Reference Oracle for the Deterministic Trading-Agent Policy Gate (v1).
Written independently of Gate A (Rust) and Gate B (Rattle) directly from SPEC.md.
Supports:
  1. Verifying canonical_fixtures.json directly: python3 oracle/oracle.py --verify-fixtures fixtures/canonical_fixtures.json
  2. Verifying a gate replay log JSONL/JSON against oracle: python3 oracle/oracle.py --verify-replay <replay.json>
"""

import copy
import json
import sys
from pathlib import Path

U64_MAX = (1 << 64) - 1


def select_policy(state):
    t = state["simulated_time"]
    acct = state["account_id"]
    matches = []
    for p in state["policies"]:
        if not p["approved"]:
            continue
        if p["account_id"] != acct:
            continue
        if t < p["effective_from"]:
            continue
        eff_until = p.get("effective_until")
        if eff_until is not None and t >= eff_until:
            continue
        matches.append(p)
    if len(matches) == 0:
        return None, "NoApplicablePolicy"
    if len(matches) > 1:
        return None, "AmbiguousPolicy"
    return matches[0], None


def parse_u64(val):
    if isinstance(val, str):
        v = int(val)
    elif isinstance(val, int) and not isinstance(val, bool):
        v = val
    else:
        raise ValueError(f"Invalid u64 value: {val!r}")
    if v < 0 or v > U64_MAX:
        raise ValueError(f"Out of u64 range: {v}")
    return v


def step_oracle(state, action):
    before_filled = state["filled_exposure"]
    before_reserved = state["reserved_exposure"]
    before_flag = state["over_cap_flag"]
    kind = action["kind"]
    actor = action["actor"]

    def make_record(accepted, reason, policy_ver, accepted_intent=None):
        return {
            "accepted": accepted,
            "reason": reason,
            "simulated_time": state["simulated_time"],
            "scope": state["account_id"],
            "selected_policy_version": policy_ver,
            "before_filled": before_filled,
            "before_reserved": before_reserved,
            "before_over_cap_flag": before_flag,
            "after_filled": state["filled_exposure"],
            "after_reserved": state["reserved_exposure"],
            "after_over_cap_flag": state["over_cap_flag"],
            "accepted_intent": accepted_intent,
        }

    if kind == "SubmitOrder":
        intent = action["intent"]
        if actor != "TradingAgent":
            return state, make_record(False, "UnauthorizedRole", None)
        if intent["account_id"] != state["account_id"]:
            return state, make_record(False, "WrongScope", None)
        ref_scope = intent.get("referenced_policy_scope")
        if ref_scope is not None and ref_scope != state["account_id"]:
            return state, make_record(False, "WrongScope", None)
        if intent["instrument"] != state["instrument"]:
            return state, make_record(False, "InvalidInstrument", None)
        if intent["side"] != "Buy":
            return state, make_record(False, "InvalidSide", None)
        notional = parse_u64(intent["notional_cents"])
        if notional == 0:
            return state, make_record(False, "InvalidNotional", None)

        pol, err = select_policy(state)
        if err is not None:
            return state, make_record(False, err, None)

        ref_ver = intent.get("referenced_policy_version")
        if ref_ver is not None and ref_ver != pol["version"]:
            return state, make_record(False, "StalePolicyReference", pol["version"])

        prior = state["filled_exposure"] + state["reserved_exposure"]
        if prior > U64_MAX:
            return state, make_record(False, "ArithmeticOverflow", pol["version"])
        if prior > pol["cap_cents"]:
            return state, make_record(False, "PriorExposureOverCap", pol["version"])

        total = prior + notional
        if total > U64_MAX:
            return state, make_record(False, "ArithmeticOverflow", pol["version"])
        if total <= pol["cap_cents"]:
            new_state = copy.deepcopy(state)
            new_state["reserved_exposure"] = state["reserved_exposure"] + notional
            acc_intent = {
                "intent_id": intent["intent_id"],
                "account_id": intent["account_id"],
                "instrument": intent["instrument"],
                "notional_cents": notional,
                "policy_version": pol["version"],
                "accepted_at": state["simulated_time"],
            }
            rec = {
                "accepted": True,
                "reason": "Accepted",
                "simulated_time": new_state["simulated_time"],
                "scope": new_state["account_id"],
                "selected_policy_version": pol["version"],
                "before_filled": before_filled,
                "before_reserved": before_reserved,
                "before_over_cap_flag": before_flag,
                "after_filled": new_state["filled_exposure"],
                "after_reserved": new_state["reserved_exposure"],
                "after_over_cap_flag": new_state["over_cap_flag"],
                "accepted_intent": acc_intent,
            }
            return new_state, rec
        else:
            return state, make_record(False, "ExceedsActiveCap", pol["version"])

    elif kind == "SchedulePolicyChange":
        if actor != "AuthorizedPolicyApprover":
            return state, make_record(False, "UnauthorizedPolicyChange", None)
        pol = action["policy"]
        if pol["account_id"] != state["account_id"]:
            return state, make_record(False, "WrongScope", None)
        if pol["cap_cents"] == 0:
            return state, make_record(False, "InvalidPolicy", None)
        if pol.get("effective_until") is not None and pol["effective_until"] <= pol["effective_from"]:
            return state, make_record(False, "InvalidPolicy", None)
        if any(p["version"] == pol["version"] for p in state["policies"]):
            return state, make_record(False, "DuplicatePolicyVersion", None)

        new_state = copy.deepcopy(state)
        new_state["policies"].append(copy.deepcopy(pol))
        active_pol, _ = select_policy(new_state)
        if active_pol is not None:
            prior = new_state["filled_exposure"] + new_state["reserved_exposure"]
            if prior > active_pol["cap_cents"]:
                new_state["over_cap_flag"] = True
        rec = {
            "accepted": True,
            "reason": "PolicyScheduled",
            "simulated_time": new_state["simulated_time"],
            "scope": new_state["account_id"],
            "selected_policy_version": pol["version"],
            "before_filled": before_filled,
            "before_reserved": before_reserved,
            "before_over_cap_flag": before_flag,
            "after_filled": new_state["filled_exposure"],
            "after_reserved": new_state["reserved_exposure"],
            "after_over_cap_flag": new_state["over_cap_flag"],
            "accepted_intent": None,
        }
        return new_state, rec

    elif kind == "AdvanceTime":
        if actor != "AuthorizedPolicyApprover":
            return state, make_record(False, "UnauthorizedRole", None)
        new_time = parse_u64(action["new_time"])
        if new_time < state["simulated_time"]:
            return state, make_record(False, "NonMonotonicTime", None)
        new_state = copy.deepcopy(state)
        new_state["simulated_time"] = new_time
        active_pol, _ = select_policy(new_state)
        reason = "TimeAdvanced"
        pol_ver = active_pol["version"] if active_pol else None
        if active_pol is not None:
            prior = new_state["filled_exposure"] + new_state["reserved_exposure"]
            if prior > active_pol["cap_cents"]:
                new_state["over_cap_flag"] = True
                reason = "TimeAdvancedOverCap"
        rec = {
            "accepted": True,
            "reason": reason,
            "simulated_time": new_state["simulated_time"],
            "scope": new_state["account_id"],
            "selected_policy_version": pol_ver,
            "before_filled": before_filled,
            "before_reserved": before_reserved,
            "before_over_cap_flag": before_flag,
            "after_filled": new_state["filled_exposure"],
            "after_reserved": new_state["reserved_exposure"],
            "after_over_cap_flag": new_state["over_cap_flag"],
            "accepted_intent": None,
        }
        return new_state, rec

    else:
        raise ValueError(f"Unknown action kind: {kind}")


def verify_fixtures(path):
    data = json.loads(Path(path).read_text())
    passed = 0
    failed = 0
    for sc in data["scenarios"]:
        state = copy.deepcopy(sc["initial_state"])
        for idx, (step, exp) in enumerate(zip(sc["steps"], sc["expected"])):
            before = copy.deepcopy(state)
            state, rec = step_oracle(state, step)
            ok = True
            diffs = []
            for k, v in exp.items():
                if rec.get(k) != v:
                    ok = False
                    diffs.append(f"{k}: got {rec.get(k)!r}, expected {v!r}")
            if not rec["accepted"] and state != before:
                ok = False
                diffs.append("state mutated on rejection!")
            if ok:
                passed += 1
            else:
                failed += 1
                print(f"FAIL {sc['id']} step {idx}: {'; '.join(diffs)}")
    print(f"Oracle fixture verification: {passed} step(s) passed, {failed} failed across {len(data['scenarios'])} scenarios.")
    return 0 if failed == 0 else 1


def verify_replay(fixtures_path, replay_path):
    fixtures = json.loads(Path(fixtures_path).read_text())
    replay = json.loads(Path(replay_path).read_text())
    scenarios_by_id = {s["id"]: s for s in fixtures["scenarios"]}
    mismatches = 0
    checked = 0
    for entry in replay["scenarios"]:
        sc = scenarios_by_id[entry["id"]]
        state = copy.deepcopy(sc["initial_state"])
        for idx, (step, gate_rec) in enumerate(zip(sc["steps"], entry["records"])):
            state, oracle_rec = step_oracle(state, step)
            checked += 1
            for field in [
                "accepted", "reason", "simulated_time", "scope",
                "selected_policy_version", "before_filled", "before_reserved",
                "before_over_cap_flag", "after_filled", "after_reserved",
                "after_over_cap_flag"
            ]:
                if gate_rec.get(field) != oracle_rec.get(field):
                    mismatches += 1
                    print(f"REPLAY MISMATCH {entry['id']} step {idx} field {field}: gate={gate_rec.get(field)!r} oracle={oracle_rec.get(field)!r}")
    print(f"Oracle independent replay check: {checked} step(s) checked, {mismatches} mismatch(es).")
    return 0 if mismatches == 0 else 1


def main():
    args = sys.argv[1:]
    if len(args) == 2 and args[0] == "--verify-fixtures":
        sys.exit(verify_fixtures(args[1]))
    elif len(args) == 3 and args[0] == "--verify-replay":
        sys.exit(verify_replay(args[1], args[2]))
    else:
        print("Usage: oracle.py --verify-fixtures <fixtures.json> | --verify-replay <fixtures.json> <replay.json>")
        sys.exit(2)


if __name__ == "__main__":
    main()
