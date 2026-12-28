use std::collections::HashMap;

use super::fsrs::{consolidated_mastery, elapsed_days_between, retrievability};
use super::types::{
    AbilitySnapshot, CefrLevel, EngineItem, ItemMemoryState, SkillAbility, SkillChannel, TaskType,
    UserEngineParams, CEFR_ORDER, SECONDS_PER_DAY,
};

/// Weighted consolidated mastery threshold per CEFR band to complete that band.
/// Accounts for real-world SRS steady-state retrievability (~0.90-0.93) and
/// memory consolidation weighting so mastering ~85-90% of a CEFR syllabus completes the tier.
pub const LEVEL_MASTERY_THRESHOLD: f64 = 0.80;

/// Cognitive scaffolding / recency advantage during SRS-targeted daily practice
/// compared to cold un-scaffolded placement/probe items.
pub const PRACTICE_SCAFFOLD_LOGITS: f64 = 1.20;

/// Minimum IRT posterior uncertainty sigma permitted from daily correlated practice alone;
/// tighter confidence requires placement or unseen calibration probes.
pub const DAILY_PRACTICE_MIN_SIGMA: f64 = 0.45;

/// Dynamic State-Space IRT process variance added per practice/probe step so the
/// estimator never ossifies and continues tracking genuine skill growth over months.
const DYNAMIC_IRT_PRACTICE_PROCESS_VAR: f64 = 0.018;
const DYNAMIC_IRT_PROBE_PROCESS_VAR: f64 = 0.028;

/// Consolidated fluent mastery credit for a single item memory trace in [0.0, 1.0].
///
/// Combines:
/// 1. Instantaneous fluent recall `R^1.5` (automatic retrieval decays faster than passive recognition).
/// 2. Memory consolidation maturity `0.25 + 0.75 * S / (S + 5.0)` so fragile Day-1 short-term
///    impressions earn partial credit while multi-spaced long-term traces earn full credit.
#[inline]
pub fn item_mastery_credit(retrievability_r: f64, stability_days: f64) -> f64 {
    consolidated_mastery(retrievability_r, stability_days)
}

/// Procedural skill transfer factor (DeKeyser Skill Acquisition Theory) based on
/// the active task modalities available for a given channel.
///
/// - Interactive audio/speaking tasks yield full procedural transfer (1.0).
/// - Silent (flashcard-only) mode builds declarative vocabulary knowledge but transfers
///   only partially to real-time listening/speaking fluency.
/// - Quiet (no-mic) mode allows full listening practice but only partial receptive-to-productive
///   transfer for speaking.
pub fn procedural_transfer_factor(allowed: &[TaskType], channel: SkillChannel) -> f64 {
    if allowed.is_empty() {
        return 0.0;
    }
    let has_listen_interactive = allowed
        .iter()
        .any(|t| matches!(t, TaskType::ListeningComp | TaskType::Dictation));
    let has_speak_interactive = allowed
        .iter()
        .any(|t| matches!(t, TaskType::Shadowing | TaskType::SituationalQa));

    match channel {
        SkillChannel::Listen => {
            if has_listen_interactive {
                1.0
            } else {
                // Silent flashcard-only mode (no audio): builds written lexical familiarity
                // but transfers only modestly to real-time auditory speech decoding.
                0.36
            }
        }
        SkillChannel::Speak => {
            if has_speak_interactive {
                1.0
            } else if has_listen_interactive {
                // Quiet mode (audio listening/dictation, no mic): receptive phonology helps
                // but cannot substitute for active articulatory speech production.
                0.48
            } else {
                // Silent flashcard-only mode (no audio, no mic)
                0.26
            }
        }
    }
}

