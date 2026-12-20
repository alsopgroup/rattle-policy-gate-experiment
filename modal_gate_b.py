"""
Lean Modal runner for Phase 0 official example verification (cat) and Gate B (Rattle)
proof checking, fixture tests, paired mutations, and incomplete-spec demo.

Reuses the cached build/rattle compiler on Modal Volume 'rattle-experiment-vol' (/vol).
Container sizing: 4 vCPU, 16 GiB RAM, 30m timeout (costs pennies per run).
"""

from __future__ import annotations

import json
import os
import subprocess
from pathlib import Path

import modal

APP_NAME = "rattle-experiment-gate-b"
VOLUME_NAME = "rattle-experiment-vol"

app = modal.App(APP_NAME)
vol = modal.Volume.from_name(VOLUME_NAME, create_if_missing=False)

image = (
    modal.Image.from_registry("ubuntu:24.04", add_python="3.11")
    .env(
        {
            "DEBIAN_FRONTEND": "noninteractive",
            "RUSTUP_HOME": "/usr/local/rustup",
            "CARGO_HOME": "/usr/local/cargo",
            "PATH": "/usr/local/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        }
    )
    .apt_install(
        "bash",
        "build-essential",
        "ca-certificates",
        "clang",
        "cmake",
        "coreutils",
        "curl",
        "git",
        "lld",
        "musl-tools",
        "ninja-build",
        "pkg-config",
        "python3",
        "xz-utils",
    )
    .run_commands(
        "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable",
        "rustup target add x86_64-unknown-linux-musl",
        "rustup toolchain install nightly-2026-08-15 --profile minimal --target x86_64-unknown-linux-musl",
        "curl -fsSL https://github.com/bazelbuild/bazelisk/releases/latest/download/bazelisk-linux-amd64 -o /usr/local/bin/bazel && chmod +x /usr/local/bin/bazel",
        "USE_BAZEL_VERSION=9.4.0 bazel --version",
    )
)


def _vol_env() -> dict:
    env = os.environ.copy()
    env["RUSTUP_HOME"] = "/vol/rustup"
    env["CARGO_HOME"] = "/vol/cargo"
    env["TEST_TMPDIR"] = "/vol/bazel-cache"
    env["PATH"] = "/vol/cargo/bin:" + env.get("PATH", "")
    return env


@app.function(
    image=image,
    cpu=4.0,
    memory=16384,
    timeout=1800,
    volumes={"/vol": vol},
)
def verify_cat() -> dict:
    """Phase 0 official verified example check: //tests/programs/cat with --spawn_strategy=local."""
    env = _vol_env()
    log_path = Path("/vol/logs/phase0_cat.log")
    log_path.parent.mkdir(parents=True, exist_ok=True)

    cmd = """
set -euo pipefail
cd /vol/rattle/rattle
echo "=== Compiler binary & sha256 ==="
ls -lh build/rattle
sha256sum build/rattle
echo "=== Running official verified example: echo hello | bazel run --spawn_strategy=local //tests/programs/cat ==="
echo hello | bazel run --spawn_strategy=local //tests/programs/cat
echo "CAT_EXIT=$?"
"""
    proc = subprocess.run(["bash", "-lc", cmd], env=env, capture_output=True, text=True)
    combined = proc.stdout + ("\n--- STDERR ---\n" + proc.stderr if proc.stderr else "")
    log_path.write_text(combined, encoding="utf-8")
    vol.commit()
    print(combined)
    return {"exit_code": proc.returncode, "stdout": proc.stdout, "stderr": proc.stderr[-3000:]}


@app.function(
    image=image,
    cpu=4.0,
    memory=16384,
    timeout=1800,
    volumes={"/vol": vol},
)
def run_gate_b_suite(files_json: str) -> dict:
    """
    Syncs gate_b_policy/ and incomplete_spec_rattle/ into /vol/rattle/rattle/,
    runs baseline proofs + tests, runs all 5 paired mutations (tests-only AND proofs separately),
    and runs the incomplete per-order spec demo in real upstream Rattle.
    """
    env = _vol_env()
    payload = json.loads(files_json)
    rattle_root = Path("/vol/rattle/rattle")

    # Write all provided package files cleanly
    for rel_path, content in payload["files"].items():
        dst = rattle_root / rel_path
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_text(content, encoding="utf-8")

    def run_bazel(args: list[str]) -> dict:
        cmd = ["bazel", "--output_user_root=/vol/bazel-cache"] + args
        p = subprocess.run(cmd, cwd=str(rattle_root), env=env, capture_output=True, text=True)
        return {
            "command": " ".join(cmd),
            "exit_code": p.returncode,
            "stdout": p.stdout[-6000:],
            "stderr": p.stderr[-6000:],
        }

    results = {"baseline": {}, "mutations": [], "incomplete_spec": {}}

    # 1. Baseline: tests-only (unproved), proofs-only (build proved crate), full proved test
    print("=== 1. Gate B Baseline: Tests-Only (unproved) ===", flush=True)
    results["baseline"]["tests_only"] = run_bazel(
        ["run", "--spawn_strategy=local", "//gate_b_unproved_runner:runner"]
    )
    print("  tests_only exit:", results["baseline"]["tests_only"]["exit_code"], flush=True)

    print("=== 2. Gate B Baseline: Proofs (proved library build) ===", flush=True)
    results["baseline"]["proofs"] = run_bazel(
        ["build", "--spawn_strategy=local", "//gate_b_policy:gate_b"]
    )
    print("  proofs exit:", results["baseline"]["proofs"]["exit_code"], flush=True)

    print("=== 3. Gate B Baseline: Proved Tests (proofs + tests) ===", flush=True)
    results["baseline"]["proved_tests"] = run_bazel(
        ["test", "--spawn_strategy=local", "--test_output=all", "//gate_b_policy:gate_b_test"]
    )
    print("  proved_tests exit:", results["baseline"]["proved_tests"]["exit_code"], flush=True)

    # 2. Paired mutations (only if baseline proofs & tests passed!)
    if results["baseline"]["proofs"]["exit_code"] == 0 and results["baseline"]["tests_only"]["exit_code"] == 0:
        lib_path = rattle_root / "gate_b_policy/src/lib.rt"
        orig_lib = lib_path.read_text(encoding="utf-8")

        for mut in payload.get("mutations", []):
            name = mut["name"]
            find_str = mut["find"]
            replace_str = mut["replace"]
            if find_str not in orig_lib:
                results["mutations"].append({
                    "fault": name,
                    "error": f"Mutation anchor not found: {find_str!r}"
                })
                continue

            print(f"=== Mutation: {name} ===", flush=True)
            lib_path.write_text(orig_lib.replace(find_str, replace_str, 1), encoding="utf-8")
            try:
                t_res = run_bazel(
                    ["run", "--spawn_strategy=local", "//gate_b_unproved_runner:runner"]
                )
                p_res = run_bazel(
                    ["build", "--spawn_strategy=local", "//gate_b_policy:gate_b"]
                )
                print(f"  {name}: tests_only={t_res['exit_code']} proofs={p_res['exit_code']}", flush=True)
                results["mutations"].append({
                    "fault": name,
                    "tests_only": t_res,
                    "proofs": p_res,
                })
            finally:
                lib_path.write_text(orig_lib, encoding="utf-8")

    # 3. Incomplete per-order spec demo in real Rattle
    if payload.get("run_incomplete_spec"):
        print("=== Incomplete Per-Order Spec Demo (Rattle) ===", flush=True)
        results["incomplete_spec"]["proofs"] = run_bazel(
            ["build", "--spawn_strategy=local", "//incomplete_spec_rattle:incomplete_spec"]
        )
        results["incomplete_spec"]["tests"] = run_bazel(
            ["test", "--spawn_strategy=local", "--test_output=all", "//incomplete_spec_rattle:incomplete_spec_test"]
        )
        print(
            "  incomplete_spec: proofs=",
            results["incomplete_spec"]["proofs"]["exit_code"],
            "tests=",
            results["incomplete_spec"]["tests"]["exit_code"],
            flush=True,
        )

    out_log = Path("/vol/logs/gate_b_results.json")
    out_log.parent.mkdir(parents=True, exist_ok=True)
    out_log.write_text(json.dumps(results, indent=2), encoding="utf-8")
    vol.commit()
    return results
