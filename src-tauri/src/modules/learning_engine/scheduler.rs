use std::collections::{HashMap, HashSet};

use super::ability::{
    compute_ability_snapshot, continuous_to_theta, irt_practice_prob, irt_success_prob,
};
use super::fsrs::{apply_review, elapsed_days_between, fatigue_efficiency, retrievability};
use super::types::{
    CefrLevel, EngineEvent, EngineItem, EventType, ItemMemoryState, ScheduledTask, SelectionReason,
    SkillChannel, TaskBankEntry, TaskType, UserEngineParams, SECONDS_PER_DAY,
};

pub const DAILY_NEW_ITEM_SOFT_CAP: usize = 16;
pub const DUE_RETRIEVABILITY_THRESHOLD: f64 = 0.88;
pub const TARGET_SUCCESS_PROB: f64 = 0.85;

/// FSRS-grounded sustainable daily new item-channel budget derived from daily study minutes.
///
/// Reflects the concave trade-off between daily time budget, FSRS-6 review debt
/// (~5–7 interactive touches per item over 90 days at R* = 0.88), and pre-sleep encoding load:
/// - 20 min/day -> 12 item-channel introductions (~6/channel)
/// - 60 min/day -> 28 item-channel introductions (~14/channel)
/// - 120 min/day -> 48 item-channel introductions (~24/channel)
pub fn daily_new_item_budget(daily_minutes: u32) -> usize {
    let mins = (daily_minutes.clamp(5, 180)) as f64;
    (12.0 * (mins / 20.0).powf(0.78)).round().clamp(4.0, 64.0) as usize
}

type ScoredItemCandidates = Vec<(String, f64, bool, CefrLevel)>;

#[derive(Debug, Clone, Default)]
pub struct SchedulerContext {
    pub recent_task_types: Vec<TaskType>,
    pub minutes_studied_today: f64,
    pub new_items_today: usize,
    pub tasks_completed_today: usize,
    pub total_tasks_completed: Option<usize>,
    pub saturation_ratio: f64,
    pub last_listen_ts: Option<i64>,
    pub last_speak_ts: Option<i64>,
    pub local_day: String,
    pub recent_item_ids: HashSet<String>,
    pub recent_task_ids: HashSet<String>,
    pub allowed_override: Option<Vec<TaskType>>,
    pub skip_penalties: Option<HashMap<String, f64>>,
}

/// Compute time-decayed skip penalties from `EventType::Skip` events (7-day half-life).
/// Dynamic (`dyn-*`, `probe-*`) task IDs are never penalized across sessions/days.
pub fn compute_decayed_skip_penalties(events: &[EngineEvent], now_ts: i64) -> HashMap<String, f64> {
    let mut map: HashMap<String, f64> = HashMap::new();
    for ev in events {
        if ev.event_type != EventType::Skip {
            continue;
        }
        let age_days = ((now_ts - ev.event_ts).max(0) as f64) / SECONDS_PER_DAY;
        let decay = 0.5_f64.powf(age_days / 7.0);
        if decay < 0.01 {
            continue;
        }
        if let Some(tt) = ev.task_type {
            let entry = map.entry(tt.as_str().to_string()).or_insert(0.0);
            *entry = (*entry + 0.35 * decay).min(2.0);
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.payload_json) {
            if let Some(tid) = v.get("task_id").and_then(|x| x.as_str()) {
                let trimmed = tid.trim();
                if !trimmed.is_empty()
                    && !trimmed.starts_with("dyn-")
                    && !trimmed.starts_with("probe-")
                {
                    let id_entry = map.entry(trimmed.to_string()).or_insert(0.0);
                    *id_entry = (*id_entry + 2.0 * decay).min(4.0);
                }
            }
        }
    }
    map
}

pub fn is_task_allowed(task_type: TaskType, quiet_mode: bool, silent_mode: bool) -> bool {
    if quiet_mode && task_type.requires_microphone() {
        return false;
    }
    if silent_mode && task_type != TaskType::Flashcard {
        return false;
    }
    true
}

pub fn allowed_task_types(quiet_mode: bool, silent_mode: bool) -> Vec<TaskType> {
    TaskType::ALL
        .iter()
        .copied()
        .filter(|t| is_task_allowed(*t, quiet_mode, silent_mode))
        .collect()
}

fn channel_for_task(task_type: TaskType, listen_level: f64, speak_level: f64) -> SkillChannel {
    match task_type {
        TaskType::Flashcard => {
            // Flashcards can exercise either listening recognition or spoken recall;
            // bias toward whichever channel is slightly behind.
            if speak_level + 0.15 < listen_level {
                SkillChannel::Speak
            } else {
                SkillChannel::Listen
            }
        }
        other => other.default_channel(),
    }
}

