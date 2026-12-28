use super::types::{ItemMemoryState, SkillChannel, UserEngineParams, SECONDS_PER_DAY};

/// Official FSRS-6 default 21-parameter weights (open-spaced-repetition, Ye et al.,
/// benchmarked on ~1B human review logs).
pub const FSRS6_WEIGHTS: [f64; 21] = [
    0.212,  // w0:  S0(Again)
    1.2931, // w1:  S0(Hard)
    2.3065, // w2:  S0(Good)
    8.2956, // w3:  S0(Easy)
    6.4133, // w4:  D0 base
    0.8334, // w5:  D0 exponential slope
    3.0194, // w6:  Difficulty delta scale
    0.001,  // w7:  Mean reversion weight toward D0(4)
    1.8722, // w8:  Recall stability log-factor
    0.1666, // w9:  Recall stability power damping (-w9)
    0.796,  // w10: Recall retrievability gain
    1.4835, // w11: Post-lapse stability factor
    0.0614, // w12: Post-lapse difficulty power (-w12)
    0.2629, // w13: Post-lapse prior stability exponent
    1.6483, // w14: Post-lapse retrievability gain
    0.6014, // w15: Hard penalty multiplier
    1.8729, // w16: Easy bonus multiplier
    0.5425, // w17: Same-day stability exponential factor
    0.0912, // w18: Same-day grade offset
    0.0658, // w19: Same-day stability power damping (-w19)
    0.1542, // w20: Power-law forgetting curve decay exponent
];

/// Normalization factor `0.9^(-1 / w20) - 1` so that `R(t = S, S) == 0.90` exactly.
#[inline]
pub fn fsrs6_factor() -> f64 {
    0.9_f64.powf(-1.0 / FSRS6_WEIGHTS[20]) - 1.0
}

/// FSRS-6 power-law forgetting curve:
/// `R(t, S) = (1 + factor * decay_scale * t / S)^(-w20)`.
/// At `t == S` (with `decay_scale == 1.0`), `R == 0.90` identically.
pub fn retrievability(elapsed_days: f64, stability: f64, decay_scale: f64) -> f64 {
    if stability <= 0.0 {
        return 0.0;
    }
    let t = elapsed_days.max(0.0) * decay_scale.clamp(0.4, 2.5);
    let factor = fsrs6_factor();
    (1.0 + factor * (t / stability))
        .powf(-FSRS6_WEIGHTS[20])
        .clamp(0.0, 1.0)
}

/// Exact inverse of the FSRS-6 forgetting curve: days until `R` falls to `desired_retention`.
pub fn next_interval_days(stability: f64, desired_retention: f64, decay_scale: f64) -> f64 {
    let r = desired_retention.clamp(0.50, 0.99);
    let factor = fsrs6_factor();
    let d_scale = decay_scale.clamp(0.4, 2.5);
    (stability.max(0.1) / (factor * d_scale)) * (r.powf(-1.0 / FSRS6_WEIGHTS[20]) - 1.0)
}

pub fn elapsed_days_between(prev_ts: i64, now_ts: i64) -> f64 {
    ((now_ts - prev_ts).max(0) as f64) / SECONDS_PER_DAY
}

/// FSRS-6 initial stability `S0(G) = w[G-1] * stability_scale`.
pub fn initial_stability(grade: u8, stability_scale: f64) -> f64 {
    let idx = (grade.clamp(1, 4) - 1) as usize;
    (FSRS6_WEIGHTS[idx] * stability_scale.clamp(0.4, 2.5)).max(0.15)
}

/// FSRS-6 initial difficulty `D0(G) = clamp(w4 - exp(w5 * (G - 1)) + 1, 1, 10)`.
pub fn initial_difficulty(grade: u8) -> f64 {
    let g = grade.clamp(1, 4) as f64;
    (FSRS6_WEIGHTS[4] - (FSRS6_WEIGHTS[5] * (g - 1.0)).exp() + 1.0).clamp(1.0, 10.0)
}