/// Compute weighted coverage per CEFR level in [0.0, 1.0] and continuous coverage level in [0.0, 6.0].
pub fn compute_coverage_level(
    items: &[EngineItem],
    states: &HashMap<(String, SkillChannel), ItemMemoryState>,
    channel: SkillChannel,
    now_ts: i64,
    decay_scale: f64,
) -> (f64, [f64; 6], usize) {
    let mut weight_sum = [0.0_f64; 6];
    let mut recalled_sum = [0.0_f64; 6];
    let mut observed_count = 0_usize;

    for item in items {
        if item.weight <= 0.0 {
            continue;
        }
        let idx = item.cefr_level.index();
        let w = item.weight.max(0.05);
        weight_sum[idx] += w;
        if let Some(st) = states.get(&(item.id.clone(), channel)) {
            observed_count += 1;
            let elapsed = elapsed_days_between(st.last_review_ts, now_ts);
            let r = retrievability(elapsed, st.stability, decay_scale);
            recalled_sum[idx] += w * item_mastery_credit(r, st.stability);
        }
    }

    let mut level_cov = [0.0_f64; 6];
    for idx in 0..6 {
        if weight_sum[idx] > 0.0 {
            level_cov[idx] = (recalled_sum[idx] / weight_sum[idx]).clamp(0.0, 1.0);
        }
    }

    // Continuous level with soft prerequisite gate so higher levels don't mask A1/A2 gaps
    let mut continuous = 0.0_f64;
    let mut prev_eff = 1.0_f64;
    for idx in 0..6 {
        if weight_sum[idx] == 0.0 {
            break;
        }
        let raw_progress = (level_cov[idx] / LEVEL_MASTERY_THRESHOLD).clamp(0.0, 1.0);
        let gate = if idx == 0 {
            1.0
        } else {
            0.15 + 0.85 * prev_eff
        };
        let eff = raw_progress * gate;
        continuous += eff;
        prev_eff = eff;
    }

    (continuous.clamp(0.0, 6.0), level_cov, observed_count)
}

/// Map IRT theta [-3.0, +3.0] to continuous CEFR level [0.0, 6.0].
pub fn theta_to_continuous(theta: f64) -> f64 {
    (theta + 3.0).clamp(0.0, 6.0)
}

/// Map continuous CEFR level [0.0, 6.0] to IRT theta [-3.0, +3.0].
pub fn continuous_to_theta(level: f64) -> f64 {
    level.clamp(0.0, 6.0) - 3.0
}

pub fn irt_success_prob(theta: f64, difficulty_b: f64) -> f64 {
    let diff = (theta - difficulty_b).clamp(-10.0, 10.0);
    1.0 / (1.0 + (-diff).exp())
}

/// Expected success probability on daily scaffolded practice (`is_probe == false`)
/// vs cold unseen probes / placement (`is_probe == true`).
pub fn irt_practice_prob(theta: f64, difficulty_b: f64, is_probe: bool) -> f64 {
    let eff_theta = if is_probe {
        theta
    } else {
        theta + PRACTICE_SCAFFOLD_LOGITS
    };
    irt_success_prob(eff_theta, difficulty_b)
}

/// Online Bayesian / Elo-IRT update for placement testing (static assessment session).
pub fn update_irt_theta(
    theta: f64,
    sigma: f64,
    difficulty_b: f64,
    outcome_score: f64,
    weight: f64,
) -> (f64, f64) {
    let y = outcome_score.clamp(0.0, 1.0);
    let w = weight.clamp(0.05, 1.5);
    let p = irt_success_prob(theta, difficulty_b);
    let fisher = (p * (1.0 - p)).max(0.02) * w;
    let prior_prec = 1.0 / (sigma.clamp(0.12, 2.0).powi(2));
    let post_var = 1.0 / (prior_prec + fisher);
    let next_sigma = post_var.sqrt().clamp(0.12, 2.0);
    let next_theta = (theta + post_var * w * (y - p)).clamp(-3.5, 3.5);
    (next_theta, next_sigma)
}

