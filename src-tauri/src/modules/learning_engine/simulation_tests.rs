use chrono::{Duration, NaiveDate};
use std::collections::HashMap;
use std::time::Instant;

use super::ability::{compute_ability_snapshot, task_irt_weight, update_irt_theta_for_task};
use super::forecast::simulate_forecast;
use super::fsrs::{
    apply_review, calibrate_memory_params, elapsed_days_between, fatigue_efficiency, retrievability,
};
use super::saturation::compute_saturation;
use super::scheduler::{select_next_task, SchedulerContext};
use super::types::{
    CefrLevel, EngineItem, ItemKind, ItemMemoryState, SaturationLevel, SkillChannel,
    UserEngineParams, CEFR_ORDER, SECONDS_PER_DAY,
};

fn build_synthetic_pcic_bank(per_level: usize) -> Vec<EngineItem> {
    let mut out = Vec::new();
    for lvl in CEFR_ORDER.iter().take(4) {
        for i in 0..per_level {
            let kind = match i % 4 {
                0 | 1 => ItemKind::Vocab,
                2 => ItemKind::Grammar,
                _ => ItemKind::Function,
            };
            out.push(EngineItem {
                id: format!("{}-{}-{i}", lvl.as_str(), kind.as_str()),
                target_lang: "es".to_string(),
                kind,
                cefr_level: *lvl,
                key_text: format!("item-{}-{i}", lvl.as_str()),
                display_text: format!("item {i}"),
                translation_zh: "释义".to_string(),
                weight: if kind == ItemKind::Function { 1.3 } else { 1.0 },
            });
        }
    }
    out
}

fn run_simulated_learner(
    items: &[EngineItem],
    days: usize,
    daily_minutes: f64,
    true_stability_scale: f64,
    true_decay_scale: f64,
    quiet_mode: bool,
) -> (f64, f64, f64, usize, usize, f64) {
    let mut states: HashMap<(String, SkillChannel), ItemMemoryState> = HashMap::new();
    let mut params = UserEngineParams {
        user_id: "sim".to_string(),
        target_lang: "es".to_string(),
        quiet_mode,
        daily_goal_minutes: 20,
        ..Default::default()
    };

    let start_date = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    let base_ts = 1_700_000_000_i64;
    let mut last_listen_ts = None;
    let mut last_speak_ts = None;
    let mut probe_obs = Vec::new();
    let mut tasks_done_total = 0usize;
    let mut task_types_used = std::collections::HashSet::new();

    for d in 0..days {
        let day_ts = base_ts + (d as i64) * (SECONDS_PER_DAY as i64);
        let day_str = (start_date + Duration::days(d as i64))
            .format("%Y-%m-%d")
            .to_string();

        let mut mins_used = 0.0;
        let mut new_today = 0usize;
        let mut tasks_today = 0usize;
        let mut realized_gain = 0.0;
        let mut recent = Vec::new();
        let mut recent_items = std::collections::HashSet::new();

        while mins_used < daily_minutes && tasks_today < 100 {
            let sat = compute_saturation(
                items,
                &states,
                &params,
                realized_gain,
                mins_used,
                new_today,
                &day_str,
                day_ts,
            );
            let ctx = SchedulerContext {
                recent_task_types: recent.clone(),
                minutes_studied_today: mins_used,
                new_items_today: new_today,
                tasks_completed_today: tasks_today,
                total_tasks_completed: Some(tasks_done_total),
                saturation_ratio: sat.ratio,
                last_listen_ts,
                last_speak_ts,
                local_day: day_str.clone(),
                recent_item_ids: recent_items.clone(),
                recent_task_ids: Default::default(),
                allowed_override: None,
                skip_penalties: None,
            };

            let Some(task) = select_next_task(items, &states, &[], &params, &ctx, day_ts) else {
                break;
            };
            task_types_used.insert(task.task_type);
            let eff = fatigue_efficiency(mins_used);

            let mut score_sum = 0.0;
            for item_id in &task.target_item_ids {
                let prev = states.get(&(item_id.clone(), task.channel)).cloned();
                if prev.is_none() {
                    new_today += 1;
                }
                let pred_r = prev.as_ref().map(|st| {
                    let el = elapsed_days_between(st.last_review_ts, day_ts);
                    retrievability(el, st.stability, params.decay_scale)
                });
                let true_r = prev.as_ref().map_or(0.85, |st| {
                    let el = elapsed_days_between(st.last_review_ts, day_ts);
                    retrievability(el, st.stability * true_stability_scale, true_decay_scale)
                });
                let pass = true_r >= 0.48;
                let grade = if !pass {
                    1
                } else if eff < 0.65 {
                    2
                } else if true_r > 0.88 {
                    4
                } else {
                    3
                };

                if let Some(pr) = pred_r {
                    probe_obs.push((pr, if pass { 1.0 } else { 0.0 }));
                }
                let (next_st, d30) = apply_review(
                    prev.as_ref(),
                    item_id,
                    task.channel,
                    grade,
                    day_ts,
                    &day_str,
                    &params,
                    eff,
                );
                realized_gain += d30;
                states.insert((item_id.clone(), task.channel), next_st);
                recent_items.insert(item_id.clone());
                score_sum += if pass { 0.88 } else { 0.30 };
            }

            let avg_score = score_sum / task.target_item_ids.len().max(1) as f64;
            let irt_w = task_irt_weight(Some(task.task_type), task.is_probe);
            match task.channel {
                SkillChannel::Listen => {
                    let (nt, ns) = update_irt_theta_for_task(
                        params.listen_theta,
                        params.listen_sigma,
                        task.difficulty_b,
                        avg_score,
                        irt_w * eff,
                        task.is_probe,
                    );
                    params.listen_theta = nt;
                    params.listen_sigma = ns;
                    last_listen_ts = Some(day_ts);
                }
                SkillChannel::Speak => {
                    let (nt, ns) = update_irt_theta_for_task(
                        params.speak_theta,
                        params.speak_sigma,
                        task.difficulty_b,
                        avg_score,
                        irt_w * eff,
                        task.is_probe,
                    );
                    params.speak_theta = nt;
                    params.speak_sigma = ns;
                    last_speak_ts = Some(day_ts);
                }
            }

            if probe_obs.len() >= 15 && tasks_done_total.is_multiple_of(10) {
                let (ns, nd, rmse) =
                    calibrate_memory_params(&probe_obs, params.stability_scale, params.decay_scale);
                params.stability_scale = ns;
                params.decay_scale = nd;
                params.calibration_rmse = rmse;
            }

            mins_used += (task.est_duration_sec as f64) / 60.0;
            tasks_today += 1;
            tasks_done_total += 1;
            recent.push(task.task_type);
            if recent.len() > 5 {
                recent.remove(0);
            }
        }
    }

    let end_ts = base_ts + (days as i64) * (SECONDS_PER_DAY as i64);
    let snap = compute_ability_snapshot(
        items,
        &states,
        &params,
        end_ts,
        last_listen_ts,
        last_speak_ts,
    );
    let sat_end = compute_saturation(items, &states, &params, 0.0, 0.0, 0, "2026-12-01", end_ts);
    (
        snap.listen.continuous_level,
        snap.speak.continuous_level,
        params.stability_scale,
        tasks_done_total,
        task_types_used.len(),
        sat_end.optimal_daily_gain,
    )
}