/// FSRS-6 difficulty update with linear damping near 10 and mean reversion toward `D0(4)`.
pub fn next_difficulty(prev_d: f64, grade: u8) -> f64 {
    let g = grade.clamp(1, 4) as f64;
    let delta_d = -FSRS6_WEIGHTS[6] * (g - 3.0);
    let damped = prev_d + delta_d * ((10.0 - prev_d) / 9.0);
    let d0_easy = initial_difficulty(4);
    (FSRS6_WEIGHTS[7] * d0_easy + (1.0 - FSRS6_WEIGHTS[7]) * damped).clamp(1.0, 10.0)
}

/// FSRS-6 spaced recall stability `S'_r(D, S, R, G)` for `G in {2, 3, 4}`.
pub fn next_recall_stability(
    difficulty: f64,
    stability: f64,
    r_before: f64,
    grade: u8,
    stability_scale: f64,
) -> f64 {
    let hard_penalty = if grade == 2 { FSRS6_WEIGHTS[15] } else { 1.0 };
    let easy_bonus = if grade == 4 { FSRS6_WEIGHTS[16] } else { 1.0 };
    let s = stability.max(0.15);
    let d = difficulty.clamp(1.0, 10.0);
    let r = r_before.clamp(0.0, 1.0);
    let inc = FSRS6_WEIGHTS[8].exp()
        * (11.0 - d)
        * s.powf(-FSRS6_WEIGHTS[9])
        * ((FSRS6_WEIGHTS[10] * (1.0 - r)).exp() - 1.0)
        * hard_penalty
        * easy_bonus
        * stability_scale.clamp(0.4, 2.5);
    (s * (1.0 + inc.max(0.0))).clamp(0.15, 3650.0)
}

/// FSRS-6 post-lapse stability `S'_f(D, S, R)` for `G == 1` (Again).
pub fn next_forget_stability(
    difficulty: f64,
    stability: f64,
    r_before: f64,
    stability_scale: f64,
) -> f64 {
    let s = stability.max(0.15);
    let d = difficulty.clamp(1.0, 10.0);
    let r = r_before.clamp(0.0, 1.0);
    let raw = FSRS6_WEIGHTS[11]
        * d.powf(-FSRS6_WEIGHTS[12])
        * ((s + 1.0).powf(FSRS6_WEIGHTS[13]) - 1.0)
        * (FSRS6_WEIGHTS[14] * (1.0 - r)).exp()
        * stability_scale.clamp(0.4, 2.5);
    raw.min(s).clamp(0.15, 3650.0)
}

/// FSRS-6 same-day stability formula:
/// `S'(S, G) = S * exp(w17 * (G - 3 + w18)) * S^(-w19)`
/// with harmonic damping on excess growth above 1.0 for repeated same-day cramming (`same_day_reps >= 2`).
pub fn next_same_day_stability(stability: f64, grade: u8, prev_same_day_reps: u32) -> f64 {
    let s = stability.max(0.15);
    let g = grade.clamp(1, 4) as f64;
    let raw_mult =
        (FSRS6_WEIGHTS[17] * (g - 3.0 + FSRS6_WEIGHTS[18])).exp() * s.powf(-FSRS6_WEIGHTS[19]);
    let mult = if grade >= 3 && prev_same_day_reps >= 2 && raw_mult > 1.0 {
        1.0 + (raw_mult - 1.0) / (prev_same_day_reps as f64)
    } else {
        raw_mult
    };
    let next = s * mult;
    let bounded = if grade >= 3 { next.max(s) } else { next };
    bounded.clamp(0.15, 3650.0)
}

/// Memory consolidation maturity in [0.30, 1.0] as a function of FSRS stability (days).
///
/// Captures the cognitive transition from fragile Day-1 declarative impression (`S ~ 2.3d` -> 0.46)
/// through intermediate spaced retention (`S ~ 12d` -> 0.72) to automatized long-term fluency
/// (`S >= 30d` -> 0.85..0.98).
#[inline]
pub fn consolidation_maturity(stability_days: f64) -> f64 {
    let s = stability_days.max(0.0);
    (0.25 + 0.75 * (s / (s + 5.0))).clamp(0.25, 1.0)
}

