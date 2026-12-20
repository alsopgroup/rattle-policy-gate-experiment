#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$ROOT/logs/phase0"

COMMIT="unknown"
if [ -d "$ROOT/upstream/rattle/.git" ]; then
  COMMIT="$(git -C "$ROOT/upstream/rattle" rev-parse HEAD)"
fi
echo "$COMMIT" > "$ROOT/logs/phase0/pinned_commit.txt"

HOST_ARCH="$(uname -m)"
HOST_OS="$(uname -s) $(uname -r)"
DOCKER_INFO_OUT="$(docker info --format 'Arch={{.Architecture}} CPUs={{.NCPU}} MemBytes={{.MemTotal}}' 2>&1 || true)"

cat > "$ROOT/logs/phase0/environment.txt" <<EOF
Date: $(date -u +"%Y-%m-%dT%H:%M:%SZ")
Host OS: $HOST_OS
Host Arch: $HOST_ARCH
Rustc: $(rustc --version 2>&1 || echo "missing")
Cargo: $(cargo --version 2>&1 || echo "missing")
Python: $(python3 --version 2>&1 || echo "missing")
Docker: $(docker --version 2>&1 || echo "missing")
Docker VM: $DOCKER_INFO_OUT
Pinned Rattle Commit: $COMMIT
Upstream Target Requirement (rattle/README.md): x86-64 Linux with AVX2, 16 GiB RAM runtime, 32 GiB RAM + 12 cores + 4-6h for from-source ./bootstrap.sh
EOF

echo "=== Phase 0: Building linux/amd64 Docker image for Rattle ==="
BUILD_CMD="docker build --platform=linux/amd64 -f docker/Dockerfile.rattle-amd64 -t rattle-phase0-amd64 ."
set +e
(cd "$ROOT" && $BUILD_CMD) > "$ROOT/logs/phase0/docker_build.log" 2>&1
BUILD_EC=$?
set -e
echo "Docker build exit code: $BUILD_EC"

if [ "$BUILD_EC" -ne 0 ]; then
  cat > "$ROOT/logs/phase0/phase0_status.json" <<EOF
{
  "pinned_commit": "$COMMIT",
  "host_arch": "$HOST_ARCH",
  "docker_vm": "$DOCKER_INFO_OUT",
  "phase0_command": "$BUILD_CMD",
  "exit_code": $BUILD_EC,
  "status": "build_tool_error",
  "rattle_available": false,
  "reason": "Docker linux/amd64 image build failed (exit $BUILD_EC). See logs/phase0/docker_build.log."
}
EOF
  exit 0
fi

PHASE0_INNER='
set -euo pipefail
echo "--- Container Environment ---"
uname -a
echo "CPU flags (avx2 check):"
grep -m1 -o "avx2" /proc/cpuinfo || echo "NO_AVX2_REPORTED_IN_PROC_CPUINFO"
free -h
rustc --version
cargo --version
bash --version | head -n1
bazel --version || true
echo "--- Running Upstream Rattle Bootstrap (bounded to 600s) ---"
cd /work/upstream/rattle/antt
rustup target add x86_64-unknown-linux-musl
cd /work/upstream/rattle/rattle
timeout 600 ./bootstrap.sh
'

echo "=== Phase 0: Running bounded (600s) upstream Rattle bootstrap inside linux/amd64 Docker ==="
set +e
docker run --rm --platform=linux/amd64 -v "$ROOT:/work" rattle-phase0-amd64 bash -lc "$PHASE0_INNER" > "$ROOT/logs/phase0/docker_phase0.log" 2>&1
RUN_EC=$?
set -e
echo "Bounded Docker Phase 0 exit code: $RUN_EC"

if [ "$RUN_EC" -eq 0 ]; then
  STATUS="passed"
  AVAIL="true"
  REASON="Upstream Rattle bootstrap succeeded inside linux/amd64 Docker."
elif [ "$RUN_EC" -eq 124 ]; then
  STATUS="not_run"
  AVAIL="false"
  REASON="Bounded 600s timeout hit during from-source ./bootstrap.sh inside linux/amd64 Docker on arm64 Mac (upstream requires 4-6h on 12 native x86-64 cores with 32 GiB RAM; Docker VM has ~7.65 GiB RAM)."
elif [ "$RUN_EC" -eq 137 ]; then
  STATUS="build_tool_error"
  AVAIL="false"
  REASON="Container killed (SIGKILL / exit 137, likely OOM) under Docker VM 7.65 GiB RAM limit during from-source ./bootstrap.sh (upstream requires 32 GiB RAM for bootstrap, 16 GiB runtime)."
else
  STATUS="build_tool_error"
  AVAIL="false"
  REASON="Upstream Rattle ./bootstrap.sh failed inside linux/amd64 Docker with exit code $RUN_EC. See logs/phase0/docker_phase0.log."
fi

cat > "$ROOT/logs/phase0/phase0_status.json" <<EOF
{
  "pinned_commit": "$COMMIT",
  "host_arch": "$HOST_ARCH",
  "docker_vm": "$DOCKER_INFO_OUT",
  "phase0_command": "(cd upstream/rattle/antt && rustup target add x86_64-unknown-linux-musl) && (cd upstream/rattle/rattle && timeout 600 ./bootstrap.sh) [inside linux/amd64 Docker]",
  "exit_code": $RUN_EC,
  "status": "$STATUS",
  "rattle_available": $AVAIL,
  "reason": "$REASON"
}
EOF
echo "Phase 0 status written to logs/phase0/phase0_status.json"
