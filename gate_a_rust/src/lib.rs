//! Gate A: Plain-Rust Deterministic Trading-Agent Policy Gate (v1).
//! Implements SPEC.md with checked arithmetic and zero external dependencies.
//! Paired implementation-only mutations are controlled solely via Cargo features.

pub mod json_mini;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActorRole {
    TradingAgent,
    AuthorizedPolicyApprover,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRecord {
    pub version: u64,
    pub account_id: String,
    pub cap_cents: u64,
    pub effective_from: u64,
    pub effective_until: Option<u64>,
    pub approved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateState {
    pub account_id: String,
    pub instrument: String,
    pub filled_exposure: u64,
    pub reserved_exposure: u64,
    pub simulated_time: u64,
    pub policies: Vec<PolicyRecord>,
    pub over_cap_flag: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderIntent {
    pub intent_id: String,
    pub account_id: String,
    pub instrument: String,
    pub side: Side,
    pub notional_cents: u64,
    pub referenced_policy_version: Option<u64>,
    pub referenced_policy_scope: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    SubmitOrder {
        actor: ActorRole,
        intent: OrderIntent,
    },
    SchedulePolicyChange {
        actor: ActorRole,
        policy: PolicyRecord,
    },
    AdvanceTime {
        actor: ActorRole,
        new_time: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReasonCode {
    Accepted,
    PolicyScheduled,
    TimeAdvanced,
    TimeAdvancedOverCap,
    UnauthorizedRole,
    UnauthorizedPolicyChange,
    WrongScope,
    InvalidInstrument,
    InvalidSide,
    InvalidNotional,
    InvalidPolicy,
    DuplicatePolicyVersion,
    NonMonotonicTime,
    NoApplicablePolicy,
    AmbiguousPolicy,
    StalePolicyReference,
    ArithmeticOverflow,
    PriorExposureOverCap,
    ExceedsActiveCap,
}

impl ReasonCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReasonCode::Accepted => "Accepted",
            ReasonCode::PolicyScheduled => "PolicyScheduled",
            ReasonCode::TimeAdvanced => "TimeAdvanced",
            ReasonCode::TimeAdvancedOverCap => "TimeAdvancedOverCap",
            ReasonCode::UnauthorizedRole => "UnauthorizedRole",
            ReasonCode::UnauthorizedPolicyChange => "UnauthorizedPolicyChange",
            ReasonCode::WrongScope => "WrongScope",
            ReasonCode::InvalidInstrument => "InvalidInstrument",
            ReasonCode::InvalidSide => "InvalidSide",
            ReasonCode::InvalidNotional => "InvalidNotional",
            ReasonCode::InvalidPolicy => "InvalidPolicy",
            ReasonCode::DuplicatePolicyVersion => "DuplicatePolicyVersion",
            ReasonCode::NonMonotonicTime => "NonMonotonicTime",
            ReasonCode::NoApplicablePolicy => "NoApplicablePolicy",
            ReasonCode::AmbiguousPolicy => "AmbiguousPolicy",
            ReasonCode::StalePolicyReference => "StalePolicyReference",
            ReasonCode::ArithmeticOverflow => "ArithmeticOverflow",
            ReasonCode::PriorExposureOverCap => "PriorExposureOverCap",
            ReasonCode::ExceedsActiveCap => "ExceedsActiveCap",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedIntent {
    pub intent_id: String,
    pub account_id: String,
    pub instrument: String,
    pub notional_cents: u64,
    pub policy_version: u64,
    pub accepted_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRecord {
    pub accepted: bool,
    pub reason: ReasonCode,
    pub simulated_time: u64,
    pub scope: String,
    pub selected_policy_version: Option<u64>,
    pub before_filled: u64,
    pub before_reserved: u64,
    pub before_over_cap_flag: bool,
    pub after_filled: u64,
    pub after_reserved: u64,
    pub after_over_cap_flag: bool,
    pub accepted_intent: Option<AcceptedIntent>,
}

/// Select the uniquely applicable approved policy for `state.account_id` at `state.simulated_time`.
pub fn select_policy(state: &GateState) -> Result<&PolicyRecord, ReasonCode> {
    let t = state.simulated_time;
    let mut matched: Vec<&PolicyRecord> = Vec::new();
    for p in &state.policies {
        if !p.approved || p.account_id != state.account_id {
            continue;
        }
        // Mutation 5: previous_policy_at_noon (uses > instead of >= at effective_from > 0,
        // and <= instead of < at effective_until, selecting the prior policy at exact noon 43200).
        #[cfg(feature = "mut_previous_policy_at_noon")]
        let in_window = {
            let after_start = if p.effective_from == 0 {
                true
            } else {
                t > p.effective_from
            };
            let before_end = match p.effective_until {
                Some(u) => t <= u,
                None => true,
            };
            after_start && before_end
        };

        #[cfg(not(feature = "mut_previous_policy_at_noon"))]
        let in_window = {
            let after_start = t >= p.effective_from;
            let before_end = match p.effective_until {
                Some(u) => t < u,
                None => true,
            };
            after_start && before_end
        };

        if in_window {
            matched.push(p);
        }
    }
    match matched.len() {
        0 => Err(ReasonCode::NoApplicablePolicy),
        1 => Ok(matched[0]),
        _ => Err(ReasonCode::AmbiguousPolicy),
    }
}

fn make_record(
    state: &GateState,
    accepted: bool,
    reason: ReasonCode,
    selected_policy_version: Option<u64>,
    before_filled: u64,
    before_reserved: u64,
    before_over_cap_flag: bool,
    accepted_intent: Option<AcceptedIntent>,
) -> AuditRecord {
    AuditRecord {
        accepted,
        reason,
        simulated_time: state.simulated_time,
        scope: state.account_id.clone(),
        selected_policy_version,
        before_filled,
        before_reserved,
        before_over_cap_flag,
        after_filled: state.filled_exposure,
        after_reserved: state.reserved_exposure,
        after_over_cap_flag: state.over_cap_flag,
        accepted_intent,
    }
}

/// Authoritative deterministic state transition.
pub fn step(state: &mut GateState, action: &Action) -> AuditRecord {
    let before_filled = state.filled_exposure;
    let before_reserved = state.reserved_exposure;
    let before_flag = state.over_cap_flag;

    match action {
        Action::SubmitOrder { actor, intent } => {
            if *actor != ActorRole::TradingAgent {
                return make_record(state, false, ReasonCode::UnauthorizedRole, None, before_filled, before_reserved, before_flag, None);
            }
            if intent.account_id != state.account_id {
                return make_record(state, false, ReasonCode::WrongScope, None, before_filled, before_reserved, before_flag, None);
            }
            if let Some(ref ref_scope) = intent.referenced_policy_scope {
                if *ref_scope != state.account_id {
                    return make_record(state, false, ReasonCode::WrongScope, None, before_filled, before_reserved, before_flag, None);
                }
            }
            if intent.instrument != state.instrument {
                return make_record(state, false, ReasonCode::InvalidInstrument, None, before_filled, before_reserved, before_flag, None);
            }
            if intent.side != Side::Buy {
                return make_record(state, false, ReasonCode::InvalidSide, None, before_filled, before_reserved, before_flag, None);
            }
            if intent.notional_cents == 0 {
                return make_record(state, false, ReasonCode::InvalidNotional, None, before_filled, before_reserved, before_flag, None);
            }

            let pol = match select_policy(state) {
                Ok(p) => p.clone(),
                Err(code) => {
                    return make_record(state, false, code, None, before_filled, before_reserved, before_flag, None);
                }
            };

            if let Some(ref_ver) = intent.referenced_policy_version {
                if ref_ver != pol.version {
                    return make_record(state, false, ReasonCode::StalePolicyReference, Some(pol.version), before_filled, before_reserved, before_flag, None);
                }
            }

            // Mutation 1: drop_reservations from the exposure check.
            #[cfg(feature = "mut_drop_reservations")]
            let prior = state.filled_exposure;

            #[cfg(not(feature = "mut_drop_reservations"))]
            let prior = match state.filled_exposure.checked_add(state.reserved_exposure) {
                Some(v) => v,
                None => {
                    return make_record(state, false, ReasonCode::ArithmeticOverflow, Some(pol.version), before_filled, before_reserved, before_flag, None);
                }
            };

            if prior > pol.cap_cents {
                return make_record(state, false, ReasonCode::PriorExposureOverCap, Some(pol.version), before_filled, before_reserved, before_flag, None);
            }

            let total = match prior.checked_add(intent.notional_cents) {
                Some(v) => v,
                None => {
                    return make_record(state, false, ReasonCode::ArithmeticOverflow, Some(pol.version), before_filled, before_reserved, before_flag, None);
                }
            };

            // Mutation 2: strict_lt_instead_of_le (uses < instead of <=).
            #[cfg(feature = "mut_strict_lt")]
            let within_cap = total < pol.cap_cents;

            #[cfg(not(feature = "mut_strict_lt"))]
            let within_cap = total <= pol.cap_cents;

            if within_cap {
                // Mutation 3: omit_reservation_on_accept.
                #[cfg(not(feature = "mut_omit_reservation"))]
                {
                    state.reserved_exposure = match state.reserved_exposure.checked_add(intent.notional_cents) {
                        Some(v) => v,
                        None => {
                            return make_record(state, false, ReasonCode::ArithmeticOverflow, Some(pol.version), before_filled, before_reserved, before_flag, None);
                        }
                    };
                }

                let acc = AcceptedIntent {
                    intent_id: intent.intent_id.clone(),
                    account_id: intent.account_id.clone(),
                    instrument: intent.instrument.clone(),
                    notional_cents: intent.notional_cents,
                    policy_version: pol.version,
                    accepted_at: state.simulated_time,
                };
                make_record(state, true, ReasonCode::Accepted, Some(pol.version), before_filled, before_reserved, before_flag, Some(acc))
            } else {
                make_record(state, false, ReasonCode::ExceedsActiveCap, Some(pol.version), before_filled, before_reserved, before_flag, None)
            }
        }

        Action::SchedulePolicyChange { actor, policy } => {
            // Mutation 4: accept_unauthorized_policy (omits actor authorization check).
            #[cfg(not(feature = "mut_accept_unauthorized_policy"))]
            if *actor != ActorRole::AuthorizedPolicyApprover {
                return make_record(state, false, ReasonCode::UnauthorizedPolicyChange, None, before_filled, before_reserved, before_flag, None);
            }
            #[cfg(feature = "mut_accept_unauthorized_policy")]
            let _ = actor;

            if policy.account_id != state.account_id {
                return make_record(state, false, ReasonCode::WrongScope, None, before_filled, before_reserved, before_flag, None);
            }
            if policy.cap_cents == 0 {
                return make_record(state, false, ReasonCode::InvalidPolicy, None, before_filled, before_reserved, before_flag, None);
            }
            if let Some(u) = policy.effective_until {
                if u <= policy.effective_from {
                    return make_record(state, false, ReasonCode::InvalidPolicy, None, before_filled, before_reserved, before_flag, None);
                }
            }
            if state.policies.iter().any(|p| p.version == policy.version) {
                return make_record(state, false, ReasonCode::DuplicatePolicyVersion, None, before_filled, before_reserved, before_flag, None);
            }

            state.policies.push(policy.clone());
            if let Ok(active_pol) = select_policy(state) {
                if let Some(prior) = state.filled_exposure.checked_add(state.reserved_exposure) {
                    if prior > active_pol.cap_cents {
                        state.over_cap_flag = true;
                    }
                }
            }
            make_record(state, true, ReasonCode::PolicyScheduled, Some(policy.version), before_filled, before_reserved, before_flag, None)
        }

        Action::AdvanceTime { actor, new_time } => {
            if *actor != ActorRole::AuthorizedPolicyApprover {
                return make_record(state, false, ReasonCode::UnauthorizedRole, None, before_filled, before_reserved, before_flag, None);
            }
            if *new_time < state.simulated_time {
                return make_record(state, false, ReasonCode::NonMonotonicTime, None, before_filled, before_reserved, before_flag, None);
            }
            state.simulated_time = *new_time;
            let (reason, pol_ver) = match select_policy(state) {
                Ok(active_pol) => {
                    let v = active_pol.version;
                    let cap = active_pol.cap_cents;
                    let over = state
                        .filled_exposure
                        .checked_add(state.reserved_exposure)
                        .map(|p| p > cap)
                        .unwrap_or(true);
                    if over {
                        state.over_cap_flag = true;
                        (ReasonCode::TimeAdvancedOverCap, Some(v))
                    } else {
                        (ReasonCode::TimeAdvanced, Some(v))
                    }
                }
                Err(_) => (ReasonCode::TimeAdvanced, None),
            };
            make_record(state, true, reason, pol_ver, before_filled, before_reserved, before_flag, None)
        }
    }
}