/// Consolidated fluent mastery credit combining instantaneous fluent recall `R^1.5`
/// with long-term memory consolidation maturity.
#[inline]
pub fn consolidated_mastery(retrievability_r: f64, stability_days: f64) -> f64 {
    let r = retrievability_r.clamp(0.0, 1.0);
    (r.powf(1.5) * consolidation_maturity(stability_days)).clamp(0.0, 1.0)
}

/// Convert normalized score [0.0, 1.0] into FSRS discrete grade 1..=4.
pub fn score_to_grade(score: f64) -> u8 {
    let s = score.clamp(0.0, 1.0);
    if s < 0.45 {
        1
    } else if s < 0.70 {
        2
    } else if s < 0.90 {
        3
    } else {
        4
    }
}

/// Smooth concave daily cognitive efficiency curve (replaces arbitrary 50-minute cliff).
///
/// Reflects sustained-attention & distributed multi-session research:
/// - 0..35 min/day: 100% efficiency
/// - 60 min/day: ~91%
/// - 90 min/day: ~78%
/// - 120 min/day: ~66% (genuine diminishing marginal return without collapsing to zero)
pub fn fatigue_efficiency(minutes_studied_today: f64) -> f64 {
    let excess = (minutes_studied_today - 35.0).max(0.0);
    if excess <= 0.0 {
        return 1.0;
    }
    (1.0 / (1.0 + (excess / 140.0).powf(1.35))).clamp(0.35, 1.0)
}

/// Smooth proactive/retroactive encoding interference factor when introducing
/// many brand-new items prior to overnight sleep-dependent consolidation.
///
/// - Up to 24 new item-channel encodings/day: ~1.0 (minimal interference)
/// - Beyond 24/day: smoothly tapers initial stability without an artificial hard brick wall.
pub fn daily_encoding_efficiency(new_items_today: usize) -> f64 {
    let excess = (new_items_today as f64 - 24.0).max(0.0);
    if excess <= 0.0 {
        return 1.0;
    }
    (1.0 / (1.0 + (excess / 45.0).powf(1.4))).clamp(0.45, 1.0)
}

/// Update (or create) FSRS-6 memory state after a review.
///
/// Returns `(next_state, delta_r30)` where `delta_r30` is the gain in 30-day
/// retrievability attributable to this review.
#[allow(clippy::too_many_arguments)]
pub fn apply_review(
    existing: Option<&ItemMemoryState>,
    item_id: &str,
    channel: SkillChannel,
    grade: u8,
    now_ts: i64,
    local_day: &str,
    params: &UserEngineParams,
    cognitive_eff: f64,
) -> (ItemMemoryState, f64) {
    apply_review_with_context(
        existing,
        None,
        item_id,
        channel,
        grade,
        now_ts,
        local_day,
        params,
        cognitive_eff,
        1.0,
    )
}

/// Full FSRS-6 update incorporating optional cross-modal receptive/productive scaffolding
/// (`other_channel_state`) and pre-sleep novel-encoding efficiency (`encoding_eff`).
#[allow(clippy::too_many_arguments)]
pub fn apply_review_with_context(
    existing: Option<&ItemMemoryState>,
    other_channel_state: Option<&ItemMemoryState>,
    item_id: &str,
    channel: SkillChannel,
    grade: u8,
    now_ts: i64,
    local_day: &str,
    params: &UserEngineParams,
    cognitive_eff: f64,
    encoding_eff: f64,
) -> (ItemMemoryState, f64) {
    apply_review_with_evidence(
        existing,
        other_channel_state,
        item_id,
        channel,
        grade,
        now_ts,
        local_day,
        params,
        cognitive_eff,
        encoding_eff,
        1.0,
    )
}