/// Dynamic State-Space IRT (Kalman / Glicko-style) update for a daily micro-task or probe.
///
/// Unlike static IRT (whose posterior variance collapses and freezes `theta`),
/// each learning/probe episode injects state-transition process variance `q_process`
/// before the Bayesian logistic measurement update, keeping the tracker responsive
/// to genuine skill acquisition over weeks and months.
pub fn update_irt_theta_for_task(
    theta: f64,
    sigma: f64,
    difficulty_b: f64,
    outcome_score: f64,
    weight: f64,
    is_probe: bool,
) -> (f64, f64) {
    let y = outcome_score.clamp(0.0, 1.0);
    let w = weight.clamp(0.02, 1.5);
    let p = irt_practice_prob(theta, difficulty_b, is_probe);
    let fisher = (p * (1.0 - p)).max(0.02) * w;
    let floor_sigma = if is_probe {
        0.20
    } else {
        DAILY_PRACTICE_MIN_SIGMA
    };

    // State-space prediction step: widen prior variance to reflect ongoing skill evolution
    let q_process = if is_probe {
        DYNAMIC_IRT_PROBE_PROCESS_VAR
    } else {
        DYNAMIC_IRT_PRACTICE_PROCESS_VAR * w.max(0.15)
    };
    let pred_var = (sigma.clamp(0.12, 2.0).powi(2) + q_process).min(4.0);
    let prior_prec = 1.0 / pred_var;

    // Measurement update step (Laplace / Kalman approximation)
    let post_var = 1.0 / (prior_prec + fisher);
    let raw_next_sigma = post_var.sqrt();
    let clamped_prev = sigma.clamp(0.12, 2.0);
    let next_sigma = if clamped_prev <= floor_sigma && !is_probe {
        // Keep tight placement/probe sigma from artificially widening on routine practice,
        // while still using `post_var` for responsive `theta` updates.
        clamped_prev
    } else {
        raw_next_sigma.max(floor_sigma)
    }
    .clamp(0.12, 2.0);

    let next_theta = (theta + post_var * w * (y - p)).clamp(-3.5, 3.5);
    (next_theta, next_sigma)
}

/// Canonical IRT information weight for a completed task outcome.
pub fn task_irt_weight(task_type: Option<TaskType>, is_probe: bool) -> f64 {
    if is_probe {
        0.65
    } else if task_type == Some(TaskType::Flashcard) {
        0.05
    } else {
        0.18
    }
}

/// Compute effective idle-decayed IRT theta and uncertainty when user hasn't trained channel k.
/// Short inactivity keeps theta almost flat; long inactivity gradually drifts theta toward
/// decayed memory coverage while widening uncertainty.
fn effective_irt_at_time(
    theta: f64,
    sigma: f64,
    coverage_level: f64,
    idle_days: f64,
) -> (f64, f64) {
    let d = idle_days.max(0.0);
    let effective_idle = (d - 3.0).max(0.0);
    let sigma_at_t = (sigma.powi(2) + 0.015 * effective_idle)
        .sqrt()
        .clamp(0.12, 2.0);
    let drift_alpha = 1.0 - (-effective_idle / 24.0).exp();
    let cov_theta = continuous_to_theta(coverage_level);
    let eff_theta = theta * (1.0 - 0.80 * drift_alpha) + cov_theta * (0.80 * drift_alpha);
    (eff_theta, sigma_at_t)
}

/// Shared precision-weighted Kalman fusion between FSRS curriculum coverage and
/// Dynamic State-Space IRT ability.
pub fn fuse_coverage_and_irt(
    cov_level: f64,
    observed_count: usize,
    total_items_len: usize,
    irt_level: f64,
    eff_irt_sigma: f64,
    placement_completed: bool,
) -> (f64, f64) {
    let total_items = total_items_len.max(1) as f64;
    let obs_denom = (total_items * 0.25).clamp(40.0, 500.0).min(total_items);
    let obs_ratio = (observed_count as f64 / obs_denom).clamp(0.0, 1.0);
    let cov_sigma = (1.10 - 0.85 * obs_ratio).clamp(0.22, 1.10);

    let w_cov = 1.0 / cov_sigma.powi(2);
    let w_irt = 1.0 / eff_irt_sigma.powi(2);
    let mut fused = (w_cov * cov_level + w_irt * irt_level) / (w_cov + w_irt);

    // Anti-gaming guard (high flashcard coverage, low verified IRT):
    // When verified interactive/probe IRT confidence is high (`eff_irt_sigma < 0.85`),
    // passive flashcard coverage alone cannot pull displayed skill far above verified IRT.
    if fused > irt_level + 0.40 && eff_irt_sigma < 0.85 {
        fused = irt_level + 0.40 + 0.25 * (fused - (irt_level + 0.40));
    }

    // Anti-narrow-practice guard (high practice IRT, tiny unplaced curriculum coverage):
    // Acing a handful of tasks without placement verification cannot extrapolate far
    // beyond actual acquired curriculum breadth.
    let allowance = if placement_completed {
        0.50
    } else {
        0.06 + 0.20 * obs_ratio
    };
    if fused > cov_level + allowance {
        let damp = if placement_completed { 0.35 } else { 0.18 };
        fused = cov_level + allowance + damp * (fused - (cov_level + allowance));
    }

    let fused_sigma = (1.0 / (w_cov + w_irt)).sqrt();
    (fused.clamp(0.0, 6.0), fused_sigma)
}