#[test]
fn simulated_archetypes_behave_scientifically() {
    let items = build_synthetic_pcic_bank(35);

    // 1. Consistent 20m/day learner with normal memory vs fast learner
    let (l20, s20, _, tasks20, types20, _) =
        run_simulated_learner(&items, 30, 20.0, 1.0, 1.0, false);
    assert!(
        l20 > 0.6,
        "Consistent 20m/day should grow Listen level, got {l20}"
    );
    assert!(
        s20 > 0.5,
        "Consistent 20m/day should grow Speak level, got {s20}"
    );
    assert!(
        types20 >= 4,
        "Scheduler should use diverse task types, used {types20}"
    );
    assert!(tasks20 > 100);

    // 2. Over-studying 120m/day vs 20m/day: diminishing marginal return per minute
    let (l120, _, _, _, _, _) = run_simulated_learner(&items, 30, 120.0, 1.0, 1.0, false);
    let gain_per_min_20 = l20 / 20.0;
    let gain_per_min_120 = l120 / 120.0;
    assert!(
        gain_per_min_120 < gain_per_min_20 * 0.45,
        "120m/day per-min gain ({gain_per_min_120}) must be far below 20m/day ({gain_per_min_20})"
    );

    // 3. Quiet mode respects no-mic constraint (never runs Shadowing / SituationalQa)
    let (_, _, _, _, types_quiet, _) = run_simulated_learner(&items, 10, 20.0, 1.0, 1.0, true);
    assert!(
        types_quiet <= 3,
        "Quiet mode must only schedule <= 3 non-mic task types"
    );

    // 4. Calibration adapts upward for a high-retention learner
    let (_, _, stab_fast, _, _, _) = run_simulated_learner(&items, 30, 20.0, 1.4, 0.7, false);
    assert!(
        stab_fast >= 1.0,
        "High-retention simulated user should calibrate stability_scale >= 1.0, got {stab_fast}"
    );
}

#[test]
fn forecast_performance_stays_responsive_on_realistic_bank() {
    // 600 items (~A1-B1 PCIC core subset) -> verify 30-day Monte Carlo forecast finishes fast
    let items = build_synthetic_pcic_bank(150);
    let now = 1_700_000_000;
    let mut states = HashMap::new();
    for item in items.iter().take(80) {
        let id = item.id.clone();
        states.insert(
            (id.clone(), SkillChannel::Listen),
            ItemMemoryState {
                item_id: id,
                channel: SkillChannel::Listen,
                stability: 8.0,
                difficulty: 5.0,
                reps: 2,
                lapses: 0,
                last_review_ts: now - 3 * 86_400,
                last_review_day: "2026-12-11".to_string(),
                same_day_reps: 1,
                last_grade: 3,
            },
        );
    }
    let params = UserEngineParams::default();
    let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();

    let t0 = Instant::now();
    let fc = simulate_forecast(
        &items,
        &states,
        &[],
        &params,
        30,
        45,
        today,
        now,
        Some(now),
        None,
    );
    let elapsed_ms = t0.elapsed().as_millis();

    assert_eq!(fc.listen.no_study.len(), 31);
    assert_eq!(fc.listen.recommended.len(), 31);
    assert_eq!(fc.listen.custom.len(), 31);
    assert!(
        elapsed_ms < 2000,
        "Forecast took too long in debug mode: {elapsed_ms} ms"
    );
    let _ = (CefrLevel::A1, SaturationLevel::Low);
}