/// Full FSRS-6 update with per-item `evidence_weight` in `[0.2, 1.0]` for multi-item tasks
/// where a single task outcome provides shared/noisy evidence across multiple target items.
#[allow(clippy::too_many_arguments)]
pub fn apply_review_with_evidence(
    existing: Option<&ItemMemoryState>,
    other_channel_state: Option<&ItemMemoryState>,
    item_id: &str,
    channel: SkillChannel,
    grade: u8,
    now_ts: i64,
    local_day: &str,
    params: &UserEngineParams,
    cognitive_eff: f64,
    encoding_eff: f64,
    evidence_weight: f64,
) -> (ItemMemoryState, f64) {
    let g = grade.clamp(1, 4);
    let eff = cognitive_eff.clamp(0.35, 1.0);
    let enc = encoding_eff.clamp(0.45, 1.0);
    let ev_w = evidence_weight.clamp(0.20, 1.0);

    let Some(prev) = existing else {
        // Cross-modal scaffolding (Nation 2013; Webb 2008): knowing an item in the opposite
        // channel eases initial encoding and lowers initial difficulty.
        let other_r = other_channel_state.map_or(0.0, |ost| {
            let el = elapsed_days_between(ost.last_review_ts, now_ts);
            retrievability(el, ost.stability, params.decay_scale)
        });
        let scaffold_s_mult = match channel {
            SkillChannel::Speak => 1.0 + 0.35 * other_r,
            SkillChannel::Listen => 1.0 + 0.55 * other_r,
        };
        let scaffold_d_relief = match channel {
            SkillChannel::Speak => 0.75 * other_r,
            SkillChannel::Listen => 1.10 * other_r,
        };

        let s0 = initial_stability(g, params.stability_scale)
            * (0.75 + 0.25 * eff)
            * enc
            * scaffold_s_mult
            * (0.70 + 0.30 * ev_w);
        let d0 = (initial_difficulty(g) - scaffold_d_relief + 0.8 * (1.0 - enc)).clamp(1.0, 10.0);
        let state = ItemMemoryState {
            item_id: item_id.to_string(),
            channel,
            stability: s0.clamp(0.15, 3650.0),
            difficulty: d0,
            reps: 1,
            lapses: if g == 1 && ev_w >= 0.70 { 1 } else { 0 },
            last_review_ts: now_ts,
            last_review_day: local_day.to_string(),
            same_day_reps: 1,
            last_grade: g,
        };
        let r30_after = retrievability(30.0, state.stability, params.decay_scale);
        let m30_after = consolidated_mastery(r30_after, state.stability);
        return (state, m30_after);
    };

    let elapsed_days = elapsed_days_between(prev.last_review_ts, now_ts);
    let r_before = retrievability(elapsed_days, prev.stability, params.decay_scale);
    let r30_before = retrievability(elapsed_days + 30.0, prev.stability, params.decay_scale);
    let m30_before = consolidated_mastery(r30_before, prev.stability);

    let is_same_day = prev.last_review_day == local_day || elapsed_days < 0.25;
    let same_day_reps = if prev.last_review_day == local_day {
        prev.same_day_reps.saturating_add(1)
    } else {
        1
    };

    // Match official fsrs-rs: compute next stability from prior difficulty `prev.difficulty`.
    let raw_next_d = next_difficulty(prev.difficulty, g);
    let next_d = (prev.difficulty + (raw_next_d - prev.difficulty) * ev_w).clamp(1.0, 10.0);
    let target_s = if is_same_day {
        let base_s = next_same_day_stability(prev.stability, g, prev.same_day_reps.max(1));
        if g >= 3 {
            // Mild cognitive efficiency weighting on same-day growth only
            prev.stability + (base_s - prev.stability) * (0.75 + 0.25 * eff)
        } else {
            base_s
        }
    } else if g == 1 {
        next_forget_stability(
            prev.difficulty,
            prev.stability,
            r_before,
            params.stability_scale,
        )
    } else {
        let raw_s = next_recall_stability(
            prev.difficulty,
            prev.stability,
            r_before,
            g,
            params.stability_scale,
        );
        // Mild cognitive efficiency attenuation on incremental stability growth
        prev.stability + (raw_s - prev.stability) * (0.70 + 0.30 * eff)
    };
    let next_s = prev.stability + (target_s - prev.stability) * ev_w;

    let state = ItemMemoryState {
        item_id: item_id.to_string(),
        channel,
        stability: next_s.clamp(0.15, 3650.0),
        difficulty: next_d,
        reps: prev.reps.saturating_add(1),
        lapses: prev.lapses + if g == 1 && ev_w >= 0.70 { 1 } else { 0 },
        last_review_ts: now_ts,
        last_review_day: local_day.to_string(),
        same_day_reps,
        last_grade: g,
    };

    let r30_after = retrievability(30.0, state.stability, params.decay_scale);
    let m30_after = consolidated_mastery(r30_after, state.stability);
    let delta_m30 = (m30_after - m30_before).max(0.0);
    (state, delta_m30)
}

