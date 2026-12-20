"""
Modal runner for Anthropic Rattle Phase 0 (from-source bootstrap) and smoke check
on native x86-64 Linux (16 vCPU, 48 GiB RAM, 512 GiB ephemeral disk).

Usage:
  # 1. Fast ~10s check (native x86_64, AVX2, rustc, bazel, writable /vol)
  python3 -m modal run modal_rattle.py::smoke_check

  # 2. Detached Phase 0 upstream Rattle bootstrap (4-6h on 12-16 native x86-64 cores)
  python3 -m modal run --detach modal_rattle.py::phase0_bootstrap

Pinned upstream commit: 3237c1496bb7566637d2bacf51c67d8c984d4e56 (anthropics/rattle)
"""

from __future__ import annotations

import datetime
import os
import shutil
import subprocess
from pathlib import Path

import modal

APP_NAME = "rattle-experiment-phase0"
VOLUME_NAME = "rattle-experiment-vol"
PINNED_COMMIT = "3237c1496bb7566637d2bacf51c67d8c984d4e56"
RATTLE_REPO = "https://github.com/anthropics/rattle.git"

app = modal.App(APP_NAME)
vol = modal.Volume.from_name(VOLUME_NAME, create_if_missing=True)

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


def _seed_persistent_tool_dirs() -> dict:
    """Seed /vol/rustup and /vol/cargo from image on first run so caches persist across runs."""
    vol_rustup = Path("/vol/rustup")
    vol_cargo = Path("/vol/cargo")
    vol_bazel = Path("/vol/bazel-cache")
    vol_bazel.mkdir(parents=True, exist_ok=True)

    if not vol_rustup.exists():
        shutil.copytree("/usr/local/rustup", vol_rustup, symlinks=True)
    if not vol_cargo.exists():
        shutil.copytree("/usr/local/cargo", vol_cargo, symlinks=True)

    env = os.environ.copy()
    env["RUSTUP_HOME"] = str(vol_rustup)
    env["CARGO_HOME"] = str(vol_cargo)
    env["TEST_TMPDIR"] = str(vol_bazel)
    env["PATH"] = f"{vol_cargo}/bin:" + env.get("PATH", "")
    return env


@app.function(
    image=image,
    cpu=2.0,
    memory=4096,
    timeout=300,
    volumes={"/vol": vol},
)
def smoke_check() -> dict:
    """Fast ~10s check verifying native x86_64, AVX2, rustc, bazel, and writable /vol."""
    cmd = """
set -euo pipefail
echo "=== Host ==="
uname -a
echo "arch=$(uname -m) nproc=$(nproc)"
echo -n "avx2="
grep -m1 -o avx2 /proc/cpuinfo || echo "MISSING"
free -h
df -h /vol
rustc --version
rustup toolchain list
USE_BAZEL_VERSION=9.4.0 bazel --version
mkdir -p /vol/logs
date -u +"%Y-%m-%dT%H:%M:%SZ" > /vol/logs/smoke_check.txt
echo "vol_write=OK"
"""
    proc = subprocess.run(["bash", "-lc", cmd], capture_output=True, text=True)
    vol.commit()
    print(proc.stdout)
    if proc.stderr:
        print("STDERR:", proc.stderr)
    return {
        "exit_code": proc.returncode,
        "stdout": proc.stdout,
        "stderr": proc.stderr,
    }


