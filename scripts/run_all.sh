#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
"$ROOT/scripts/test.sh"
"$ROOT/scripts/mutate.sh"
"$ROOT/scripts/proof.sh"
python3 "$ROOT/scripts/generate_report.py"