/// Asymmetric cross-modal reinforcement (DeKeyser Skill Acquisition / Webb 2008):
/// - Producing an item successfully in Speaking (`grade >= 3`) provides meaningful
///   phonological/semantic reinforcement to Listening recognition.
/// - Recognizing an item in Listening provides a smaller receptive-to-productive
///   consolidation bump only if the Speaking trace already exists.
///
/// Returns `Some(updated_other_state)` when cross-modal transfer occurs.
#[allow(clippy::too_many_arguments)]
pub fn cross_modal_reinforcement(
    source_channel: SkillChannel,
    source_grade: u8,
    existing_target: Option<&ItemMemoryState>,
    item_id: &str,
    now_ts: i64,
    local_day: &str,
    params: &UserEngineParams,
) -> Option<ItemMemoryState> {
    if source_grade < 3 {
        return None;
    }
    let target_channel = match source_channel {
        SkillChannel::Speak => SkillChannel::Listen,
        SkillChannel::Listen => SkillChannel::Speak,
    };

    match (source_channel, existing_target) {
        // Productive -> Receptive: creates lightweight initial familiarity trace if unseen
        (SkillChannel::Speak, None) => {
            let s0 = initial_stability(2, params.stability_scale) * 0.55;
            let d0 = (initial_difficulty(2) + 0.5).clamp(1.0, 10.0);
            Some(ItemMemoryState {
                item_id: item_id.to_string(),
                channel: target_channel,
                stability: s0.clamp(0.15, 3650.0),
                difficulty: d0,
                reps: 1,
                lapses: 0,
                last_review_ts: now_ts,
                last_review_day: local_day.to_string(),
                same_day_reps: 1,
                last_grade: 2,
            })
        }
        // Productive -> Receptive on existing trace (only if spaced >= 0.5 day)
        (SkillChannel::Speak, Some(prev)) => {
            let el = elapsed_days_between(prev.last_review_ts, now_ts);
            if el < 0.5 {
                return None;
            }
            let r_before = retrievability(el, prev.stability, params.decay_scale);
            let full_s = next_recall_stability(
                prev.difficulty,
                prev.stability,
                r_before,
                3,
                params.stability_scale,
            );
            let transferred_s = prev.stability + 0.28 * (full_s - prev.stability);
            Some(ItemMemoryState {
                stability: transferred_s.clamp(0.15, 3650.0),
                last_review_ts: now_ts,
                last_review_day: local_day.to_string(),
                same_day_reps: 1,
                ..prev.clone()
            })
        }
        // Receptive -> Productive: only gently stabilizes already-introduced Speaking traces
        (SkillChannel::Listen, Some(prev)) => {
            let el = elapsed_days_between(prev.last_review_ts, now_ts);
            if el < 1.0 {
                return None;
            }
            let r_before = retrievability(el, prev.stability, params.decay_scale);
            let full_s = next_recall_stability(
                prev.difficulty,
                prev.stability,
                r_before,
                3,
                params.stability_scale,
            );
            let transferred_s = prev.stability + 0.10 * (full_s - prev.stability);
            Some(ItemMemoryState {
                stability: transferred_s.clamp(0.15, 3650.0),
                last_review_ts: now_ts,
                last_review_day: local_day.to_string(),
                same_day_reps: 1,
                ..prev.clone()
            })
        }
        // Receptive alone does not claim productive mastery of an unpracticed spoken item
        (SkillChannel::Listen, None) => None,
    }
}

