#!/usr/bin/env python3
"""
Runs Gate B (Anthropic Rattle) proofs, 19 canonical fixture tests, all 5 paired
implementation-only mutations (tests-only vs proofs separately), and the Rattle
incomplete per-order spec demo on Modal using the cached build/rattle compiler.
"""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

import modal_gate_b  # noqa: E402


def collect_files(local_dir: Path, remote_prefix: str) -> dict:
    out = {}
    for p in sorted(local_dir.rglob("*")):
        if p.is_file():
            rel = f"{remote_prefix}/{p.relative_to(local_dir).as_posix()}"
            out[rel] = p.read_text(encoding="utf-8")
    return out


def main():
    files = {}
    files.update(collect_files(ROOT / "gate_b_rattle", "gate_b_policy"))
    files.update(collect_files(ROOT / "gate_b_unproved_runner", "gate_b_unproved_runner"))
    files.update(collect_files(ROOT / "incomplete_spec_rattle", "incomplete_spec_rattle"))

    mutations = [
        {
            "name": "drop_reservations",
            "find": (
                "    // MUTATION_ANCHOR_DROP_RES\n"
                "    if state.filled_exposure > U64_MAX - state.reserved_exposure {\n"
                "        return reject(state, REASON_ARITHMETIC_OVERFLOW, true, sel.version, sel.cap_cents);\n"
                "    }\n"
                "    let prior = state.filled_exposure + state.reserved_exposure;"
            ),
            "replace": (
                "    // MUTATION_ANCHOR_DROP_RES (MUTATED: dropped reserved_exposure)\n"
                "    let prior = state.filled_exposure;"
            ),
        },
        {
            "name": "strict_lt_instead_of_le",
            "find": (
                "    // MUTATION_ANCHOR_STRICT_LT\n"
                "    if total <= sel.cap_cents {"
            ),
            "replace": (
                "    // MUTATION_ANCHOR_STRICT_LT (MUTATED: < instead of <=)\n"
                "    if total < sel.cap_cents {"
            ),
        },
        {
            "name": "omit_reservation_on_accept",
            "find": (
                "        // MUTATION_ANCHOR_OMIT_RES\n"
                "        if state.reserved_exposure > U64_MAX - intent.notional_cents {\n"
                "            return reject(state, REASON_ARITHMETIC_OVERFLOW, true, sel.version, sel.cap_cents);\n"
                "        }\n"
                "        state.reserved_exposure = state.reserved_exposure + intent.notional_cents;"
            ),
            "replace": (
                "        // MUTATION_ANCHOR_OMIT_RES (MUTATED: omitted reservation update on accept)"
            ),
        },
        {
            "name": "accept_unauthorized_policy",
            "find": (
                "    // MUTATION_ANCHOR_UNAUTH_POL\n"
                "    if actor != ACTOR_POLICY_APPROVER {\n"
                "        return reject(state, REASON_UNAUTHORIZED_POLICY_CHANGE, false, 0, 0);\n"
                "    }"
            ),
            "replace": (
                "    // MUTATION_ANCHOR_UNAUTH_POL (MUTATED: omitted actor authorization check)"
            ),
        },
        {
            "name": "previous_policy_at_noon",
            "find": (
                "    // MUTATION_ANCHOR_NOON\n"
                "    let after_start = t >= p.effective_from;\n"
                "    let before_end = if p.has_until { t < p.effective_until } else { true };"
            ),
            "replace": (
                "    // MUTATION_ANCHOR_NOON (MUTATED: > / <= at noon so t==43200 picks v1)\n"
                "    let after_start = if p.effective_from == 0 { true } else { t > p.effective_from };\n"
                "    let before_end = if p.has_until { t <= p.effective_until } else { true };"
            ),
        },
    ]

    payload = {
        "files": files,
        "mutations": mutations,
        "run_incomplete_spec": True,
    }

    with modal_gate_b.app.run():
        res = modal_gate_b.run_gate_b_suite.remote(json.dumps(payload))

    out_dir = ROOT / "logs" / "gate_b"
    out_dir.mkdir(parents=True, exist_ok=True)
    out_file = out_dir / "gate_b_results.json"
    out_file.write_text(json.dumps(res, indent=2) + "\n", encoding="utf-8")

    print("\n=== GATE B SUMMARY ===")
    for k, v in res.get("baseline", {}).items():
        print(f"baseline.{k}: exit={v.get('exit_code')}")
    for m in res.get("mutations", []):
        if "error" in m:
            print(f"mutation.{m['fault']}: ERROR {m['error']}")
        else:
            print(
                f"mutation.{m['fault']}: tests_only={m['tests_only']['exit_code']}, "
                f"proofs={m['proofs']['exit_code']}"
            )
    inc = res.get("incomplete_spec", {})
    if inc:
        print(
            f"incomplete_spec_rattle: proofs={inc.get('proofs', {}).get('exit_code')}, "
            f"tests={inc.get('tests', {}).get('exit_code')}"
        )
    print(f"Saved full raw results to {out_file}")


if __name__ == "__main__":
    main()