@app.function(
    image=image,
    cpu=16.0,
    memory=49152,
    ephemeral_disk=524288,
    timeout=28800,
    volumes={"/vol": vol},
)
def phase0_bootstrap() -> dict:
    """
    Reuse or clone & pin anthropics/rattle at PINNED_COMMIT into /vol/rattle and run
    upstream ./bootstrap.sh on native x86-64 Linux (16 CPU, 48 GiB RAM, 512 GiB disk).
    Preserves Stage 0 antt/target artifacts already cached on /vol.
    """
    log_dir = Path("/vol/logs")
    log_dir.mkdir(parents=True, exist_ok=True)
    log_path = log_dir / "modal_phase0_run2.log"
    rattle_dir = Path("/vol/rattle")

    env = _seed_persistent_tool_dirs()

    def ts() -> str:
        return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

    with log_path.open("w", encoding="utf-8", buffering=1) as logf:
        def emit(msg: str) -> None:
            line = f"[{ts()}] {msg}"
            logf.write(line + "\n")
            logf.flush()
            print(line, flush=True)

        def run_logged(cmd: str, cwd: str = None) -> int:
            emit(f"$ {cmd}")
            proc = subprocess.Popen(
                ["bash", "-lc", cmd],
                cwd=cwd,
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                bufsize=1,
            )
            assert proc.stdout is not None
            for raw_line in proc.stdout:
                stripped = raw_line.rstrip("\n")
                stamped = f"[{ts()}] {stripped}"
                logf.write(stamped + "\n")
                logf.flush()
                print(stamped, flush=True)
            rc = proc.wait()
            emit(f"[exit_code={rc}]")
            return rc

        try:
            emit("=== Phase 0 Run 2 starting (16 vCPU, 48 GiB RAM, 512 GiB disk) ===")
            run_logged("uname -a && uname -m && nproc && (grep -m1 -o avx2 /proc/cpuinfo || echo NO_AVX2) && free -h && df -h")

            # Reuse /vol/rattle if already cloned at pinned commit (preserving antt/target!)
            if (rattle_dir / ".git").exists():
                head = subprocess.check_output(
                    ["git", "-C", str(rattle_dir), "rev-parse", "HEAD"], text=True
                ).strip()
                emit(f"Existing /vol/rattle found at HEAD={head}")
                if head != PINNED_COMMIT:
                    rc = run_logged(
                        f"git -C {rattle_dir} fetch --depth 1 origin {PINNED_COMMIT} && "
                        f"git -C {rattle_dir} checkout {PINNED_COMMIT}"
                    )
                    if rc != 0:
                        return {"exit_code": rc, "stage": "git_pin", "log_path": str(log_path)}
            else:
                rc = run_logged(f"git clone --depth 1 {RATTLE_REPO} {rattle_dir}")
                if rc != 0:
                    return {"exit_code": rc, "stage": "git_clone", "log_path": str(log_path)}
                rc = run_logged(
                    f"git -C {rattle_dir} checkout {PINNED_COMMIT} || "
                    f"(git -C {rattle_dir} fetch --depth 1 origin {PINNED_COMMIT} && git -C {rattle_dir} checkout {PINNED_COMMIT})"
                )
                if rc != 0:
                    return {"exit_code": rc, "stage": "git_pin", "log_path": str(log_path)}

            run_logged(f"git -C {rattle_dir} rev-parse HEAD && ls -ld /vol/rattle/antt/target 2>/dev/null || echo 'no antt/target cache yet'")
            vol.commit()

            # Exact upstream build commands from rattle/README.md
            bootstrap_rc = run_logged(
                "cd /vol/rattle/antt && rustup target add x86_64-unknown-linux-musl && "
                "cd /vol/rattle/rattle && ./bootstrap.sh"
            )
            emit(f"BOOTSTRAP_EXIT_CODE={bootstrap_rc}")

            # If bootstrap succeeded, run the simplest official example from rattle/README.md
            cat_rc = None
            if bootstrap_rc == 0:
                cat_rc = run_logged("cd /vol/rattle/rattle && echo hello | bazel run //tests/programs/cat")
                emit(f"CAT_EXAMPLE_EXIT_CODE={cat_rc}")

            tail = "\n".join(log_path.read_text(encoding="utf-8", errors="replace").splitlines()[-40:])
            return {
                "bootstrap_exit_code": bootstrap_rc,
                "cat_example_exit_code": cat_rc,
                "pinned_commit": PINNED_COMMIT,
                "log_path": str(log_path),
                "log_tail": tail,
            }
        finally:
            vol.commit()