/// Online personal memory calibration via regularized Binary Cross-Entropy (Log-Loss)
/// MAP estimation (Newton-Raphson in logit-retention space).
///
/// Compares predicted `R` against observed recall (`1.0` if `grade >= 2` else `0.0`).
/// Returns `(new_stability_scale, new_decay_scale, brier_rmse)`.
pub fn calibrate_memory_params(
    observations: &[(f64, f64)], // (predicted_r, observed_pass_0_or_1)
    current_stability_scale: f64,
    current_decay_scale: f64,
) -> (f64, f64, Option<f64>) {
    if observations.len() < 15 {
        return (current_stability_scale, current_decay_scale, None);
    }

    // Use a bounded trailing window so pre-adaptation historical predictions age out
    // once parameters have adapted to the user's true retention rate.
    let window = &observations[observations.len().saturating_sub(120)..];
    let n = window.len() as f64;
    let mut sum_sq = 0.0;
    for &(pred_r, obs) in window {
        let p = pred_r.clamp(0.01, 0.99);
        let err = obs.clamp(0.0, 1.0) - p;
        sum_sq += err * err;
    }
    let rmse = (sum_sq / n).sqrt();

    // Regularized MAP logit shift `delta` minimizing:
    //   (1/N) * sum BCE(sigmoid(logit(p_i) + delta), y_i) + 0.5 * lambda * delta^2
    // Prior strength `lambda` shrinks gracefully as N grows from 15 -> 120+.
    let lambda = (18.0 / n).clamp(0.10, 1.5);
    let mut delta = 0.0_f64;
    for _ in 0..8 {
        let mut grad = lambda * delta;
        let mut hess = lambda;
        for &(pred_r, obs) in window {
            let p = pred_r.clamp(0.01, 0.99);
            let logit_p = (p / (1.0 - p)).ln();
            let q = 1.0 / (1.0 + (-(logit_p + delta)).exp());
            grad += (q - obs.clamp(0.0, 1.0)) / n;
            hess += (q * (1.0 - q)).max(1e-4) / n;
        }
        let step = (grad / hess).clamp(-0.5, 0.5);
        delta = (delta - step).clamp(-1.2, 1.2);
        if step.abs() < 1e-5 {
            break;
        }
    }

    let confidence = ((n - 15.0) / 105.0).clamp(0.15, 1.0);
    // Multiplicative residual update relative to current active scales (fixed point at delta == 0)
    let target_stab = (current_stability_scale * (0.45 * delta).exp()).clamp(0.65, 1.60);
    let target_decay = (current_decay_scale * (-0.35 * delta).exp()).clamp(0.65, 1.45);

    let blend = 0.40 * confidence;
    let new_stab =
        (current_stability_scale * (1.0 - blend) + target_stab * blend).clamp(0.65, 1.60);
    let new_decay = (current_decay_scale * (1.0 - blend) + target_decay * blend).clamp(0.65, 1.45);

    (new_stab, new_decay, Some(rmse))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retrievability_matches_fsrs6_90_at_stability() {
        let r = retrievability(10.0, 10.0, 1.0);
        assert!((r - 0.90).abs() < 1e-6, "Expected 0.90 at t=S, got {r}");
        assert!((retrievability(0.0, 10.0, 1.0) - 1.0).abs() < 1e-9);
        assert!(retrievability(60.0, 10.0, 1.0) < r);

        let inv = next_interval_days(10.0, 0.90, 1.0);
        assert!(
            (inv - 10.0).abs() < 1e-6,
            "Expected inverse interval 10.0, got {inv}"
        );
    }

    #[test]
    fn spacing_effect_beats_same_day_cramming() {
        let params = UserEngineParams::default();
        let day1 = "2026-12-01";
        let t0 = 1_700_000_000;

        let (s1, _) = apply_review(None, "w1", SkillChannel::Listen, 3, t0, day1, &params, 1.0);

        // Cramming 5 times on same day
        let mut crammed = s1.clone();
        for i in 1..=5 {
            let (next, _) = apply_review(
                Some(&crammed),
                "w1",
                SkillChannel::Listen,
                3,
                t0 + i * 600,
                day1,
                &params,
                1.0,
            );
            crammed = next;
        }

        // One spaced review 3 days later
        let (spaced, _) = apply_review(
            Some(&s1),
            "w1",
            SkillChannel::Listen,
            3,
            t0 + 3 * 86_400,
            "2026-12-04",
            &params,
            1.0,
        );

        assert!(
            spaced.stability > crammed.stability * 2.0,
            "FSRS-6 spaced stability ({}) should far exceed same-day cramming ({})",
            spaced.stability,
            crammed.stability
        );
    }

    #[test]
    fn lapse_drops_stability_and_increases_difficulty() {
        let params = UserEngineParams::default();
        let t0 = 1_700_000_000;
        let (s1, _) = apply_review(
            None,
            "w1",
            SkillChannel::Speak,
            3,
            t0,
            "2026-12-01",
            &params,
            1.0,
        );
        let (s2, _) = apply_review(
            Some(&s1),
            "w1",
            SkillChannel::Speak,
            4,
            t0 + 3 * 86_400,
            "2026-12-04",
            &params,
            1.0,
        );
        let (lapsed, _) = apply_review(
            Some(&s2),
            "w1",
            SkillChannel::Speak,
            1,
            t0 + 18 * 86_400,
            "2026-12-22",
            &params,
            1.0,
        );

        assert!(lapsed.stability < s2.stability * 0.5);
        assert!(lapsed.difficulty > s2.difficulty);
        assert_eq!(lapsed.lapses, 1);
    }

    #[test]
    fn calibration_nudges_parameters_toward_observed_retention() {
        let obs: Vec<(f64, f64)> = (0..60).map(|_| (0.70, 1.0)).collect();
        let (stab, decay, rmse) = calibrate_memory_params(&obs, 1.0, 1.0);
        assert!(rmse.is_some());
        assert!(stab > 1.0);
        assert!(decay < 1.0);

        // Once calibrated, well-matched predictions must NOT pull scales back toward 1.0
        let matched: Vec<(f64, f64)> = (0..40)
            .flat_map(|_| {
                [
                    (0.80, 1.0),
                    (0.80, 1.0),
                    (0.80, 1.0),
                    (0.80, 1.0),
                    (0.80, 0.0),
                ]
            })
            .collect();
        let (stab2, decay2, _) = calibrate_memory_params(&matched, 1.35, 0.80);
        assert!(
            (stab2 - 1.35).abs() < 0.02,
            "Matched predictions should keep stability_scale near 1.35, got {stab2}"
        );
        assert!(
            (decay2 - 0.80).abs() < 0.02,
            "Matched predictions should keep decay_scale near 0.80, got {decay2}"
        );
    }

    #[test]
    fn same_day_formula_puts_power_outside_exp() {
        let s = 4.0;
        let expected = s
            * (FSRS6_WEIGHTS[17] * (4.0 - 3.0 + FSRS6_WEIGHTS[18])).exp()
            * s.powf(-FSRS6_WEIGHTS[19]);
        let actual = next_same_day_stability(s, 4, 1);
        assert!(
            (actual - expected.max(s)).abs() < 1e-9,
            "Expected {expected}, got {actual}"
        );
    }

    #[test]
    fn cross_modal_speak_reinforces_listen() {
        let params = UserEngineParams::default();
        let t0 = 1_700_000_000;
        let transferred = cross_modal_reinforcement(
            SkillChannel::Speak,
            3,
            None,
            "es-hola",
            t0,
            "2026-12-01",
            &params,
        );
        assert!(transferred.is_some());
        assert_eq!(transferred.unwrap().channel, SkillChannel::Listen);

        let no_reverse = cross_modal_reinforcement(
            SkillChannel::Listen,
            3,
            None,
            "es-hola",
            t0,
            "2026-12-01",
            &params,
        );
        assert!(no_reverse.is_none());
    }
}