fn reason_text_for(
    reason: SelectionReason,
    task_type: TaskType,
    channel: SkillChannel,
    item_count: usize,
    cefr: CefrLevel,
) -> String {
    let ch_name = match channel {
        SkillChannel::Listen => "听力",
        SkillChannel::Speak => "口语",
    };
    let task_name = match task_type {
        TaskType::Flashcard => "词汇闪卡",
        TaskType::ListeningComp => "听力理解",
        TaskType::Dictation => "听写训练",
        TaskType::Shadowing => "影子跟读",
        TaskType::SituationalQa => "情景问答",
    };
    match reason {
        SelectionReason::DueRescue => format!(
            "这 {item_count} 个核心项目已接近遗忘临界点，用{task_name}及时抢救可显著拉长记忆周期"
        ),
        SelectionReason::WeakChannelCatchup => format!(
            "你当前的{ch_name}能力相对滞后，安排一组 {level} {task_name}追平短板",
            level = cefr.as_str()
        ),
        SelectionReason::NewFrontier => format!(
            "当前复习压力较小，引入 {item_count} 个 {level} 新项目推进{ch_name}边界",
            level = cefr.as_str()
        ),
        SelectionReason::CalibrationProbe => {
            format!(
                "校准探针：抽测 {level} {task_name}以检验真实保持率并收窄预测区间",
                level = cefr.as_str()
            )
        }
        SelectionReason::SaturatedLightConsolidation => {
            format!("今日已达最优学习饱和度，推荐一组轻松的{task_name}做低负荷巩固")
        }
    }
}

fn score_items_for_channel(
    items: &[EngineItem],
    states: &HashMap<(String, SkillChannel), ItemMemoryState>,
    channel: SkillChannel,
    params: &UserEngineParams,
    ctx: &SchedulerContext,
    now_ts: i64,
    eff: f64,
) -> (ScoredItemCandidates, ScoredItemCandidates) {
    let mut due_candidates = Vec::new();
    let mut new_candidates = Vec::new();

    for item in items {
        if ctx.recent_item_ids.contains(&item.id) {
            continue;
        }
        let is_supplemental = item.weight <= 0.0;
        if is_supplemental && item.translation_zh.trim().is_empty() {
            continue;
        }
        let w = if is_supplemental {
            0.85
        } else {
            item.weight.max(0.1)
        };
        if let Some(st) = states.get(&(item.id.clone(), channel)) {
            let elapsed = elapsed_days_between(st.last_review_ts, now_ts);
            let r_now = retrievability(elapsed, st.stability, params.decay_scale);
            // Skip items reviewed very recently on the same day unless very low stability
            if st.last_review_day == ctx.local_day && r_now > 0.90 {
                continue;
            }
            if r_now < DUE_RETRIEVABILITY_THRESHOLD {
                let (_, delta_r30) = apply_review(
                    Some(st),
                    &item.id,
                    channel,
                    3,
                    now_ts,
                    &ctx.local_day,
                    params,
                    eff,
                );
                let urgency = (1.0 - r_now) * 3.2 + 0.9;
                due_candidates.push((
                    item.id.clone(),
                    delta_r30 * w * urgency,
                    false,
                    item.cefr_level,
                ));
            }
        } else {
            let new_w = if is_supplemental { 0.50 } else { w };
            let (_, delta_r30) = apply_review(
                None,
                &item.id,
                channel,
                3,
                now_ts,
                &ctx.local_day,
                params,
                eff,
            );
            new_candidates.push((item.id.clone(), delta_r30 * new_w, true, item.cefr_level));
        }
    }

    due_candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    new_candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    (due_candidates, new_candidates)
}

