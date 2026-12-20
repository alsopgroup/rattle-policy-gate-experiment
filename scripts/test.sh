#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$ROOT/logs/gate_a" "$ROOT/logs/incomplete_spec"

echo "=== 1. Independent Oracle Verification of Canonical Fixtures ==="
python3 "$ROOT/oracle/oracle.py" --verify-fixtures "$ROOT/fixtures/canonical_fixtures.json" | tee "$ROOT/logs/gate_a/oracle_fixtures.log"

echo ""
echo "=== 2. Gate A (Plain Rust) Frozen Unit, Property (10k seeded), & Harness Tests ==="
(cd "$ROOT/gate_a_rust" && cargo test --offline -- --nocapture) 2>&1 | tee "$ROOT/logs/gate_a/cargo_test.log"

echo ""
echo "=== 3. Gate A Replay Harness (MockOrderSink) + Independent Oracle Replay Check ==="
(cd "$ROOT/gate_a_rust" && cargo run --offline --bin replay -- "$ROOT/fixtures/canonical_fixtures.json" "$ROOT/logs/gate_a/gate_a_replay.json") 2>&1 | tee "$ROOT/logs/gate_a/replay_run.log"
python3 "$ROOT/oracle/oracle.py" --verify-replay "$ROOT/fixtures/canonical_fixtures.json" "$ROOT/logs/gate_a/gate_a_replay.json" 2>&1 | tee "$ROOT/logs/gate_a/oracle_replay.log"

echo ""
echo "=== 4. Incomplete Per-Order Spec Demo (Spec Failure Demonstration) ==="
(cd "$ROOT/incomplete_spec_demo" && cargo run --offline) 2>&1 | tee "$ROOT/logs/incomplete_spec/demo.log"

echo ""
echo "ALL BASELINE TESTS PASSED."
