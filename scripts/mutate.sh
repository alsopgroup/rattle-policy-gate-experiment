#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$ROOT/logs/mutations"

MUTATIONS=(
  "drop_reservations:mut_drop_reservations"
  "strict_lt_instead_of_le:mut_strict_lt"
  "omit_reservation_on_accept:mut_omit_reservation"
  "accept_unauthorized_policy:mut_accept_unauthorized_policy"
  "previous_policy_at_noon:mut_previous_policy_at_noon"
)

RESULTS_JSON="$ROOT/logs/mutations/gate_a_mutations.json"
echo "[" > "$RESULTS_JSON"
FIRST=1

for entry in "${MUTATIONS[@]}"; do
  NAME="${entry%%:*}"
  FEAT="${entry##*:}"
  LOG="$ROOT/logs/mutations/gate_a_${NAME}.log"
  echo "=== Running Gate A mutation: ${NAME} (--features ${FEAT}) ==="
  set +e
  (cd "$ROOT/gate_a_rust" && cargo test --offline --features "${FEAT}") > "$LOG" 2>&1
  EC=$?
  set -e

  if [ "$EC" -ne 0 ]; then
    STATUS="tests_failed"
    REASON="Frozen Gate A test suite caught fault ${NAME} (exit code ${EC})."
    echo "  -> CAUGHT (tests_failed, exit ${EC})"
  else
    STATUS="passed"
    REASON="SURVIVED: Frozen Gate A test suite did NOT catch fault ${NAME}!"
    echo "  -> SURVIVED (exit 0)!"
  fi

  if [ "$FIRST" -eq 0 ]; then
    echo "," >> "$RESULTS_JSON"
  fi
  FIRST=0
  cat >> "$RESULTS_JSON" <<EOF
  {
    "fault": "${NAME}",
    "feature": "${FEAT}",
    "gate": "gate_a_rust",
    "check_type": "tests",
    "exit_code": ${EC},
    "result": "${STATUS}",
    "reason": "${REASON}",
    "log_file": "logs/mutations/gate_a_${NAME}.log"
  }
EOF
done

echo "" >> "$RESULTS_JSON"
echo "]" >> "$RESULTS_JSON"
echo "Mutation matrix saved to $RESULTS_JSON"