/// Select the next optimal micro-task deterministically.
/// Evaluates both `task_bank` candidates (if present) and dynamic micro-task bundles
/// built from `items`.
pub fn select_next_task(
    items: &[EngineItem],
    states: &HashMap<(String, SkillChannel), ItemMemoryState>,
    task_bank: &[TaskBankEntry],
    params: &UserEngineParams,
    ctx: &SchedulerContext,
    now_ts: i64,
) -> Option<ScheduledTask> {
    let mut allowed = allowed_task_types(params.quiet_mode, params.silent_mode);
    if let Some(ref ov) = ctx.allowed_override {
        allowed.retain(|t| ov.contains(t));
    }
    if allowed.is_empty() || items.is_empty() {
        return None;
    }

    let abilities = compute_ability_snapshot(
        items,
        states,
        params,
        now_ts,
        ctx.last_listen_ts,
        ctx.last_speak_ts,
    );
    let listen_lvl = abilities.listen.continuous_level;
    let speak_lvl = abilities.speak.continuous_level;
    let eff = fatigue_efficiency(ctx.minutes_studied_today);
    let is_saturated = ctx.saturation_ratio >= 1.0;

    // Calibration probe injection (~10% cadence across sessions, starting on task #5 so single 5-task rounds hit it)
    let probe_counter = ctx
        .total_tasks_completed
        .unwrap_or(ctx.tasks_completed_today);
    let is_probe_turn = !is_saturated && probe_counter > 0 && probe_counter % 10 == 4;
    if is_probe_turn {
        if let Some(probe) = build_probe_task(
            items,
            states,
            task_bank,
            &allowed,
            params,
            ctx,
            now_ts,
            (listen_lvl, speak_lvl),
        ) {
            return Some(probe);
        }
    }

    let (due_listen, new_listen) = score_items_for_channel(
        items,
        states,
        SkillChannel::Listen,
        params,
        ctx,
        now_ts,
        eff,
    );
    let (due_speak, new_speak) =
        score_items_for_channel(items, states, SkillChannel::Speak, params, ctx, now_ts, eff);

    let new_cap = daily_new_item_budget(params.daily_goal_minutes);
    let new_budget_left = new_cap.saturating_sub(ctx.new_items_today);
    let new_cap_mult = if new_budget_left == 0 {
        0.10
    } else if new_budget_left <= 3 {
        0.55
    } else {
        1.0
    };

    let target_prob = if is_saturated || eff < 0.75 {
        0.90
    } else {
        TARGET_SUCCESS_PROB
    };

    let mut best: Option<ScheduledTask> = None;
    let mut best_score = f64::NEG_INFINITY;

    // 1. Score curated task_bank entries when available
    let item_map: HashMap<&str, &EngineItem> = items.iter().map(|i| (i.id.as_str(), i)).collect();
    for entry in task_bank {
        if !allowed.contains(&entry.task_type) || ctx.recent_task_ids.contains(&entry.id) {
            continue;
        }
        if entry.task_type == TaskType::Flashcard
            && entry.target_item_ids.iter().any(|id| {
                item_map
                    .get(id.as_str())
                    .is_some_and(|it| it.kind != super::types::ItemKind::Vocab)
            })
        {
            continue;
        }
        let ch = entry.channel;
        let theta = match ch {
            SkillChannel::Listen => params.listen_theta,
            SkillChannel::Speak => params.speak_theta,
        };
        let p_succ = irt_practice_prob(theta, entry.difficulty_b, false);
        let diff_match = (-6.0 * (p_succ - target_prob).powi(2)).exp();

        let mut raw_gain = 0.0;
        let mut due_hits = 0usize;
        let mut new_hits = 0usize;
        for id in &entry.target_item_ids {
            if let Some(item) = item_map.get(id.as_str()) {
                let w = item.weight.max(0.1);
                if let Some(st) = states.get(&(id.clone(), ch)) {
                    let elapsed = elapsed_days_between(st.last_review_ts, now_ts);
                    let r_now = retrievability(elapsed, st.stability, params.decay_scale);
                    if r_now < DUE_RETRIEVABILITY_THRESHOLD {
                        due_hits += 1;
                    }
                    let (_, d30) =
                        apply_review(Some(st), id, ch, 3, now_ts, &ctx.local_day, params, eff);
                    raw_gain += d30 * w * (1.0 + (1.0 - r_now));
                } else {
                    new_hits += 1;
                    let (_, d30) =
                        apply_review(None, id, ch, 3, now_ts, &ctx.local_day, params, eff);
                    raw_gain += d30 * w * new_cap_mult;
                }
            }
        }
        if raw_gain <= 0.0 {
            continue;
        }

        let channel_boost = channel_balance_boost(ch, listen_lvl, speak_lvl);
        let alt_mult = alternation_multiplier(entry.task_type, &ctx.recent_task_types);
        let skip_pen = skip_penalty_multiplier(params, ctx, entry.task_type, &entry.id);
        let sat_mult = if is_saturated {
            if entry.task_type == TaskType::Flashcard {
                1.3
            } else {
                0.45
            }
        } else {
            1.0
        };

        let mins = (entry.est_duration_sec.max(15) as f64) / 60.0;
        let utility =
            (raw_gain * channel_boost * diff_match * alt_mult * skip_pen * sat_mult) / mins;

        if utility > best_score {
            best_score = utility;
            let reason = classify_reason(
                is_saturated,
                due_hits > 0,
                new_hits > 0,
                ch,
                listen_lvl,
                speak_lvl,
            );
            best = Some(ScheduledTask {
                task_id: entry.id.clone(),
                task_type: entry.task_type,
                channel: ch,
                cefr_level: entry.cefr_level,
                difficulty_b: entry.difficulty_b,
                est_duration_sec: entry.est_duration_sec,
                target_item_ids: entry.target_item_ids.clone(),
                is_probe: false,
                utility_per_min: utility,
                expected_success_prob: p_succ,
                reason,
                reason_text: reason_text_for(
                    reason,
                    entry.task_type,
                    ch,
                    entry.target_item_ids.len().max(1),
                    entry.cefr_level,
                ),
            });
        }
    }

    // 2. Score dynamic micro-task bundles constructed from items (ensures coverage across all TaskTypes)
    for task_type in &allowed {
        let channels_to_try: &[SkillChannel] = match task_type {
            TaskType::Flashcard => &[SkillChannel::Listen, SkillChannel::Speak],
            other => match other.default_channel() {
                SkillChannel::Listen => &[SkillChannel::Listen],
                SkillChannel::Speak => &[SkillChannel::Speak],
            },
        };
        for &ch in channels_to_try {
            let (due_list, new_list) = match ch {
                SkillChannel::Listen => (&due_listen, &new_listen),
                SkillChannel::Speak => (&due_speak, &new_speak),
            };
            let (theta, user_lvl) = match ch {
                SkillChannel::Listen => (params.listen_theta, listen_lvl),
                SkillChannel::Speak => (params.speak_theta, speak_lvl),
            };

            let bundle_size = match task_type {
                TaskType::Flashcard => 4,
                TaskType::Dictation => 2,
                TaskType::Shadowing => 2,
                TaskType::ListeningComp | TaskType::SituationalQa => 3,
            };

            // Pick closest difficulty frontier items (prioritize due first, then new near user's CEFR).
            // Flashcards only target concrete vocabulary items so grammar/function/phonetic rules
            // are never read aloud as words or turned into awkward multiple-choice cards.
            let vocab_only = *task_type == TaskType::Flashcard;
            let is_eligible = |id: &str| {
                !vocab_only
                    || item_map
                        .get(id)
                        .is_some_and(|it| it.kind == super::types::ItemKind::Vocab)
            };

            let mut chosen_ids = Vec::new();
            let mut raw_gain = 0.0;
            let mut has_due = false;
            let mut has_new = false;
            let mut level_acc = 0.0;

            for (id, g, _, lvl) in due_list
                .iter()
                .filter(|(id, _, _, _)| is_eligible(id))
                .take(bundle_size)
            {
                chosen_ids.push(id.clone());
                raw_gain += g;
                has_due = true;
                level_acc += lvl.index() as f64;
            }
            if chosen_ids.len() < bundle_size {
                let need = bundle_size - chosen_ids.len();
                // Prefer new items at or slightly above current level
                let mut frontier: Vec<&(String, f64, bool, CefrLevel)> = new_list
                    .iter()
                    .filter(|(id, _, _, _)| is_eligible(id))
                    .collect();
                frontier.sort_by(|a, b| {
                    let da = ((a.3.index() as f64) - user_lvl).abs();
                    let db = ((b.3.index() as f64) - user_lvl).abs();
                    da.partial_cmp(&db)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
                });
                for (id, g, _, lvl) in frontier.into_iter().take(need) {
                    chosen_ids.push(id.clone());
                    raw_gain += g * new_cap_mult;
                    has_new = true;
                    level_acc += lvl.index() as f64;
                }
            }

            if chosen_ids.is_empty() || raw_gain <= 0.0 {
                continue;
            }

            let avg_lvl_idx = (level_acc / chosen_ids.len() as f64)
                .round()
                .clamp(0.0, 5.0) as usize;
            let cefr = super::types::CEFR_ORDER[avg_lvl_idx];
            // Intrinsic item-anchored difficulty derived strictly from target CEFR & task complexity
            let type_offset = match task_type {
                TaskType::Flashcard => -0.25,
                TaskType::ListeningComp | TaskType::Dictation => 0.0,
                TaskType::Shadowing => 0.10,
                TaskType::SituationalQa => 0.25,
            };
            let diff_b = (continuous_to_theta(level_acc / chosen_ids.len() as f64 + 0.45)
                + type_offset)
                .clamp(-3.0, 3.0);
            let p_succ = irt_practice_prob(theta, diff_b, false);
            let diff_match = (-6.0 * (p_succ - target_prob).powi(2)).exp();

            let due_priority_boost = if has_due { 2.2 } else { 1.0 };
            let channel_boost = channel_balance_boost(ch, listen_lvl, speak_lvl);
            let alt_mult = alternation_multiplier(*task_type, &ctx.recent_task_types);
            let task_id = format!("dyn-{}-{}", task_type.as_str(), ctx.tasks_completed_today);
            let skip_pen = skip_penalty_multiplier(params, ctx, *task_type, &task_id);
            let sat_mult = if is_saturated {
                if *task_type == TaskType::Flashcard {
                    1.35
                } else {
                    0.45
                }
            } else {
                1.0
            };

            let est_sec = task_type.default_duration_sec();
            let mins = (est_sec as f64) / 60.0;
            // Integrative comprehension/production tasks transfer more deeply to real listening/speaking
            // than isolated flashcards, balancing raw items-per-minute.
            let pedagogical_depth = match task_type {
                TaskType::Flashcard => 0.45,
                TaskType::ListeningComp => 1.05,
                TaskType::Dictation => 1.15,
                TaskType::Shadowing => 1.05,
                TaskType::SituationalQa => 1.25,
            };
            let utility = (raw_gain
                * pedagogical_depth
                * due_priority_boost
                * channel_boost
                * diff_match
                * alt_mult
                * skip_pen
                * sat_mult)
                / mins;

            if utility > best_score {
                best_score = utility;
                let reason =
                    classify_reason(is_saturated, has_due, has_new, ch, listen_lvl, speak_lvl);
                let n_items = chosen_ids.len();
                best = Some(ScheduledTask {
                    task_id,
                    task_type: *task_type,
                    channel: ch,
                    cefr_level: cefr,
                    difficulty_b: diff_b,
                    est_duration_sec: est_sec,
                    target_item_ids: chosen_ids,
                    is_probe: false,
                    utility_per_min: utility,
                    expected_success_prob: p_succ,
                    reason,
                    reason_text: reason_text_for(reason, *task_type, ch, n_items, cefr),
                });
            }
        }
    }

    best
}

