# Does a Proof Add Anything to Strong Tests?

### An independent experiment on a deterministic trading-agent policy gate: plain Rust tests vs. Anthropic's Rattle

**Independent experiment by Aaron Alsop** ([alsop.ie](https://alsop.ie)) · December 2026

> **Scope and disclaimers.** This is an **independent experiment**. It is **not** an Anthropic collaboration, and Anthropic has not reviewed or endorsed it. It makes **no claims** about trading performance, profitability, legal or regulatory compliance, or production safety. It is an offline prototype: no broker, no credentials, no exchange integrations, no live or real market data, and no runtime network calls. "Policy compliance" in this document means adherence to an approved *internal* rule, not a legal finding. Anthropic's Rattle is a research preview that its authors say should not be used for production.

---

Two agents each ask to place a $6,000 order. Each order looks fine on its own. Together, they exceed a $10,000 cap before either order fills. Now suppose one agent tries to raise the cap itself. The question isn’t whether an AI can explain its reasoning. It’s whether the software can show that the approval rules still held.

## Thesis

A trading agent should **propose** an order, not decide which risk policy applies. A human-approved, versioned policy and a deterministic execution gate make that separation explicit. [Anthropic's Rattle](https://github.com/anthropics/rattle) is an experimental way to add machine-checked evidence that the gate honors specific policy invariants. This experiment asks one narrow question: **what does the proof add to a strong test suite?** It does not ask whether Rattle makes better trades or guarantees legal compliance.

## Results at a glance

| Check | Faults caught (of 5 seeded) |
|---|---|
| Baseline plain-Rust tests (Gate A) | **5 / 5** |
| Rattle-language tests, proofs not applied (Gate B tests-only) | **5 / 5** |
| Rattle proofs (Gate B proofs) | **4 / 5** |

- **Verdict:** a tie on this 5-mutation sample. There were **0 unique detections** over the strong test suite.
- One fault (`strict_lt_instead_of_le`) survived the safety-only proof and was caught only by tests.
- A proof with a valid, green result still certified an **incomplete spec**: two $6,000 orders accumulated $12,000 under a $10,000 cap.
- Getting Rattle running was the expensive part: a from-source bootstrap on native x86-64 Linux took about 3.5 hours, and the local Apple Silicon Docker attempt hit its 600 s cap.

Everything below is taken from the recorded artifacts in this repo: [`REPORT.md`](REPORT.md), [`report.json`](report.json), [`SPEC.md`](SPEC.md) and [`logs/`](logs/).

---

## 1. The failure that matters

Two failures, both ordinary and both easy to miss:

1. **Aggregate exposure.** Each of two $6,000 orders passes a per-order check against a $10,000 cap. The cap applies to `filled + reserved` exposure, so the second order must be rejected *before the first one fills*. The gate reserves exposure on acceptance (fixture `08_two_6000_orders_under_10000_cap`).
2. **Attempted self-approval.** A trading agent tries to schedule a $20,000 cap for itself. The gate must reject the change and leave the policy untouched (fixture `10_unauthorized_policy_increase_to_20000`).

**Definition used throughout:** *policy compliance* means the gate's behavior adheres to an approved internal rule written in [`SPEC.md`](SPEC.md). It is not a legal or regulatory finding.

## 2. What Anthropic built (and what it took to run)

[Rattle](https://github.com/anthropics/rattle) lets you attach **contracts** to Rust-like code and have the toolchain check **proofs** that the code meets them. A proof covers a *modeled* input space (here, every `u64`), where a test only covers *sampled* cases. Per the upstream README, Rattle's contracts become proof obligations over MIR (the compiler's intermediate representation), the proofs end at a model of x86 and Linux whose match with the real thing is tested rather than proved, and it is a research preview that says not to use it for production. See the [upstream README](https://github.com/anthropics/rattle/blob/main/README.md).

- **Pinned upstream commit:** `3237c1496bb7566637d2bacf51c67d8c984d4e56` (`anthropics/rattle`).
- **Proof tactic:** all three proof targets were discharged with `Rattle.core.specs.Lemmas.Auto.auto`, with **zero axioms**.
- **Not vendored here:** the upstream checkout is intentionally excluded from this repo (see [Reproducing](#reproducing-the-results)).

### Feasibility and build timings (as recorded)

| Environment | What was run | Outcome |
|---|---|---|
| Apple Silicon (arm64) Mac, Docker linux/amd64 emulation, 7.65 GiB Docker VM RAM | `timeout 600 ./bootstrap.sh` | **Timed out at 600 s** (exit 124) during Stage 0 |
| Native x86-64 Linux with AVX2 on Modal, 16 vCPU / 48 GiB RAM | Upstream `./bootstrap.sh` from source | **Succeeded**, ~3.5 h (`BOOTSTRAP_EXIT_CODE=0`). Stage 0 begins 16:01:25Z and Stage 5 begins 19:34:36Z in [the log](logs/phase0/modal_phase0_run2.log). Stages 4 and 5 are byte-identical; `build/rattle` sha256 `f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0` |
| Native x86-64 Linux on Modal, 4 vCPU / 16 GiB RAM, cached compiler | `echo hello \| bazel run --spawn_strategy=local //tests/programs/cat` (upstream's official example) | **Succeeded**, exit 0, 56/56 actions proved and built, **575.6 s** elapsed |

- `--spawn_strategy=local` was required because unprivileged Modal containers do not allow Bazel's linux-sandbox mount.
- **Once the compiler and `//library/core` were cached**, [`REPORT.md`](REPORT.md) describes proof builds as "~17s incremental". The raw Bazel `Elapsed time` values in [`logs/gate_b/gate_b_results.json`](logs/gate_b/gate_b_results.json) are 14.222 s for the baseline proof build, 15.801 s for the baseline proved tests, and 8.211 s to 10.522 s for the five mutated proof runs.
- **Plain Rust, for scale:** the Gate A `cargo test` build finished in **1.85 s** ([`logs/gate_a/cargo_test.log`](logs/gate_a/cargo_test.log)). This is a compile time from a log line, not a like-for-like proof-versus-test benchmark.

## 3. Who decides what is current

The trading agent never selects the risk policy. A separate pipeline proposes changes, a designated human approves them, and the gate picks the applicable approved version on its own.

```mermaid
flowchart LR
    SRC["Official sources<br/>(rules, limits, notices)"] --> MON["Monitoring / Proposer Agent<br/>proposes policy changes"]
    MON -->|"proposed change"| HUM["Designated Human Approver<br/>approves interpretation,<br/>scope, effective time"]
    HUM -->|"approved, versioned policy"| POL[("Versioned Policy Table<br/>v1: cap $10,000 before noon<br/>v2: cap $8,000 from noon")]
    TRD["Trading Agent<br/>proposes orders only"] -->|"order intent"| GATE{{"Deterministic Order Gate<br/>selects the applicable approved<br/>policy version by clock"}}
    POL --> GATE
    GATE -->|"accepted intent"| SINK["Order sink (mock)"]
    GATE -.->|"reject, state unchanged"| TRD
    RATTLE["Rattle: proofs about the gate's code<br/>(does not monitor or interpret rules)"] -.->|"checks invariants of"| GATE
```

Rattle's role is narrow: it checks stated invariants about the gate's code. It does **not** monitor sources, interpret rules, or decide which policy is current. Per [`SPEC.md`](SPEC.md), authentication and signing of the actor role are explicitly out of scope: the verified role is an input to the gate.

## 4. The experiment

**One fixed policy, one approved change at noon, one unapproved attempted increase.** The frozen spec ([`SPEC.md`](SPEC.md), v1) defines a single long-only `BTC-PERP` instrument, `u64` cent notionals with checked arithmetic, policy v1 (cap $10,000.00 for `t < 43200`) and v2 (cap $8,000.00 from `t >= 43200`, i.e. noon).

| Component | What it is |
|---|---|
| **19 canonical fixtures** | [`fixtures/canonical_fixtures.json`](fixtures/canonical_fixtures.json): cap boundaries, overflow, invalid input, two $6,000 orders, 11:59:59 vs 12:00:00, stale/wrong-scope/ambiguous policy, unauthorized increase to $20,000, a legitimate scheduled change, and a cap below existing exposure |
| **Independent Python oracle** | [`oracle/oracle.py`](oracle/oracle.py), written separately from the Rust gate. Verified the fixtures: **25 steps passed, 0 failed** across 19 scenarios. The replay check: **25 steps checked, 0 mismatches** |
| **Gate A: plain Rust** | [`gate_a_rust/`](gate_a_rust/), zero external crates. Unit tests plus **10,000 deterministic seeded property cases** (SplitMix64 seed `0x5EED_2026_1219_0001`, 586 reachable valid accepts verified) |
| **Replay harness** | Replays the 19 scenarios through a `MockOrderSink`: 19 scenarios replayed, **6 accepted intents** written to the sink. Repeat `intent_id` handling is a separate, explicitly *unproven* harness property |
| **Gate B: Rattle** | [`gate_b_rattle/`](gate_b_rattle/): the same policy in Rattle with 3 proof targets (below) |
| **5 paired mutations** | Implementation-only faults, applied to both gates |

**The three proof targets** (Gate B):

1. `submit_order` (`cap_safety`, `reject_unchanged`): acceptance implies `filled + reserved + notional <= active_cap`, an exact reservation update and positive notional; rejection leaves state unchanged.
2. `schedule_policy_change` (`unauth_unchanged`, `reject_unchanged`): a non-approver is always rejected with state unchanged.
3. `select_policy` + `slot_matches` (`noon_boundary`, a stretch proof): `t < 43200` selects v1 ($10k) and `t >= 43200` selects v2 ($8k).

**The five mutations:** `drop_reservations`, `strict_lt_instead_of_le`, `omit_reservation_on_accept`, `accept_unauthorized_policy`, `previous_policy_at_noon`.

**Tests vs. proofs, kept separate.** Rattle's Bazel `rattle_test` couples tests with proof checking: it builds a proved harness and rejects `proved=False` library dependencies. To compare tests-only against proofs, Gate B tests ran through a standalone `rattle_binary(proved=False)` ([`gate_b_unproved_runner/`](gate_b_unproved_runner/), target `//gate_b_unproved_runner:runner`) executing the same 19-scenario function, while proofs ran via `bazel build //gate_b_policy:gate_b`. (`gate_b_rattle/` is synced into the Rattle workspace as `gate_b_policy/` by [`scripts/run_gate_b_modal.py`](scripts/run_gate_b_modal.py).)

### Repository layout

```text
SPEC.md                      Frozen v1 policy spec, trust assumptions, safety-vs-liveness note
REPORT.md, report.json       Human- and machine-readable results (generated from logs/)
fixtures/                    19 canonical scenarios
oracle/oracle.py             Independent Python reference oracle
gate_a_rust/                 Plain-Rust gate, tests, replay harness, 5 mutation features
gate_b_rattle/               Gate B in Rattle: source, specs, proofs, BUILD.bazel
gate_b_unproved_runner/      rattle_binary(proved=False) tests-only runner
incomplete_spec_demo/        Rust demo of a deliberately incomplete per-order spec
incomplete_spec_rattle/      The same incomplete spec, proved in Rattle
docker/Dockerfile.rattle-amd64   linux/amd64 image matching upstream prerequisites
modal_rattle.py, modal_gate_b.py Modal runners: bootstrap, official example, Gate B suite
scripts/                     test.sh, mutate.sh, proof.sh, run_gate_b_modal.py, generate_report.py
logs/                        Raw run logs (local paths and workspace name redacted)
```

### Reproducing the results

```bash
# Gate A: oracle, unit + property tests, replay + oracle replay check, incomplete-spec demo (offline)
./scripts/test.sh

# Gate A: 5 paired mutations against the frozen tests
./scripts/mutate.sh

# Regenerate REPORT.md and report.json from logs/
python3 scripts/generate_report.py
```

The Rattle side needs the pinned upstream checkout, which is not included here:

```bash
git clone https://github.com/anthropics/rattle upstream/rattle
git -C upstream/rattle checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56

# Bounded 600 s local attempt in linux/amd64 Docker (expected to hit the timeout on a small Apple Silicon VM)
./scripts/proof.sh

# Native x86-64 Linux on Modal (requires your own Modal account)
python3 -m modal run modal_rattle.py::smoke_check
python3 -m modal run --detach modal_rattle.py::phase0_bootstrap   # ~3.5 h in this experiment
python3 scripts/run_gate_b_modal.py                               # Gate B proofs, tests-only runs, mutations, incomplete spec
```

Upstream's own prerequisites are x86-64 Linux with AVX2, 32 GiB RAM and 4–6 hours on 12 cores for the from-source bootstrap. The official example used for verification is `echo hello | bazel run --spawn_strategy=local //tests/programs/cat`.

## 5. Results and limits

### Fault-by-fault

| Seeded fault | Baseline Rust tests | Rattle tests (no proof) | Rattle proofs | Explanation |
|---|:---:|:---:|:---:|---|
| `drop_reservations` | caught | caught | **caught** | `cap_safety` failed: the prover could not show `filled + reserved <= active_cap` |
| `strict_lt_instead_of_le` | caught | caught | **survived** | The safety-only postcondition still holds under `<`; only the exact-cap fixture catches it |
| `omit_reservation_on_accept` | caught | caught | **caught** | `cap_safety` failed: could not prove `new.reserved == old.reserved + notional` |
| `accept_unauthorized_policy` | caught | caught | **caught** | `unauth_unchanged` failed with a counterexample at `actor = 0` |
| `previous_policy_at_noon` | caught | caught | **caught** | `slot_matches` failed with a counterexample at `t == effective_until` |
| **Total** | **5 / 5** | **5 / 5** | **4 / 5** | Baseline clean runs passed in all three columns |

The baseline (unmutated) runs passed everywhere: the Gate A suite, the Gate B tests-only runner (all 19 scenarios, exit 0), and the proofs (exit 0). Mutated tests-only runs reported exit -4 (abort/SIGILL); mutated Gate A runs reported exit 101.

### Three findings worth keeping

**(a) A safety proof can let a valid-input rejection through.** `strict_lt_instead_of_le` replaces `<=` with `<`. Both test gates failed immediately on fixture `02_exact_cap`. The Rattle proof **passed** (exit 0). Whenever the mutant accepts, `total < cap` implies `total <= cap`, so `Accepted => total <= cap` still holds. A reject-everything gate satisfies a safety-only contract vacuously. Catching over-rejection needs a liveness/completeness contract (`valid_inputs && total <= cap => Accepted`) or a boundary test.

**(b) A valid proof can certify the wrong rule.** The deliberately incomplete spec says only `Accepted => notional <= active_cap` and ignores aggregate exposure. Both the plain-Rust demo and **real Rattle** passed it green (`//incomplete_spec_rattle:incomplete_spec` proved, exit 0), while the companion test showed two $6,000 orders reaching **$12,000 reserved under a $10,000 cap, a $2,000 breach** (`spec_failure`). From [`logs/incomplete_spec/demo.log`](logs/incomplete_spec/demo.log):

```text
Order 1: notional=600000 cents, accepted=true, obeys_incomplete_per_order_spec=true, cumulative_reserved=600000 cents
Order 2: notional=600000 cents, accepted=true, obeys_incomplete_per_order_spec=true, cumulative_reserved=1200000 cents
INCOMPLETE_SPEC_SELF_CHECK_PASSED=true
AGGREGATE_EXPOSURE_VIOLATED=true
```

**(c) Honest verdict: 0 unique detections over strong tests in this sample.** Every fault the proofs caught, the tests also caught. What the proofs added is different in kind: universal coverage over all `u64` inputs instead of sampled inputs, and exact counterexamples (`actor = 0`, `t == effective_until`).

### Limits

- **Five mutations is a small sample.** It says nothing about how often proofs beat tests on larger or subtler code.
- **Tests were deliberately strong** (19 fixtures, an independent oracle, 10,000 seeded properties). Against weaker tests the picture could differ.
- **Proofs cover only what the spec states.** Finding (b) is the general failure mode.
- **Assurance scope:** Rattle's proofs end at a model of x86 and Linux; this experiment did not examine that model.
- **Modeled gate only:** repeat `intent_id` detection is an unproven harness property; authentication of the actor role, persistence, fills and cancellations are out of scope.
- **Single toolchain run on one pinned commit.** The effort numbers describe this one setup.

## 6. The takeaway

**What carries over immediately, without Rattle:**

- Keep the agent on the *proposing* side. A human-approved, versioned policy that the gate selects by the authoritative clock is a design decision, not a tooling one.
- Account for exposure as `filled + reserved` and reserve on acceptance, so concurrent proposals cannot jointly breach a cap.
- Make the gate deterministic and give it no I/O, so replay and a mock sink can check it.
- Pair the code with an independently written oracle and seeded property tests. This setup caught 5/5 seeded faults on its own.
- Write liveness and boundary tests (exact cap, noon) next to any safety contract.

**Where Rattle's cost earns its keep:** small, high-stakes invariant kernels where sampled tests could miss rare states, and where you want machine-checked evidence plus exact counterexamples. The price in this experiment was steep toolchain friction: no prebuilt binaries, a ~3.5 h native x86-64 Linux bootstrap, and 32+ GiB RAM recommended. Once the compiler was cached, writing the three proofs was reasonably ergonomic and `auto` discharged them after one explicit `ensures` contract on `slot_matches`. Whether that earns its cost depends on how expensive an uncaught rare-state failure would be for you.

---

## About the author / get to know me

I'm Aaron Alsop. I build with AI tools and coding agents and care a lot about governance: where agents fail and what has to be true before you trust them. I'm also a lifelong car nut who builds cars from the ground up as a hobby. This experiment came out of wanting evidence about an agent's boundaries, not an explanation of its reasoning.

- Website and portfolio: **[alsop.ie](https://alsop.ie)**
- LinkedIn: **[linkedin.com/in/aaronalsop](https://www.linkedin.com/in/aaronalsop/)**

## Credits and notes

- [Rattle](https://github.com/anthropics/rattle) is Anthropic's project, used here at the pinned commit above under its own license. It is not redistributed in this repository.
- Logs have local filesystem paths and the Modal workspace name replaced with `<repo>` and `<workspace>`. No findings or numbers were altered.
- Results are specific to this offline experiment and do not represent trading performance, profitability, legal compliance, or production safety.