/// Compute fused skill ability for a single channel at `now_ts`.
pub fn compute_skill_ability(
    items: &[EngineItem],
    states: &HashMap<(String, SkillChannel), ItemMemoryState>,
    channel: SkillChannel,
    params: &UserEngineParams,
    now_ts: i64,
    last_channel_task_ts: Option<i64>,
) -> SkillAbility {
    let (cov_level, _, observed_count) =
        compute_coverage_level(items, states, channel, now_ts, params.decay_scale);

    let (raw_theta, raw_sigma) = match channel {
        SkillChannel::Listen => (params.listen_theta, params.listen_sigma),
        SkillChannel::Speak => (params.speak_theta, params.speak_sigma),
    };

    let last_ts = last_channel_task_ts.unwrap_or(params.updated_ts).max(0);
    let idle_days = if last_ts > 0 && now_ts > last_ts {
        (now_ts - last_ts) as f64 / SECONDS_PER_DAY
    } else {
        0.0
    };

    let (eff_theta, eff_irt_sigma) =
        effective_irt_at_time(raw_theta, raw_sigma, cov_level, idle_days);
    let irt_level = theta_to_continuous(eff_theta);

    let (fused, fused_sigma) = fuse_coverage_and_irt(
        cov_level,
        observed_count,
        items.len(),
        irt_level,
        eff_irt_sigma,
        params.placement_completed,
    );
    let display = CefrLevel::from_continuous(fused);

    SkillAbility {
        continuous_level: fused,
        cefr: display.cefr,
        progress_pct: display.progress_pct,
        coverage_level: cov_level,
        irt_level,
        uncertainty_sigma: fused_sigma,
        confidence_low: (fused - 1.28 * fused_sigma).clamp(0.0, 6.0),
        confidence_high: (fused + 1.28 * fused_sigma).clamp(0.0, 6.0),
    }
}

pub fn compute_ability_snapshot(
    items: &[EngineItem],
    states: &HashMap<(String, SkillChannel), ItemMemoryState>,
    params: &UserEngineParams,
    now_ts: i64,
    last_listen_ts: Option<i64>,
    last_speak_ts: Option<i64>,
) -> AbilitySnapshot {
    AbilitySnapshot {
        listen: compute_skill_ability(
            items,
            states,
            SkillChannel::Listen,
            params,
            now_ts,
            last_listen_ts,
        ),
        speak: compute_skill_ability(
            items,
            states,
            SkillChannel::Speak,
            params,
            now_ts,
            last_speak_ts,
        ),
    }
}

/// Average continuous CEFR score across Listen and Speak (helper for forecast/scheduler).
pub fn combined_cefr_index(snapshot: &AbilitySnapshot) -> f64 {
    0.5 * (snapshot.listen.continuous_level + snapshot.speak.continuous_level)
}