#[allow(clippy::too_many_arguments)]
fn build_probe_task(
    items: &[EngineItem],
    states: &HashMap<(String, SkillChannel), ItemMemoryState>,
    task_bank: &[TaskBankEntry],
    allowed: &[TaskType],
    params: &UserEngineParams,
    ctx: &SchedulerContext,
    now_ts: i64,
    (listen_lvl, speak_lvl): (f64, f64),
) -> Option<ScheduledTask> {
    // Pick a non-flashcard task if available, else Flashcard
    let task_type = allowed
        .iter()
        .copied()
        .find(|t| *t != TaskType::Flashcard && ctx.recent_task_types.last() != Some(t))
        .or_else(|| allowed.first().copied())?;
    let ch = channel_for_task(task_type, listen_lvl, speak_lvl);
    let theta = match ch {
        SkillChannel::Listen => params.listen_theta,
        SkillChannel::Speak => params.speak_theta,
    };

    let target_cefr_idx = (theta + 3.0 + 0.5).round().clamp(0.0, 5.0) as usize;
    let item_map: HashMap<&str, &EngineItem> = items.iter().map(|i| (i.id.as_str(), i)).collect();

    // Prefer cold unseen items near `theta + 0.5` so probes measure un-scaffolded transfer,
    // avoiding non-vocab items for Flashcard probes.
    let is_eligible = |it: &EngineItem| {
        task_type != TaskType::Flashcard || it.kind == super::types::ItemKind::Vocab
    };
    let mut unseen_candidates: Vec<&EngineItem> = items
        .iter()
        .filter(|it| {
            is_eligible(it)
                && !ctx.recent_item_ids.contains(&it.id)
                && !states.contains_key(&(it.id.clone(), ch))
                && (it.weight > 0.0 || !it.translation_zh.trim().is_empty())
        })
        .collect();
    unseen_candidates.sort_by(|a, b| {
        let da = (a.cefr_level.index() as i32 - target_cefr_idx as i32).abs();
        let db = (b.cefr_level.index() as i32 - target_cefr_idx as i32).abs();
        da.cmp(&db).then_with(|| {
            b.weight
                .partial_cmp(&a.weight)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });

    let mut probe_ids: Vec<String> = unseen_candidates
        .iter()
        .filter(|it| (it.cefr_level.index() as i32 - target_cefr_idx as i32).abs() <= 1)
        .take(2)
        .map(|it| it.id.clone())
        .collect();

    // Fallback: border-retention items [0.40, 0.88] within 1 CEFR tier of target frontier
    if probe_ids.is_empty() {
        let mut retention_candidates: Vec<(&EngineItem, i32, f64)> = items
            .iter()
            .filter_map(|item| {
                if !is_eligible(item) || ctx.recent_item_ids.contains(&item.id) {
                    return None;
                }
                let st = states.get(&(item.id.clone(), ch))?;
                let r = retrievability(
                    elapsed_days_between(st.last_review_ts, now_ts),
                    st.stability,
                    params.decay_scale,
                );
                if (0.40..=0.88).contains(&r) {
                    let tier_dist = (item.cefr_level.index() as i32 - target_cefr_idx as i32).abs();
                    Some((item, tier_dist, (r - 0.65).abs()))
                } else {
                    None
                }
            })
            .collect();
        retention_candidates.sort_by(|a, b| {
            a.1.cmp(&b.1)
                .then_with(|| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
        });
        probe_ids = retention_candidates
            .iter()
            .filter(|(_, d, _)| *d <= 1)
            .take(2)
            .map(|(it, _, _)| it.id.clone())
            .collect();
        if probe_ids.is_empty() {
            probe_ids = unseen_candidates
                .iter()
                .take(2)
                .map(|it| it.id.clone())
                .collect();
        }
        if probe_ids.is_empty() {
            probe_ids = retention_candidates
                .into_iter()
                .take(2)
                .map(|(it, _, _)| it.id.clone())
                .collect();
        }
    }

    if probe_ids.is_empty() {
        // Fallback to matching task_bank entry with its intrinsic calibrated difficulty_b
        if let Some(entry) = task_bank
            .iter()
            .filter(|e| allowed.contains(&e.task_type) && !ctx.recent_task_ids.contains(&e.id))
            .min_by(|a, b| {
                (a.difficulty_b - (theta + 0.4))
                    .abs()
                    .partial_cmp(&(b.difficulty_b - (theta + 0.4)).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        {
            return Some(ScheduledTask {
                task_id: format!("probe-{}", entry.id),
                task_type: entry.task_type,
                channel: entry.channel,
                cefr_level: entry.cefr_level,
                difficulty_b: entry.difficulty_b,
                est_duration_sec: entry.est_duration_sec,
                target_item_ids: entry.target_item_ids.clone(),
                is_probe: true,
                utility_per_min: 0.5,
                expected_success_prob: irt_success_prob(theta, entry.difficulty_b),
                reason: SelectionReason::CalibrationProbe,
                reason_text: reason_text_for(
                    SelectionReason::CalibrationProbe,
                    entry.task_type,
                    entry.channel,
                    entry.target_item_ids.len().max(1),
                    entry.cefr_level,
                ),
            });
        }
        return None;
    }

    // Derive CEFR level & intrinsic IRT difficulty strictly from the selected probe items
    let avg_lvl = probe_ids
        .iter()
        .filter_map(|id| {
            item_map
                .get(id.as_str())
                .map(|it| it.cefr_level.index() as f64)
        })
        .sum::<f64>()
        / (probe_ids.len().max(1) as f64);
    let cefr = super::types::CEFR_ORDER[avg_lvl.round().clamp(0.0, 5.0) as usize];
    let type_offset = match task_type {
        TaskType::Flashcard => -0.25,
        TaskType::ListeningComp | TaskType::Dictation => 0.0,
        TaskType::Shadowing => 0.10,
        TaskType::SituationalQa => 0.25,
    };
    let diff_b = (continuous_to_theta(avg_lvl + 0.45) + type_offset).clamp(-3.0, 3.0);
    let p_succ = irt_success_prob(theta, diff_b);
    let count = probe_ids.len();
    Some(ScheduledTask {
        task_id: format!("probe-{}-{}", task_type.as_str(), ctx.tasks_completed_today),
        task_type,
        channel: ch,
        cefr_level: cefr,
        difficulty_b: diff_b,
        est_duration_sec: task_type.default_duration_sec(),
        target_item_ids: probe_ids,
        is_probe: true,
        utility_per_min: 0.5,
        expected_success_prob: p_succ,
        reason: SelectionReason::CalibrationProbe,
        reason_text: reason_text_for(
            SelectionReason::CalibrationProbe,
            task_type,
            ch,
            count,
            cefr,
        ),
    })
}

fn channel_balance_boost(ch: SkillChannel, listen_lvl: f64, speak_lvl: f64) -> f64 {
    let gap = match ch {
        SkillChannel::Listen => (speak_lvl - listen_lvl).max(0.0),
        SkillChannel::Speak => (listen_lvl - speak_lvl).max(0.0),
    };
    1.0 + 0.65 * gap.min(1.5)
}

fn alternation_multiplier(candidate: TaskType, recent: &[TaskType]) -> f64 {
    let tail: &[TaskType] = if recent.len() > 4 {
        &recent[recent.len() - 4..]
    } else {
        recent
    };
    let count = tail.iter().filter(|&&t| t == candidate).count();
    if recent.last() == Some(&candidate) {
        if count >= 2 {
            0.18
        } else {
            0.40
        }
    } else if count >= 2 {
        0.55
    } else if count == 1 {
        0.80
    } else {
        1.15
    }
}

fn skip_penalty_multiplier(
    params: &UserEngineParams,
    ctx: &SchedulerContext,
    task_type: TaskType,
    task_id: &str,
) -> f64 {
    let map = ctx
        .skip_penalties
        .as_ref()
        .unwrap_or(&params.task_skip_penalty);
    let p_type = map.get(task_type.as_str()).copied().unwrap_or(0.0);
    let p_id = if task_id.starts_with("dyn-") || task_id.starts_with("probe-") {
        0.0
    } else {
        map.get(task_id).copied().unwrap_or(0.0)
    };
    (-(p_type + p_id)).exp().clamp(0.1, 1.0)
}

fn classify_reason(
    is_saturated: bool,
    has_due: bool,
    _has_new: bool,
    channel: SkillChannel,
    listen_lvl: f64,
    speak_lvl: f64,
) -> SelectionReason {
    if is_saturated {
        SelectionReason::SaturatedLightConsolidation
    } else if has_due {
        SelectionReason::DueRescue
    } else if (channel == SkillChannel::Speak && speak_lvl + 0.2 < listen_lvl)
        || (channel == SkillChannel::Listen && listen_lvl + 0.2 < speak_lvl)
    {
        SelectionReason::WeakChannelCatchup
    } else {
        SelectionReason::NewFrontier
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::learning_engine::types::{ItemKind, CEFR_ORDER};

    fn sample_items() -> Vec<EngineItem> {
        let mut out = Vec::new();
        for level in CEFR_ORDER.iter().take(2) {
            for i in 0..8 {
                out.push(EngineItem {
                    id: format!("{}-{i}", level.as_str()),
                    target_lang: "es".to_string(),
                    kind: ItemKind::Vocab,
                    cefr_level: *level,
                    key_text: format!("k-{}-{i}", level.as_str()),
                    display_text: format!("d-{i}"),
                    translation_zh: "义".to_string(),
                    weight: 1.0,
                });
            }
        }
        out
    }

    #[test]
    fn quiet_and_silent_modes_restrict_task_types() {
        let items = sample_items();
        let states = HashMap::new();
        let params_quiet = UserEngineParams {
            quiet_mode: true,
            ..Default::default()
        };
        let ctx = SchedulerContext {
            local_day: "2026-12-14".to_string(),
            ..Default::default()
        };
        let t = select_next_task(&items, &states, &[], &params_quiet, &ctx, 1_700_000_000)
            .expect("should pick a non-mic task");
        assert!(!t.task_type.requires_microphone());

        let params_silent = UserEngineParams {
            silent_mode: true,
            ..Default::default()
        };
        let t2 = select_next_task(&items, &states, &[], &params_silent, &ctx, 1_700_000_000)
            .expect("should fall back to flashcard");
        assert_eq!(t2.task_type, TaskType::Flashcard);
    }

    #[test]
    fn scheduler_alternates_tasks_and_prioritizes_due_items() {
        let items = sample_items();
        let mut states = HashMap::new();
        let now = 1_700_000_000;
        // Put 4 A1 items near forgetting
        for i in 0..4 {
            let id = format!("A1-{i}");
            states.insert(
                (id.clone(), SkillChannel::Listen),
                ItemMemoryState {
                    item_id: id,
                    channel: SkillChannel::Listen,
                    stability: 2.0,
                    difficulty: 5.0,
                    reps: 1,
                    lapses: 0,
                    last_review_ts: now - 5 * 86_400,
                    last_review_day: "2026-12-09".to_string(),
                    same_day_reps: 1,
                    last_grade: 3,
                },
            );
        }
        let params = UserEngineParams::default();
        let ctx = SchedulerContext {
            local_day: "2026-12-14".to_string(),
            ..Default::default()
        };
        let t1 = select_next_task(&items, &states, &[], &params, &ctx, now).unwrap();
        assert_eq!(t1.reason, SelectionReason::DueRescue);

        let ctx2 = SchedulerContext {
            recent_task_types: vec![t1.task_type, t1.task_type],
            local_day: "2026-12-14".to_string(),
            ..Default::default()
        };
        let t2 = select_next_task(&items, &states, &[], &params, &ctx2, now).unwrap();
        assert_ne!(
            t2.task_type, t1.task_type,
            "Should alternate away from repeated type"
        );
    }

    #[test]
    fn probe_injected_on_scheduled_interval() {
        let items = sample_items();
        let mut states = HashMap::new();
        let now = 1_700_000_000;
        for i in 0..4 {
            let id = format!("A1-{i}");
            states.insert(
                (id.clone(), SkillChannel::Listen),
                ItemMemoryState {
                    item_id: id,
                    channel: SkillChannel::Listen,
                    stability: 5.0,
                    difficulty: 5.0,
                    reps: 2,
                    lapses: 0,
                    last_review_ts: now - 5 * 86_400,
                    last_review_day: "2026-12-09".to_string(),
                    same_day_reps: 1,
                    last_grade: 3,
                },
            );
        }
        let params = UserEngineParams::default();
        let ctx = SchedulerContext {
            tasks_completed_today: 4,
            local_day: "2026-12-14".to_string(),
            ..Default::default()
        };
        let task = select_next_task(&items, &states, &[], &params, &ctx, now).unwrap();
        assert!(task.is_probe);
        assert_eq!(task.reason, SelectionReason::CalibrationProbe);
        // Probe difficulty must reflect its selected items (A1/A2), not float with theta + 0.5
        let high_theta_params = UserEngineParams {
            listen_theta: 1.5,
            speak_theta: 1.5,
            ..Default::default()
        };
        let task_high =
            select_next_task(&items, &states, &[], &high_theta_params, &ctx, now).unwrap();
        assert!(task_high.is_probe);
        assert!(
            task_high.difficulty_b < 0.0,
            "Probe on A1/A2 items must keep item-anchored difficulty < 0.0 even when theta=1.5, got {}",
            task_high.difficulty_b
        );
    }

    #[test]
    fn decayed_skip_penalties_fade_over_time_and_ignore_dynamic_ids() {
        let now = 1_700_000_000_i64;
        let events = vec![
            EngineEvent {
                event_uuid: "s1".to_string(),
                user_id: "u".to_string(),
                target_lang: "es".to_string(),
                event_ts: now,
                local_date: "2026-12-14".to_string(),
                event_type: EventType::Skip,
                session_id: None,
                task_type: Some(TaskType::Dictation),
                channel: None,
                item_id: None,
                grade: None,
                score: None,
                difficulty_b: None,
                duration_sec: 0,
                is_probe: false,
                predicted_r: None,
                payload_json: serde_json::json!({ "task_id": "dyn-dictation-2" }).to_string(),
            },
            EngineEvent {
                event_uuid: "s2".to_string(),
                user_id: "u".to_string(),
                target_lang: "es".to_string(),
                event_ts: now - 14 * 86_400,
                local_date: "2026-11-30".to_string(),
                event_type: EventType::Skip,
                session_id: None,
                task_type: Some(TaskType::Shadowing),
                channel: None,
                item_id: None,
                grade: None,
                score: None,
                difficulty_b: None,
                duration_sec: 0,
                is_probe: false,
                predicted_r: None,
                payload_json: serde_json::json!({ "task_id": "es-shadowing-a1-01" }).to_string(),
            },
        ];
        let map = compute_decayed_skip_penalties(&events, now);
        assert!(!map.contains_key("dyn-dictation-2"));
        assert!((map["dictation"] - 0.35).abs() < 1e-6);
        assert!(
            map["shadowing"] < 0.10,
            "14-day old skip should decay to 25% (~0.0875), got {}",
            map["shadowing"]
        );
        assert!(map["es-shadowing-a1-01"] < 0.55);
    }

    #[test]
    fn flashcard_excludes_non_vocab_items_and_respects_recent_task_ids() {
        let mut items = sample_items();
        items.insert(
            0,
            EngineItem {
                id: "es-phon-a1-vowels".to_string(),
                target_lang: "es".to_string(),
                kind: ItemKind::Phonetic,
                cefr_level: CefrLevel::A1,
                key_text: "vowels".to_string(),
                display_text: "元音纯正清晰发音".to_string(),
                translation_zh: "五个单元音开口稳定".to_string(),
                weight: 9.0,
            },
        );
        let states = HashMap::new();
        let params = UserEngineParams {
            silent_mode: true,
            ..Default::default()
        };
        let ctx = SchedulerContext {
            local_day: "2026-12-17".to_string(),
            ..Default::default()
        };
        let task = select_next_task(&items, &states, &[], &params, &ctx, 1_700_000_000).unwrap();
        assert_eq!(task.task_type, TaskType::Flashcard);
        assert!(
            !task
                .target_item_ids
                .contains(&"es-phon-a1-vowels".to_string()),
            "Flashcards must never select Phonetic/Function items"
        );
    }
}
