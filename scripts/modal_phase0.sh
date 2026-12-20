#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

echo "1) Fast smoke check (native x86_64 + AVX2 + Volume):"
echo "   modal run modal_rattle.py::smoke_check"
echo ""
echo "2) Launch detached Phase 0 Rattle bootstrap (16 CPU, 32 GiB RAM, 150 GiB disk, 8h timeout):"
echo "   modal run --detach modal_rattle.py::phase0_bootstrap"
echo ""
echo "3) Pull logs from persistent Modal Volume:"
echo "   modal volume get rattle-experiment-vol logs/modal_phase0.log ./logs/phase0/modal_phase0.log"