pub fn cefr_level_count_by_tier(items: &[EngineItem]) -> [usize; 6] {
    let mut counts = [0_usize; 6];
    for item in items {
        counts[item.cefr_level.index()] += 1;
    }
    let _ = CEFR_ORDER;
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::learning_engine::types::ItemKind;

    fn make_items(per_level: usize) -> Vec<EngineItem> {
        let mut out = Vec::new();
        for level in CEFR_ORDER.iter().take(3) {
            for i in 0..per_level {
                out.push(EngineItem {
                    id: format!("{}-{i}", level.as_str()),
                    target_lang: "es".to_string(),
                    kind: ItemKind::Vocab,
                    cefr_level: *level,
                    key_text: format!("w-{}-{i}", level.as_str()),
                    display_text: format!("word-{i}"),
                    translation_zh: "词".to_string(),
                    weight: 1.0,
                });
            }
        }
        out
    }

    #[test]
    fn mastery_of_a1_reaches_a2_zero_pct() {
        let items = make_items(10);
        let mut states = HashMap::new();
        let now = 1_700_000_000;
        // 9 of 10 A1 items consolidated (S=30d) and freshly recalled (R=1.0)
        for i in 0..9 {
            let id = format!("A1-{i}");
            states.insert(
                (id.clone(), SkillChannel::Listen),
                ItemMemoryState {
                    item_id: id,
                    channel: SkillChannel::Listen,
                    stability: 30.0,
                    difficulty: 5.0,
                    reps: 3,
                    lapses: 0,
                    last_review_ts: now,
                    last_review_day: "2026-12-01".to_string(),
                    same_day_reps: 1,
                    last_grade: 3,
                },
            );
        }
        let (cov, _, _) = compute_coverage_level(&items, &states, SkillChannel::Listen, now, 1.0);
        assert!((cov - 1.0).abs() < 1e-6, "Expected 1.0 (A2 0%), got {cov}");
        let disp = CefrLevel::from_continuous(cov);
        assert_eq!(disp.cefr, CefrLevel::A2);
        assert_eq!(disp.progress_pct, 0);
    }

    #[test]
    fn long_inactivity_decays_ability_slowly_then_faster() {
        let items = make_items(10);
        let mut states = HashMap::new();
        let t0 = 1_700_000_000;
        for i in 0..10 {
            let id = format!("A1-{i}");
            states.insert(
                (id.clone(), SkillChannel::Listen),
                ItemMemoryState {
                    item_id: id,
                    channel: SkillChannel::Listen,
                    stability: 12.0,
                    difficulty: 5.0,
                    reps: 3,
                    lapses: 0,
                    last_review_ts: t0,
                    last_review_day: "2026-12-01".to_string(),
                    same_day_reps: 1,
                    last_grade: 3,
                },
            );
        }
        let params = UserEngineParams {
            listen_theta: -2.0, // A2 0%
            listen_sigma: 0.4,
            updated_ts: t0,
            ..Default::default()
        };

        let day0 =
            compute_skill_ability(&items, &states, SkillChannel::Listen, &params, t0, Some(t0));
        let day2 = compute_skill_ability(
            &items,
            &states,
            SkillChannel::Listen,
            &params,
            t0 + 2 * 86_400,
            Some(t0),
        );
        let day45 = compute_skill_ability(
            &items,
            &states,
            SkillChannel::Listen,
            &params,
            t0 + 45 * 86_400,
            Some(t0),
        );

        assert!(day0.continuous_level - day2.continuous_level < 0.08);
        assert!(
            day45.continuous_level < day2.continuous_level - 0.15,
            "Expected day45 ({}) < day2 ({}) - 0.15",
            day45.continuous_level,
            day2.continuous_level
        );
    }

    #[test]
    fn flashcard_coverage_cannot_game_unverified_listening_irt() {
        let items = make_items(10);
        let mut states = HashMap::new();
        let now = 1_700_000_000;
        for level in [CefrLevel::A1, CefrLevel::A2] {
            for i in 0..10 {
                let id = format!("{}-{i}", level.as_str());
                states.insert(
                    (id.clone(), SkillChannel::Listen),
                    ItemMemoryState {
                        item_id: id,
                        channel: SkillChannel::Listen,
                        stability: 40.0,
                        difficulty: 4.0,
                        reps: 4,
                        lapses: 0,
                        last_review_ts: now,
                        last_review_day: "2026-12-01".to_string(),
                        same_day_reps: 1,
                        last_grade: 4,
                    },
                );
            }
        }
        let params = UserEngineParams {
            listen_theta: -2.6, // 0.4
            listen_sigma: 0.3,
            updated_ts: now,
            ..Default::default()
        };
        let ability = compute_skill_ability(
            &items,
            &states,
            SkillChannel::Listen,
            &params,
            now,
            Some(now),
        );
        assert!(
            ability.continuous_level < 1.25,
            "Anti-gaming should keep fused level near verified IRT, got {}",
            ability.continuous_level
        );
    }

    #[test]
    fn dynamic_irt_tracks_upward_skill_growth_even_with_low_initial_sigma() {
        let mut theta = -2.8;
        let mut sigma = 0.28; // Tight post-placement sigma
        for _ in 0..15 {
            // Learner now consistently passes A2-level cold probes (b = -1.8)
            let (nt, ns) = update_irt_theta_for_task(theta, sigma, -1.8, 0.95, 0.65, true);
            theta = nt;
            sigma = ns;
        }
        assert!(
            theta > -2.0,
            "Dynamic State-Space IRT should track upward growth past A2 (-2.0), got {theta}"
        );
    }
}
