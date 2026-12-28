use std::collections::HashMap;

use super::fsrs::{apply_review, elapsed_days_between, fatigue_efficiency, retrievability};
use super::scheduler::{daily_new_item_budget, DUE_RETRIEVABILITY_THRESHOLD};
use super::types::{
    EngineItem, ItemMemoryState, SaturationLevel, SaturationStatus, SkillChannel, UserEngineParams,
};

/// Compute today's learning saturation status.
///
/// Saturation = today's realized effective gain / today's optimal daily gain ceiling G*.
/// - Large due backlog expands G*, making saturation lower at the start of the day ("越低表示越要学").
/// - Completing due reviews + optimal new items under the fatigue curve drives saturation to 100% ("今天够了").
/// - Continuing past 100% pushes ratio above 1.0 with diminishing marginal gain.
#[allow(clippy::too_many_arguments)]
pub fn compute_saturation(
    items: &[EngineItem],
    states: &HashMap<(String, SkillChannel), ItemMemoryState>,
    params: &UserEngineParams,
    realized_gain_today: f64,
    minutes_studied_today: f64,
    new_items_today: usize,
    local_day: &str,
    now_ts: i64,
) -> SaturationStatus {
    let mut due_gains = Vec::new();
    let mut new_gains = Vec::new();
    let mut due_backlog_count = 0usize;

    for item in items {
        let is_supplemental = item.weight <= 0.0;
        let w = if is_supplemental {
            0.65
        } else {
            item.weight.max(0.1)
        };
        for channel in [SkillChannel::Listen, SkillChannel::Speak] {
            if let Some(st) = states.get(&(item.id.clone(), channel)) {
                let elapsed = elapsed_days_between(st.last_review_ts, now_ts);
                let r_now = retrievability(elapsed, st.stability, params.decay_scale);
                if r_now < DUE_RETRIEVABILITY_THRESHOLD {
                    due_backlog_count += 1;
                    let (_, d30) = apply_review(
                        Some(st),
                        &item.id,
                        channel,
                        3,
                        now_ts,
                        local_day,
                        params,
                        1.0,
                    );
                    due_gains.push(d30 * w);
                }
            } else if !is_supplemental {
                let (_, d30) =
                    apply_review(None, &item.id, channel, 3, now_ts, local_day, params, 1.0);
                new_gains.push(d30 * w);
            }
        }
    }

    due_gains.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    new_gains.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));

    // Estimate remaining optimal gain within the user's daily study budget
    // and FSRS workload-balanced new-item budget.
    let eff = fatigue_efficiency(minutes_studied_today);
    let goal_mins = params.daily_goal_minutes.clamp(5, 120) as f64;
    let optimal_due_cap = due_gains
        .len()
        .min(((goal_mins * 2.25).round() as usize).clamp(35, 220));
    let remaining_due_gain: f64 = due_gains
        .into_iter()
        .take(optimal_due_cap)
        .enumerate()
        .map(|(idx, g)| g * (eff * (-0.010 * idx as f64).exp()).max(0.25))
        .sum();

    let new_slots =
        daily_new_item_budget(params.daily_goal_minutes).saturating_sub(new_items_today);
    let remaining_new_gain: f64 = new_gains
        .into_iter()
        .take(new_slots)
        .enumerate()
        .map(|(idx, g)| g * (eff * (-0.018 * idx as f64).exp()).max(0.25))
        .sum();

    // Smoothly taper remaining optimal gain as study minutes approach goal + 15 min buffer
    let taper_start = goal_mins * 0.85;
    let taper_end = goal_mins + 15.0;
    let time_remaining_factor = if minutes_studied_today <= taper_start {
        1.0
    } else {
        ((taper_end - minutes_studied_today) / (taper_end - taper_start)).clamp(0.0, 1.0)
    };

    let remaining_optimal = (remaining_due_gain + remaining_new_gain) * time_remaining_factor;
    let optimal_daily_gain = (realized_gain_today + remaining_optimal).max(0.5);

    let ratio = if optimal_daily_gain > 0.0 {
        (realized_gain_today / optimal_daily_gain).clamp(0.0, 1.5)
    } else {
        1.0
    };
    let percentage = (ratio * 100.0).round() as u32;

    let (level, button_label) = if ratio >= 1.0 {
        (
            SaturationLevel::Saturated,
            "今天够了 · 轻松巩固".to_string(),
        )
    } else if ratio >= 0.70 {
        (
            SaturationLevel::Optimal,
            format!("继续学习 · 饱和度 {percentage}%"),
        )
    } else {
        (
            SaturationLevel::Low,
            format!("开始学习 · 饱和度 {percentage}%"),
        )
    };

    SaturationStatus {
        ratio,
        percentage,
        level,
        button_label,
        realized_gain: realized_gain_today,
        optimal_daily_gain,
        remaining_optimal_gain: remaining_optimal,
        due_backlog_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::learning_engine::types::{CefrLevel, ItemKind};

    fn make_bank(n: usize) -> Vec<EngineItem> {
        (0..n)
            .map(|i| EngineItem {
                id: format!("w-{i}"),
                target_lang: "es".to_string(),
                kind: ItemKind::Vocab,
                cefr_level: CefrLevel::A1,
                key_text: format!("w-{i}"),
                display_text: format!("word {i}"),
                translation_zh: "词".to_string(),
                weight: 1.0,
            })
            .collect()
    }

    #[test]
    fn larger_due_backlog_lowers_initial_saturation_for_same_effort() {
        let items = make_bank(60);
        let params = UserEngineParams::default();
        let now = 1_700_000_000;

        // Case A: small backlog (0 due)
        let states_clean = HashMap::new();
        let sat_clean = compute_saturation(
            &items,
            &states_clean,
            &params,
            2.0,
            8.0,
            4,
            "2026-12-14",
            now,
        );

        // Case B: heavy overdue backlog (40 due)
        let mut states_backlog = HashMap::new();
        for i in 0..40 {
            let id = format!("w-{i}");
            states_backlog.insert(
                (id.clone(), SkillChannel::Listen),
                ItemMemoryState {
                    item_id: id,
                    channel: SkillChannel::Listen,
                    stability: 2.0,
                    difficulty: 5.0,
                    reps: 1,
                    lapses: 0,
                    last_review_ts: now - 6 * 86_400,
                    last_review_day: "2026-12-08".to_string(),
                    same_day_reps: 1,
                    last_grade: 3,
                },
            );
        }
        let sat_backlog = compute_saturation(
            &items,
            &states_backlog,
            &params,
            2.0,
            8.0,
            4,
            "2026-12-14",
            now,
        );

        assert!(
            sat_backlog.ratio < sat_clean.ratio,
            "Backlog saturation ({}) should be lower than clean ({})",
            sat_backlog.ratio,
            sat_clean.ratio
        );
        assert_eq!(sat_backlog.due_backlog_count, 40);
    }

    #[test]
    fn high_study_minutes_reaches_saturated_state() {
        let items = make_bank(20);
        let states = HashMap::new();
        let params = UserEngineParams::default();
        let sat = compute_saturation(
            &items,
            &states,
            &params,
            10.0,
            40.0,
            15,
            "2026-12-14",
            1_700_000_000,
        );
        assert_eq!(sat.level, SaturationLevel::Saturated);
        assert!(sat.percentage >= 100);
        assert!(sat.button_label.contains("今天够了"));
    }
}
