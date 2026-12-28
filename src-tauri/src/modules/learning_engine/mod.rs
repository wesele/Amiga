#![allow(dead_code)] // P3/P4 Tauri commands will consume all public engine APIs

pub mod ability;
pub mod content;
pub mod forecast;
pub mod fsrs;
pub mod placement;
pub mod saturation;
pub mod scheduler;
pub mod seed;
pub mod speaking_eval;
pub mod storage;
pub mod types;

#[cfg(test)]
mod simulation_tests;

use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::modules::database::DatabasePool;

use std::collections::{HashMap, HashSet};

use ability::{compute_ability_snapshot, task_irt_weight, update_irt_theta_for_task};
use forecast::simulate_forecast;
use fsrs::{
    apply_review_with_evidence, calibrate_memory_params, cross_modal_reinforcement,
    daily_encoding_efficiency, fatigue_efficiency, retrievability, score_to_grade,
};
use saturation::compute_saturation;
use scheduler::{compute_decayed_skip_penalties, select_next_task, SchedulerContext};
use storage::{
    commit_task_completion_tx, load_daily_snapshots, load_events, load_item_states, load_items,
    load_or_init_params, load_task_bank, save_daily_snapshot,
};
use types::{
    AbilitySnapshot, DailySnapshot, EngineEvent, EventType, ForecastResult, ItemMemoryState,
    SaturationStatus, ScheduledTask, SkillChannel, TaskType,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineDashboard {
    pub abilities: AbilitySnapshot,
    pub saturation: SaturationStatus,
    pub history: Vec<DailySnapshot>,
    pub forecast: ForecastResult,
    pub placement_completed: bool,
    pub quiet_mode: bool,
    pub silent_mode: bool,
    pub daily_goal_minutes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskCompletionInput {
    pub session_id: String,
    pub task_id: String,
    pub task_type: TaskType,
    pub channel: SkillChannel,
    pub difficulty_b: f64,
    pub duration_sec: u32,
    pub score: f64,
    pub is_probe: bool,
    pub item_outcomes: Vec<ItemOutcomeInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemOutcomeInput {
    pub item_id: String,
    pub grade: Option<u8>,
    pub score: Option<f64>,
}

pub fn get_dashboard(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    history_days: u32,
    forecast_days: u32,
    custom_minutes: Option<u32>,
) -> Result<EngineDashboard, String> {
    let now_dt = Local::now();
    let now_ts = now_dt.timestamp();
    let today = now_dt.date_naive();
    let today_str = today.format("%Y-%m-%d").to_string();

    let items = load_items(db, target_lang)?;
    let states = load_item_states(db, user_id, target_lang)?;
    let task_bank = load_task_bank(db, target_lang)?;
    let params = load_or_init_params(db, user_id, target_lang)?;
    let events = load_events(db, user_id, target_lang)?;

    let (mins_today, gain_today, new_today, last_listen_ts, last_speak_ts) =
        summarize_today_from_events(&events, &today_str);

    let abilities = compute_ability_snapshot(
        &items,
        &states,
        &params,
        now_ts,
        last_listen_ts,
        last_speak_ts,
    );
    let saturation = compute_saturation(
        &items, &states, &params, gain_today, mins_today, new_today, &today_str, now_ts,
    );

    let today_snap = DailySnapshot {
        local_date: today_str.clone(),
        listen_level_val: abilities.listen.continuous_level,
        speak_level_val: abilities.speak.continuous_level,
        listen_sigma: abilities.listen.uncertainty_sigma,
        speak_sigma: abilities.speak.uncertainty_sigma,
        study_minutes: mins_today,
        effective_gain: gain_today,
        saturation_ratio: saturation.ratio,
    };
    save_daily_snapshot(db, user_id, target_lang, &today_snap)?;

    let history =
        load_daily_snapshots(db, user_id, target_lang, history_days.clamp(7, 90) as usize)?;
    let cust_mins = custom_minutes.unwrap_or(params.daily_goal_minutes);
    let forecast = simulate_forecast(
        &items,
        &states,
        &task_bank,
        &params,
        forecast_days,
        cust_mins,
        today,
        now_ts,
        last_listen_ts,
        last_speak_ts,
    );

    Ok(EngineDashboard {
        abilities,
        saturation,
        history,
        forecast,
        placement_completed: params.placement_completed,
        quiet_mode: params.quiet_mode,
        silent_mode: params.silent_mode,
        daily_goal_minutes: params.daily_goal_minutes,
    })
}

pub fn get_forecast_only(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    forecast_days: u32,
    custom_minutes: u32,
) -> Result<ForecastResult, String> {
    let now_dt = Local::now();
    let now_ts = now_dt.timestamp();
    let today: NaiveDate = now_dt.date_naive();
    let today_str = today.format("%Y-%m-%d").to_string();

    let items = load_items(db, target_lang)?;
    let states = load_item_states(db, user_id, target_lang)?;
    let task_bank = load_task_bank(db, target_lang)?;
    let params = load_or_init_params(db, user_id, target_lang)?;
    let events = load_events(db, user_id, target_lang)?;
    let (_, _, _, last_listen_ts, last_speak_ts) = summarize_today_from_events(&events, &today_str);

    Ok(simulate_forecast(
        &items,
        &states,
        &task_bank,
        &params,
        forecast_days,
        custom_minutes,
        today,
        now_ts,
        last_listen_ts,
        last_speak_ts,
    ))
}

pub fn next_task_for_user(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    recent_task_types: Vec<TaskType>,
) -> Result<Option<ScheduledTask>, String> {
    let now_dt = Local::now();
    let now_ts = now_dt.timestamp();
    let today_str = now_dt.date_naive().format("%Y-%m-%d").to_string();

    let items = load_items(db, target_lang)?;
    let states = load_item_states(db, user_id, target_lang)?;
    let task_bank = load_task_bank(db, target_lang)?;
    let params = load_or_init_params(db, user_id, target_lang)?;
    let events = load_events(db, user_id, target_lang)?;

    let (mins_today, gain_today, new_today, last_listen_ts, last_speak_ts) =
        summarize_today_from_events(&events, &today_str);
    let tasks_today = events
        .iter()
        .filter(|e| e.local_date == today_str && e.event_type == EventType::TaskOutcome)
        .count();
    let total_tasks = events
        .iter()
        .filter(|e| e.event_type == EventType::TaskOutcome)
        .count();

    let sat = compute_saturation(
        &items, &states, &params, gain_today, mins_today, new_today, &today_str, now_ts,
    );
    let (recent_item_ids, recent_task_ids) = recent_ids_from_events(&events, now_ts, &today_str);
    let skip_penalties = Some(compute_decayed_skip_penalties(&events, now_ts));

    let ctx = SchedulerContext {
        recent_task_types,
        minutes_studied_today: mins_today,
        new_items_today: new_today,
        tasks_completed_today: tasks_today,
        total_tasks_completed: Some(total_tasks),
        saturation_ratio: sat.ratio,
        last_listen_ts,
        last_speak_ts,
        local_day: today_str,
        recent_item_ids,
        recent_task_ids,
        allowed_override: None,
        skip_penalties,
    };

    Ok(select_next_task(
        &items, &states, &task_bank, &params, &ctx, now_ts,
    ))
}

pub fn submit_task_completion(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    input: TaskCompletionInput,
) -> Result<AbilitySnapshot, String> {
    let now_dt = Local::now();
    let now_ts = now_dt.timestamp();
    let today_str = now_dt.date_naive().format("%Y-%m-%d").to_string();

    let items = load_items(db, target_lang)?;
    let mut states = load_item_states(db, user_id, target_lang)?;
    let mut params = load_or_init_params(db, user_id, target_lang)?;
    let events = load_events(db, user_id, target_lang)?;
    let (mins_today, _, mut new_today, prev_last_listen_ts, prev_last_speak_ts) =
        summarize_today_from_events(&events, &today_str);
    let eff = fatigue_efficiency(mins_today);

    let item_weights: HashMap<&str, f64> = items
        .iter()
        .map(|it| {
            let w = if it.weight <= 0.0 {
                0.65
            } else {
                it.weight.max(0.1)
            };
            (it.id.as_str(), w)
        })
        .collect();

    // Only items with at least one prior real FSRS Review event have empirically verified
    // memory states; placement-seeded or vocab-bridged initial traces must not bias calibration.
    let mut reviewed_item_keys: HashSet<(String, SkillChannel)> = HashSet::new();
    let mut probe_obs: Vec<(f64, f64)> = Vec::new();
    for e in &events {
        if e.event_type == EventType::Review {
            if let (Some(ref id), Some(ch)) = (&e.item_id, e.channel) {
                reviewed_item_keys.insert((id.clone(), ch));
            }
            if let (Some(pr), Some(g)) = (e.predicted_r, e.grade) {
                probe_obs.push((pr, if g >= 2 { 1.0 } else { 0.0 }));
            }
        }
    }
    let prev_cal_obs_count = probe_obs.len();

    let outcome_count = input.item_outcomes.len().max(1);
    let item_evidence_weight = if input.task_type == TaskType::Flashcard || outcome_count <= 1 {
        1.0
    } else if input.task_type == TaskType::ListeningComp {
        (0.65 / (outcome_count as f64).sqrt()).clamp(0.30, 0.70)
    } else {
        (1.0 / (outcome_count as f64).sqrt()).clamp(0.45, 0.85)
    };

    let mut events_to_append: Vec<EngineEvent> = Vec::with_capacity(input.item_outcomes.len() + 1);
    let mut states_to_save: Vec<ItemMemoryState> =
        Vec::with_capacity(input.item_outcomes.len() * 2);

    for item_out in &input.item_outcomes {
        let grade = item_out
            .grade
            .unwrap_or_else(|| score_to_grade(item_out.score.unwrap_or(input.score)));
        let prev = states
            .get(&(item_out.item_id.clone(), input.channel))
            .cloned();
        let other_ch = match input.channel {
            SkillChannel::Listen => SkillChannel::Speak,
            SkillChannel::Speak => SkillChannel::Listen,
        };
        let other_prev = states.get(&(item_out.item_id.clone(), other_ch)).cloned();

        let has_real_history =
            reviewed_item_keys.contains(&(item_out.item_id.clone(), input.channel));
        let pred_r = prev.as_ref().and_then(|st| {
            let el = fsrs::elapsed_days_between(st.last_review_ts, now_ts);
            if has_real_history && el >= 0.5 && item_evidence_weight >= 0.85 {
                Some(retrievability(el, st.stability, params.decay_scale))
            } else {
                None
            }
        });
        if let Some(pr) = pred_r {
            probe_obs.push((pr, if grade >= 2 { 1.0 } else { 0.0 }));
        }

        if prev.is_none() {
            new_today += 1;
        }
        let enc_eff = daily_encoding_efficiency(new_today);
        let (next_st, delta_m30) = apply_review_with_evidence(
            prev.as_ref(),
            other_prev.as_ref(),
            &item_out.item_id,
            input.channel,
            grade,
            now_ts,
            &today_str,
            &params,
            eff,
            enc_eff,
            item_evidence_weight,
        );
        let item_w = item_weights
            .get(item_out.item_id.as_str())
            .copied()
            .unwrap_or(1.0);
        let weighted_delta_m30 = delta_m30 * item_w;

        let review_ev = EngineEvent {
            event_uuid: uuid::Uuid::new_v4().to_string(),
            user_id: user_id.to_string(),
            target_lang: target_lang.to_string(),
            event_ts: now_ts,
            local_date: today_str.clone(),
            event_type: EventType::Review,
            session_id: Some(input.session_id.clone()),
            task_type: Some(input.task_type),
            channel: Some(input.channel),
            item_id: Some(item_out.item_id.clone()),
            grade: Some(grade),
            score: item_out.score,
            difficulty_b: None,
            duration_sec: 0,
            is_probe: input.is_probe,
            predicted_r: pred_r,
            payload_json: serde_json::json!({ "delta_m30": weighted_delta_m30 }).to_string(),
        };
        events_to_append.push(review_ev);
        states_to_save.push(next_st.clone());
        states.insert((item_out.item_id.clone(), input.channel), next_st);

        // Asymmetric cross-modal reinforcement (Speak -> Listen strong, Listen -> Speak gentle)
        if item_evidence_weight >= 0.70 {
            if let Some(transferred) = cross_modal_reinforcement(
                input.channel,
                grade,
                other_prev.as_ref(),
                &item_out.item_id,
                now_ts,
                &today_str,
                &params,
            ) {
                states_to_save.push(transferred.clone());
                states.insert((item_out.item_id.clone(), other_ch), transferred);
            }
        }
    }

    let task_ev = EngineEvent {
        event_uuid: uuid::Uuid::new_v4().to_string(),
        user_id: user_id.to_string(),
        target_lang: target_lang.to_string(),
        event_ts: now_ts,
        local_date: today_str,
        event_type: EventType::TaskOutcome,
        session_id: Some(input.session_id),
        task_type: Some(input.task_type),
        channel: Some(input.channel),
        item_id: None,
        grade: None,
        score: Some(input.score.clamp(0.0, 1.0)),
        difficulty_b: Some(input.difficulty_b),
        duration_sec: input.duration_sec,
        is_probe: input.is_probe,
        predicted_r: None,
        payload_json: serde_json::json!({ "task_id": input.task_id }).to_string(),
    };
    events_to_append.push(task_ev);

    // Incremental IRT & parameter calibration update
    let irt_w = task_irt_weight(Some(input.task_type), input.is_probe);
    match input.channel {
        SkillChannel::Listen => {
            let (nt, ns) = update_irt_theta_for_task(
                params.listen_theta,
                params.listen_sigma,
                input.difficulty_b,
                input.score,
                irt_w * eff,
                input.is_probe,
            );
            params.listen_theta = nt;
            params.listen_sigma = ns;
        }
        SkillChannel::Speak => {
            let (nt, ns) = update_irt_theta_for_task(
                params.speak_theta,
                params.speak_sigma,
                input.difficulty_b,
                input.score,
                irt_w * eff,
                input.is_probe,
            );
            params.speak_theta = nt;
            params.speak_sigma = ns;
        }
    }
    if probe_obs.len() >= 15
        && probe_obs.len() > prev_cal_obs_count
        && (probe_obs.len() / 5 != prev_cal_obs_count / 5 || params.calibration_rmse.is_none())
    {
        let (ns, nd, rmse) =
            calibrate_memory_params(&probe_obs, params.stability_scale, params.decay_scale);
        params.stability_scale = ns;
        params.decay_scale = nd;
        params.calibration_rmse = rmse;
    }
    params.updated_ts = now_ts;
    commit_task_completion_tx(
        db,
        user_id,
        target_lang,
        &events_to_append,
        &states_to_save,
        &params,
    )?;

    let touched_ids: Vec<String> = input
        .item_outcomes
        .iter()
        .map(|o| o.item_id.clone())
        .collect();
    if let Err(e) = crate::modules::vocab_bridge::sync_engine_outcomes_to_vocab(
        db,
        user_id,
        target_lang,
        &touched_ids,
        true,
    ) {
        log::warn!("Engine -> vocab bridge failed: {}", e);
    }

    let (next_listen_ts, next_speak_ts) = match input.channel {
        SkillChannel::Listen => (Some(now_ts), prev_last_speak_ts),
        SkillChannel::Speak => (prev_last_listen_ts, Some(now_ts)),
    };
    Ok(compute_ability_snapshot(
        &items,
        &states,
        &params,
        now_ts,
        next_listen_ts,
        next_speak_ts,
    ))
}

fn summarize_today_from_events(
    events: &[EngineEvent],
    today_str: &str,
) -> (f64, f64, usize, Option<i64>, Option<i64>) {
    let mut mins_today = 0.0;
    let mut gain_today = 0.0;
    let mut seen_before_today = std::collections::HashSet::new();
    let mut new_today_set = std::collections::HashSet::new();
    let mut last_listen_ts = None;
    let mut last_speak_ts = None;

    for ev in events {
        if let Some(ch) = ev.channel {
            if ev.event_type == EventType::TaskOutcome || ev.event_type == EventType::Review {
                match ch {
                    SkillChannel::Listen => last_listen_ts = Some(ev.event_ts),
                    SkillChannel::Speak => last_speak_ts = Some(ev.event_ts),
                }
            }
        }
        if ev.local_date == today_str {
            mins_today += (ev.duration_sec as f64) / 60.0;
            if ev.event_type == EventType::Review {
                if let (Some(id), Some(ch)) = (&ev.item_id, ev.channel) {
                    if !seen_before_today.contains(&(id.clone(), ch)) {
                        new_today_set.insert((id.clone(), ch));
                    }
                    let delta_m30 = serde_json::from_str::<serde_json::Value>(&ev.payload_json)
                        .ok()
                        .and_then(|v| v.get("delta_m30").and_then(|x| x.as_f64()));
                    let unit_gain = delta_m30.unwrap_or_else(|| match ev.grade.unwrap_or(3) {
                        1 => 0.02,
                        2 => 0.12,
                        3 => 0.22,
                        _ => 0.28,
                    });
                    gain_today += unit_gain * fatigue_efficiency(mins_today);
                }
            }
        } else if ev.event_type == EventType::Review {
            if let (Some(id), Some(ch)) = (&ev.item_id, ev.channel) {
                seen_before_today.insert((id.clone(), ch));
            }
        }
    }

    (
        mins_today,
        gain_today,
        new_today_set.len(),
        last_listen_ts,
        last_speak_ts,
    )
}

/// Extract recently practiced item IDs (last 15 min) and recently completed/skipped task IDs
/// so the scheduler avoids serving the exact same task or vocabulary items back-to-back.
pub(crate) fn recent_ids_from_events(
    events: &[EngineEvent],
    now_ts: i64,
    today_str: &str,
) -> (
    std::collections::HashSet<String>,
    std::collections::HashSet<String>,
) {
    let mut recent_items = std::collections::HashSet::new();
    let mut recent_tasks = std::collections::HashSet::new();
    let item_cutoff = now_ts - 15 * 60;
    let task_cutoff = now_ts - 2 * 3600;

    for ev in events {
        if ev.event_type == EventType::Review && ev.event_ts >= item_cutoff {
            if let Some(ref id) = ev.item_id {
                recent_items.insert(id.clone());
            }
        }
        if ev.event_type == EventType::Skip && ev.local_date == today_str {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.payload_json) {
                if let Some(tid) = v.get("task_id").and_then(|x| x.as_str()) {
                    if !tid.is_empty() {
                        recent_tasks.insert(tid.to_string());
                    }
                }
            }
        } else if ev.event_type == EventType::TaskOutcome && ev.event_ts >= task_cutoff {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.payload_json) {
                if let Some(tid) = v.get("task_id").and_then(|x| x.as_str()) {
                    if !tid.is_empty() {
                        recent_tasks.insert(tid.to_string());
                    }
                }
            }
        }
    }

    (recent_items, recent_tasks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::learning_engine::seed::ensure_es_seed;
    use crate::modules::learning_engine::storage::{load_events, load_item_states};

    #[test]
    fn submit_task_records_delta_m30_and_attenuates_multi_item_listening_miss() {
        let db = DatabasePool::new_in_memory();
        ensure_es_seed(&db).unwrap();
        let items = load_items(&db, "es").unwrap();
        let two_ids: Vec<String> = items.iter().take(2).map(|i| i.id.clone()).collect();

        // First complete a flashcard on item[0] (single-item evidence, though initial exposure has no predicted_r)
        submit_task_completion(
            &db,
            "u-test",
            "es",
            TaskCompletionInput {
                session_id: "s1".to_string(),
                task_id: "t1".to_string(),
                task_type: TaskType::Flashcard,
                channel: SkillChannel::Listen,
                difficulty_b: -2.0,
                duration_sec: 30,
                score: 0.85,
                is_probe: false,
                item_outcomes: vec![ItemOutcomeInput {
                    item_id: two_ids[0].clone(),
                    grade: Some(3),
                    score: Some(0.85),
                }],
            },
        )
        .unwrap();

        // Now miss a 2-item ListeningComp: should NOT increment lapses on either item
        submit_task_completion(
            &db,
            "u-test",
            "es",
            TaskCompletionInput {
                session_id: "s1".to_string(),
                task_id: "t2".to_string(),
                task_type: TaskType::ListeningComp,
                channel: SkillChannel::Listen,
                difficulty_b: -1.8,
                duration_sec: 45,
                score: 0.0,
                is_probe: false,
                item_outcomes: two_ids
                    .iter()
                    .map(|id| ItemOutcomeInput {
                        item_id: id.clone(),
                        grade: Some(1),
                        score: Some(0.0),
                    })
                    .collect(),
            },
        )
        .unwrap();

        let states = load_item_states(&db, "u-test", "es").unwrap();
        assert_eq!(
            states[&(two_ids[0].clone(), SkillChannel::Listen)].lapses,
            0
        );

        let events = load_events(&db, "u-test", "es").unwrap();
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        let (_, gain, _, last_l, last_s) = summarize_today_from_events(&events, &today);
        assert!(gain > 0.0);
        assert!(last_l.is_some());
        assert!(last_s.is_none());
    }
}
