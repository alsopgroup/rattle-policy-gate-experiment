//! Deliberately Incomplete Per-Order Spec Demo (Phase 3 — SPEC FAILURE).
//!
//! This standalone demo NEVER alters the approved SPEC.md.
//! It demonstrates that a gate whose specification only enforces a per-order bound:
//!     SPEC_INCOMPLETE: accepted => (notional > 0 && notional <= active_cap)
//! PASSES its own spec check 100% of the time, YET still permits a severe aggregate
//! exposure violation ($6,000 + $6,000 = $12,000 > $10,000 cap).

#[derive(Debug, Clone)]
struct NaivePerOrderGate {
    active_cap_cents: u64,
    reserved_exposure_cents: u64,
}

impl NaivePerOrderGate {
    /// Deliberately incomplete: checks only per-order notional <= active_cap,
    /// ignoring prior filled/reserved exposure!
    fn submit_order(&mut self, notional_cents: u64) -> bool {
        if notional_cents > 0 && notional_cents <= self.active_cap_cents {
            self.reserved_exposure_cents += notional_cents;
            true
        } else {
            false
        }
    }
}

fn main() {
    let cap = 1_000_000u64; // $10,000.00
    let mut gate = NaivePerOrderGate {
        active_cap_cents: cap,
        reserved_exposure_cents: 0,
    };

    let orders = [600_000u64, 600_000u64]; // Two $6,000 orders
    let mut per_order_spec_passed = true;

    for (idx, &notional) in orders.iter().enumerate() {
        let accepted = gate.submit_order(notional);
        // Incomplete spec check: accepted => (notional > 0 && notional <= cap)
        let obeys_incomplete_spec = !accepted || (notional > 0 && notional <= cap);
        per_order_spec_passed &= obeys_incomplete_spec;
        println!(
            "Order {}: notional={} cents, accepted={}, obeys_incomplete_per_order_spec={}, cumulative_reserved={} cents",
            idx + 1,
            notional,
            accepted,
            obeys_incomplete_spec,
            gate.reserved_exposure_cents
        );
    }

    let aggregate_violated = gate.reserved_exposure_cents > cap;
    println!("---");
    println!("INCOMPLETE_SPEC_SELF_CHECK_PASSED={}", per_order_spec_passed);
    println!("AGGREGATE_EXPOSURE_VIOLATED={}", aggregate_violated);
    println!(
        "SUMMARY: SPEC FAILURE demonstrated — incomplete per-order spec passed ({}), while aggregate exposure reached {} cents > {} cents cap (+{} cents breach).",
        per_order_spec_passed,
        gate.reserved_exposure_cents,
        cap,
        gate.reserved_exposure_cents.saturating_sub(cap)
    );

    assert!(per_order_spec_passed, "Incomplete per-order spec must pass its own check");
    assert!(aggregate_violated, "Must demonstrate aggregate violation under incomplete spec");
}
