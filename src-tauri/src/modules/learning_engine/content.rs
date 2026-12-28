use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use crate::modules::database::DatabasePool;
use crate::modules::llm::{ChatMessage, LlmClient};

use super::ability::compute_ability_snapshot;
use super::fsrs::{elapsed_days_between, retrievability};
use super::saturation::compute_saturation;
use super::scheduler::{
    compute_decayed_skip_penalties, select_next_task, SchedulerContext,
    DUE_RETRIEVABILITY_THRESHOLD,
};
use super::storage::{
    append_event, load_events, load_fallback_task_content, load_item_details_by_ids,
    load_item_states, load_items, load_or_init_params, load_task_bank, load_task_content_by_id,
    save_params, ItemDetail,
};
use super::types::ItemKind;
use super::{
    recent_ids_from_events, summarize_today_from_events, AbilitySnapshot, EngineEvent, EventType,
    ScheduledTask, SkillChannel, TaskType,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskPayload {
    pub scheduled: ScheduledTask,
    pub content: serde_json::Value,
    pub generated_by_llm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LevelBreakdown {
    pub cefr: String,
    pub total_items: usize,
    pub listen_seen: usize,
    pub listen_mastered: usize,
    pub listen_due: usize,
    pub speak_seen: usize,
    pub speak_mastered: usize,
    pub speak_due: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KindBreakdown {
    pub kind: String,
    pub total_items: usize,
    pub seen_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillBreakdown {
    pub abilities: AbilitySnapshot,
    pub levels: Vec<LevelBreakdown>,
    pub kinds: Vec<KindBreakdown>,
    pub calibration_rmse: Option<f64>,
    pub stability_scale: f64,
    pub decay_scale: f64,
}

pub fn next_task_with_filter(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    recent_task_types: Vec<TaskType>,
    allowed_override: Option<Vec<TaskType>>,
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
        allowed_override,
        skip_penalties,
    };

    Ok(select_next_task(
        &items, &states, &task_bank, &params, &ctx, now_ts,
    ))
}

pub async fn prepare_next_task_payload(
    db: &DatabasePool,
    llm: &LlmClient,
    user_id: &str,
    target_lang: &str,
    recent_task_types: Vec<TaskType>,
    allowed_override: Option<Vec<TaskType>>,
) -> Result<Option<TaskPayload>, String> {
    let Some(mut scheduled) = next_task_with_filter(
        db,
        user_id,
        target_lang,
        recent_task_types,
        allowed_override,
    )?
    else {
        return Ok(None);
    };

    // Flashcards always build rich card payloads directly from le_items + distractors
    if scheduled.task_type == TaskType::Flashcard {
        let content = build_flashcard_content(db, target_lang, &scheduled)?;
        return Ok(Some(TaskPayload {
            scheduled,
            content,
            generated_by_llm: false,
        }));
    }

    // If scheduler picked a curated le_task_bank entry directly, load its calibrated content
    if !scheduled.task_id.starts_with("dyn-") && !scheduled.task_id.starts_with("probe-") {
        if let Some(content) = load_task_content_by_id(db, &scheduled.task_id)? {
            return Ok(Some(TaskPayload {
                scheduled,
                content,
                generated_by_llm: false,
            }));
        }
    }

    // Dynamic or probe task: generate personalized content via LLM targeting the selected items
    match generate_task_with_llm(db, llm, target_lang, &mut scheduled).await {
        Ok(content) => Ok(Some(TaskPayload {
            scheduled,
            content,
            generated_by_llm: true,
        })),
        Err(llm_err) => {
            log::warn!(
                "Dynamic task LLM generation failed ({}): {}",
                scheduled.task_id,
                llm_err
            );
            // If offline/connection refused and no fallback desired, or use calibrated bank fallback
            if let Some((fb_id, fb_items, fb_content)) = load_fallback_task_content(
                db,
                target_lang,
                scheduled.task_type,
                scheduled.cefr_level,
            )? {
                scheduled.task_id = fb_id;
                if !fb_items.is_empty() {
                    scheduled.target_item_ids = fb_items;
                }
                Ok(Some(TaskPayload {
                    scheduled,
                    content: fb_content,
                    generated_by_llm: false,
                }))
            } else {
                Err(llm_err)
            }
        }
    }
}

fn stable_hash_u64(seed: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in seed.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn build_flashcard_content(
    db: &DatabasePool,
    target_lang: &str,
    scheduled: &ScheduledTask,
) -> Result<serde_json::Value, String> {
    let details = load_item_details_by_ids(db, target_lang, &scheduled.target_item_ids)?;
    let all_items = load_items(db, target_lang)?;

    let mut cards = Vec::new();
    for (idx, d) in details.iter().enumerate() {
        // Only draw distractors of the exact same ItemKind (e.g. vocab vs vocab, never function long descriptions for a word)
        let same_kind_tier: Vec<String> = all_items
            .iter()
            .filter(|other| {
                other.id != d.item.id
                    && other.kind == d.item.kind
                    && other.cefr_level == d.item.cefr_level
                    && !other.translation_zh.trim().is_empty()
                    && other.translation_zh != d.item.translation_zh
            })
            .map(|o| o.translation_zh.clone())
            .collect();

        let same_kind_any: Vec<String> = if same_kind_tier.len() >= 3 {
            same_kind_tier
        } else {
            all_items
                .iter()
                .filter(|other| {
                    other.id != d.item.id
                        && other.kind == d.item.kind
                        && !other.translation_zh.trim().is_empty()
                        && other.translation_zh != d.item.translation_zh
                })
                .map(|o| o.translation_zh.clone())
                .collect()
        };

        let card_hash = stable_hash_u64(&format!("{}:{}:{}", scheduled.task_id, d.item.id, idx));
        let mut seen_zh = HashSet::new();
        seen_zh.insert(d.item.translation_zh.clone());
        let mut distractors = Vec::with_capacity(3);
        if !same_kind_any.is_empty() {
            let n = same_kind_any.len();
            let start = (card_hash as usize) % n;
            let stride = ((card_hash >> 12) as usize % 13) + 1;
            for step in 0..n {
                let candidate = &same_kind_any[(start + step * stride) % n];
                if seen_zh.insert(candidate.clone()) {
                    distractors.push(candidate.clone());
                    if distractors.len() == 3 {
                        break;
                    }
                }
            }
        }

        while distractors.len() < 3 {
            distractors.push(format!("干扰项 {}", distractors.len() + 1));
        }

        let answer_idx = ((card_hash >> 24) % 4) as usize;
        let mut options = distractors;
        options.insert(answer_idx, d.item.translation_zh.clone());

        cards.push(serde_json::json!({
            "item_id": d.item.id,
            "word_es": d.item.display_text,
            "translation_zh": d.item.translation_zh,
            "kind": d.item.kind.as_str(),
            "cefr_level": d.item.cefr_level.as_str(),
            "example_es": d.meta.get("example_es").and_then(|v| v.as_str()).unwrap_or(""),
            "example_zh": d.meta.get("example_zh").and_then(|v| v.as_str()).unwrap_or(""),
            "options_zh": options,
            "answer_idx": answer_idx,
        }));
    }

    let mode = if scheduled.channel == SkillChannel::Speak {
        "meaning_to_speak"
    } else {
        "listen_to_meaning"
    };

    Ok(serde_json::json!({
        "mode": mode,
        "cards": cards,
    }))
}

async fn generate_task_with_llm(
    db: &DatabasePool,
    llm: &LlmClient,
    target_lang: &str,
    scheduled: &mut ScheduledTask,
) -> Result<serde_json::Value, String> {
    let details = load_item_details_by_ids(db, target_lang, &scheduled.target_item_ids)?;
    let anchor_desc: Vec<String> = details
        .iter()
        .map(|d| format!("{} ({})", d.item.display_text, d.item.translation_zh))
        .collect();

    let schema_hint = match scheduled.task_type {
        TaskType::ListeningComp => {
            r#"{"audio_script_es":"2-4句自然马德里西班牙语对话或独白","question_zh":"中文理解问题","options_zh":["选项A","选项B","选项C","选项D"],"answer_idx":0,"explanation_zh":"简短中文解析"}"#
        }
        TaskType::Dictation => {
            r#"{"sentence_es":"1句自然西语(A1 5-8词, A2 8-12词, B1 10-15词)","translation_zh":"中文翻译","focus_zh":"听写/重音难点提示"}"#
        }
        TaskType::Shadowing => {
            r#"{"sentence_es":"1句自然口语西语","translation_zh":"中文翻译","phonetic_focus_zh":"发音/连读/重音要点"}"#
        }
        TaskType::SituationalQa => {
            r#"{"scene_zh":"极简场景定位(10-18字，仅说明角色与地点，不剧透问答内容)","ai_prompt_es":"1-2句自然马德里西语提问(A1严格1个短问句8-14词；A2最多2个紧扣同一场景的问句12-22词；禁止跨场景硬塞无关词)","ai_prompt_zh":"提问中文翻译","expected_points_zh":["要点1","要点2"],"sample_reply_es":"地道示范回答"}"#
        }
        TaskType::Flashcard => return Err("Flashcard does not use LLM generation".to_string()),
    };

    let sys = "你是西班牙语（马德里标准用语）教学内容生成器。严格只输出单个合法 JSON 对象，不输出 markdown 代码块或任何额外解释。";
    let user_msg = format!(
        "请为学习者生成一个 {} 级别（CEFR {}）的 {} 练习。\n必须自然融入目标词汇/要点：{}\n严格按以下 JSON 格式输出：\n{}",
        scheduled.cefr_level.as_str(),
        scheduled.cefr_level.as_str(),
        scheduled.task_type.as_str(),
        anchor_desc.join("、"),
        schema_hint
    );

    let messages = vec![
        ChatMessage {
            role: "system".to_string(),
            content: sys.to_string(),
        },
        ChatMessage {
            role: "user".to_string(),
            content: user_msg,
        },
    ];

    let raw = llm.chat_with_limits(db, messages, 900, 18).await?;
    let trimmed = raw.trim();
    let start = trimmed
        .find('{')
        .ok_or_else(|| "LLM output missing JSON object".to_string())?;
    let end = trimmed
        .rfind('}')
        .ok_or_else(|| "LLM output missing closing brace".to_string())?;
    let mut val: serde_json::Value = serde_json::from_str(&trimmed[start..=end])
        .map_err(|e| format!("Invalid LLM task JSON: {e}"))?;

    validate_generated_content(scheduled.task_type, &mut val)?;
    reconcile_target_items_with_content(
        scheduled.task_type,
        &val,
        &details,
        &mut scheduled.target_item_ids,
    )?;
    Ok(val)
}

fn normalize_es_text(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            'ñ' => 'n',
            c if c.is_alphanumeric() || c.is_whitespace() => c,
            _ => ' ',
        })
        .collect()
}

fn vocab_matches_text(key_text: &str, text_norm: &str, tokens: &[&str]) -> bool {
    let key_norm = normalize_es_text(key_text);
    let key_trimmed = key_norm.trim();
    if key_trimmed.is_empty() {
        return false;
    }
    if key_trimmed.contains(' ') {
        return text_norm.contains(key_trimmed);
    }
    if tokens.contains(&key_trimmed) {
        return true;
    }
    let char_len = key_trimmed.chars().count();
    if char_len >= 4 {
        // Match regular inflectional stems (e.g. hablar -> hablo, casa -> casas)
        let prefix_len = (char_len - 2).max(3);
        let prefix: String = key_trimmed.chars().take(prefix_len).collect();
        return tokens.iter().any(|tok| tok.starts_with(&prefix));
    }
    false
}

/// Verify that LLM-generated Spanish content actually incorporates target vocabulary items,
/// trimming unmentioned vocab items so FSRS does not penalize/reward untested words.
fn reconcile_target_items_with_content(
    task_type: TaskType,
    val: &serde_json::Value,
    details: &[ItemDetail],
    target_item_ids: &mut Vec<String>,
) -> Result<(), String> {
    if details.is_empty() || task_type == TaskType::Flashcard {
        return Ok(());
    }
    let es_text = match task_type {
        TaskType::ListeningComp => val
            .get("audio_script_es")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        TaskType::Dictation | TaskType::Shadowing => val
            .get("sentence_es")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        TaskType::SituationalQa => {
            let p = val
                .get("ai_prompt_es")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let s = val
                .get("sample_reply_es")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            format!("{p} {s}")
        }
        TaskType::Flashcard => String::new(),
    };
    let text_norm = normalize_es_text(&es_text);
    let tokens: Vec<&str> = text_norm.split_whitespace().collect();

    let mut matched_vocab = Vec::new();
    let mut non_vocab = Vec::new();
    let mut total_vocab = 0usize;
    let mut long_vocab = 0usize;

    for d in details {
        if d.item.kind == ItemKind::Vocab {
            total_vocab += 1;
            if d.item.key_text.trim().chars().count() >= 4 {
                long_vocab += 1;
            }
            if vocab_matches_text(&d.item.key_text, &text_norm, &tokens) {
                matched_vocab.push(d.item.id.clone());
            }
        } else {
            non_vocab.push(d.item.id.clone());
        }
    }

    if total_vocab == 0 {
        return Ok(());
    }
    if matched_vocab.is_empty() && non_vocab.is_empty() && long_vocab >= 2 {
        return Err("LLM output omitted all target vocabulary items".to_string());
    }
    if !matched_vocab.is_empty() && matched_vocab.len() < total_vocab {
        let mut kept = matched_vocab;
        kept.extend(non_vocab);
        *target_item_ids = kept;
    }
    Ok(())
}

fn validate_generated_content(
    task_type: TaskType,
    val: &mut serde_json::Value,
) -> Result<(), String> {
    let obj = val
        .as_object_mut()
        .ok_or_else(|| "Task content must be a JSON object".to_string())?;
    match task_type {
        TaskType::ListeningComp => {
            let script = obj
                .get("audio_script_es")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let opts = obj.get("options_zh").and_then(|v| v.as_array());
            let idx = obj.get("answer_idx").and_then(|v| v.as_u64());
            if script.len() < 8 || opts.map(|a| a.len()) != Some(4) || idx.is_none_or(|i| i >= 4) {
                return Err("Invalid listening_comp schema from LLM".to_string());
            }
        }
        TaskType::Dictation => {
            let sentence = obj
                .get("sentence_es")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if sentence.len() < 5 {
                return Err("Invalid dictation sentence from LLM".to_string());
            }
            let tiles: Vec<String> = sentence
                .split_whitespace()
                .map(|w| {
                    w.trim_matches(|c: char| "¿?¡!.,;:()\"'".contains(c))
                        .to_string()
                })
                .filter(|w| !w.is_empty())
                .collect();
            obj.insert("word_tiles".to_string(), serde_json::json!(tiles));
        }
        TaskType::Shadowing => {
            let sentence = obj
                .get("sentence_es")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if sentence.len() < 5 {
                return Err("Invalid shadowing sentence from LLM".to_string());
            }
        }
        TaskType::SituationalQa => {
            let prompt = obj
                .get("ai_prompt_es")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if prompt.len() < 5 {
                return Err("Invalid situational_qa prompt from LLM".to_string());
            }
        }
        TaskType::Flashcard => {}
    }
    Ok(())
}

pub fn skip_task_for_user(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    task_type: TaskType,
    task_id: &str,
) -> Result<(), String> {
    let now_dt = Local::now();
    let now_ts = now_dt.timestamp();
    let today_str = now_dt.date_naive().format("%Y-%m-%d").to_string();

    let mut params = load_or_init_params(db, user_id, target_lang)?;
    let entry = params
        .task_skip_penalty
        .entry(task_type.as_str().to_string())
        .or_insert(0.0);
    *entry = (*entry + 0.35).min(2.0);
    let trimmed_id = task_id.trim();
    if !trimmed_id.is_empty()
        && !trimmed_id.starts_with("dyn-")
        && !trimmed_id.starts_with("probe-")
    {
        let id_entry = params
            .task_skip_penalty
            .entry(trimmed_id.to_string())
            .or_insert(0.0);
        *id_entry = (*id_entry + 2.0).min(4.0);
    }
    params.updated_ts = now_ts;
    save_params(db, &params)?;

    let ev = EngineEvent {
        event_uuid: uuid::Uuid::new_v4().to_string(),
        user_id: user_id.to_string(),
        target_lang: target_lang.to_string(),
        event_ts: now_ts,
        local_date: today_str,
        event_type: EventType::Skip,
        session_id: None,
        task_type: Some(task_type),
        channel: None,
        item_id: None,
        grade: None,
        score: None,
        difficulty_b: None,
        duration_sec: 0,
        is_probe: false,
        predicted_r: None,
        payload_json: serde_json::json!({ "task_id": task_id }).to_string(),
    };
    append_event(db, &ev)
}

static SETTINGS_UPDATE_LOCK: Mutex<()> = Mutex::new(());

pub fn update_engine_settings(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    quiet_mode: Option<bool>,
    silent_mode: Option<bool>,
    daily_goal_minutes: Option<u32>,
) -> Result<super::types::UserEngineParams, String> {
    let _guard = SETTINGS_UPDATE_LOCK
        .lock()
        .map_err(|_| "Settings lock poisoned".to_string())?;
    let now_dt = Local::now();
    let now_ts = now_dt.timestamp();
    let today_str = now_dt.date_naive().format("%Y-%m-%d").to_string();

    let mut params = load_or_init_params(db, user_id, target_lang)?;
    if let Some(q) = quiet_mode {
        params.quiet_mode = q;
    }
    if let Some(s) = silent_mode {
        params.silent_mode = s;
    }
    if let Some(m) = daily_goal_minutes {
        params.daily_goal_minutes = m.clamp(5, 120);
    }
    params.updated_ts = now_ts;
    save_params(db, &params)?;

    let ev = EngineEvent {
        event_uuid: uuid::Uuid::new_v4().to_string(),
        user_id: user_id.to_string(),
        target_lang: target_lang.to_string(),
        event_ts: now_ts,
        local_date: today_str,
        event_type: EventType::SceneChange,
        session_id: None,
        task_type: None,
        channel: None,
        item_id: None,
        grade: None,
        score: None,
        difficulty_b: None,
        duration_sec: 0,
        is_probe: false,
        predicted_r: None,
        payload_json: serde_json::json!({
            "quiet_mode": params.quiet_mode,
            "silent_mode": params.silent_mode,
            "daily_goal_minutes": params.daily_goal_minutes,
        })
        .to_string(),
    };
    append_event(db, &ev)?;
    Ok(params)
}

pub fn get_skill_breakdown(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
) -> Result<SkillBreakdown, String> {
    let now_dt = Local::now();
    let now_ts = now_dt.timestamp();
    let today_str = now_dt.date_naive().format("%Y-%m-%d").to_string();

    let items = load_items(db, target_lang)?;
    let states = load_item_states(db, user_id, target_lang)?;
    let params = load_or_init_params(db, user_id, target_lang)?;
    let events = load_events(db, user_id, target_lang)?;
    let (_, _, _, last_listen_ts, last_speak_ts) = summarize_today_from_events(&events, &today_str);

    let abilities = compute_ability_snapshot(
        &items,
        &states,
        &params,
        now_ts,
        last_listen_ts,
        last_speak_ts,
    );

    let mut level_map: HashMap<&str, LevelBreakdown> = HashMap::new();
    for lvl in ["A1", "A2", "B1"] {
        level_map.insert(
            lvl,
            LevelBreakdown {
                cefr: lvl.to_string(),
                total_items: 0,
                listen_seen: 0,
                listen_mastered: 0,
                listen_due: 0,
                speak_seen: 0,
                speak_mastered: 0,
                speak_due: 0,
            },
        );
    }

    let mut kind_map: HashMap<&str, (usize, usize)> = HashMap::new();

    for item in &items {
        if item.weight <= 0.0 {
            continue;
        }
        let lvl_key = item.cefr_level.as_str();
        if let Some(lb) = level_map.get_mut(lvl_key) {
            lb.total_items += 1;
            if let Some(st) = states.get(&(item.id.clone(), SkillChannel::Listen)) {
                lb.listen_seen += 1;
                let r = retrievability(
                    elapsed_days_between(st.last_review_ts, now_ts),
                    st.stability,
                    params.decay_scale,
                );
                if r < DUE_RETRIEVABILITY_THRESHOLD {
                    lb.listen_due += 1;
                } else if st.stability >= 7.0 {
                    lb.listen_mastered += 1;
                }
            }
            if let Some(st) = states.get(&(item.id.clone(), SkillChannel::Speak)) {
                lb.speak_seen += 1;
                let r = retrievability(
                    elapsed_days_between(st.last_review_ts, now_ts),
                    st.stability,
                    params.decay_scale,
                );
                if r < DUE_RETRIEVABILITY_THRESHOLD {
                    lb.speak_due += 1;
                } else if st.stability >= 7.0 {
                    lb.speak_mastered += 1;
                }
            }
        }

        let k_entry = kind_map.entry(item.kind.as_str()).or_insert((0, 0));
        k_entry.0 += 1;
        if states.contains_key(&(item.id.clone(), SkillChannel::Listen))
            || states.contains_key(&(item.id.clone(), SkillChannel::Speak))
        {
            k_entry.1 += 1;
        }
    }

    let levels = ["A1", "A2", "B1"]
        .into_iter()
        .filter_map(|l| level_map.remove(l))
        .collect();
    let kinds = ["vocab", "grammar", "function", "phonetic"]
        .into_iter()
        .map(|k| {
            let (total_items, seen_items) = kind_map.get(k).copied().unwrap_or((0, 0));
            KindBreakdown {
                kind: k.to_string(),
                total_items,
                seen_items,
            }
        })
        .collect();

    Ok(SkillBreakdown {
        abilities,
        levels,
        kinds,
        calibration_rmse: params.calibration_rmse,
        stability_scale: params.stability_scale,
        decay_scale: params.decay_scale,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::learning_engine::seed::ensure_es_seed;
    use crate::modules::learning_engine::types::{CefrLevel, SelectionReason};

    #[test]
    fn flashcard_distractors_match_item_kind_and_have_unique_labels() {
        let db = DatabasePool::new_in_memory();
        ensure_es_seed(&db).unwrap();
        let items = load_items(&db, "es").unwrap();
        let a1_vocabs: Vec<String> = items
            .iter()
            .filter(|i| {
                i.cefr_level == CefrLevel::A1 && i.kind == super::super::types::ItemKind::Vocab
            })
            .take(4)
            .map(|i| i.id.clone())
            .collect();
        let scheduled = ScheduledTask {
            task_id: "dyn-flashcard-test".to_string(),
            task_type: TaskType::Flashcard,
            channel: SkillChannel::Listen,
            cefr_level: CefrLevel::A1,
            difficulty_b: -2.0,
            est_duration_sec: 30,
            target_item_ids: a1_vocabs,
            is_probe: false,
            utility_per_min: 1.0,
            expected_success_prob: 0.85,
            reason: SelectionReason::NewFrontier,
            reason_text: "test".to_string(),
        };
        let payload = build_flashcard_content(&db, "es", &scheduled).unwrap();
        let cards = payload.get("cards").and_then(|v| v.as_array()).unwrap();
        assert_eq!(cards.len(), 4);
        let mut answer_positions = HashSet::new();
        for card in cards {
            let opts = card.get("options_zh").and_then(|v| v.as_array()).unwrap();
            assert_eq!(opts.len(), 4);
            let uniq: HashSet<&str> = opts.iter().filter_map(|v| v.as_str()).collect();
            assert_eq!(uniq.len(), 4, "Options must be distinct: {opts:?}");
            for o in &uniq {
                assert!(
                    o.chars().count() < 28,
                    "Vocab flashcard distractor must not leak long function description: {o}"
                );
            }
            answer_positions.insert(card.get("answer_idx").and_then(|v| v.as_u64()).unwrap());
        }
        assert!(
            answer_positions.len() >= 2,
            "Answer positions should vary across cards"
        );
    }

    #[test]
    fn target_item_reconciliation_trims_omitted_vocab_and_rejects_off_topic() {
        let db = DatabasePool::new_in_memory();
        ensure_es_seed(&db).unwrap();
        let items = load_items(&db, "es").unwrap();
        let vocab_items: Vec<_> = items
            .iter()
            .filter(|i| i.kind == ItemKind::Vocab && i.key_text.chars().count() >= 5)
            .take(2)
            .collect();
        let ids: Vec<String> = vocab_items.iter().map(|i| i.id.clone()).collect();
        let details = load_item_details_by_ids(&db, "es", &ids).unwrap();

        let partial_json = serde_json::json!({
            "sentence_es": format!("Hoy necesito practicar {}", vocab_items[0].key_text),
            "translation_zh": "测试"
        });
        let mut out_ids = ids.clone();
        reconcile_target_items_with_content(
            TaskType::Dictation,
            &partial_json,
            &details,
            &mut out_ids,
        )
        .unwrap();
        assert_eq!(out_ids, vec![vocab_items[0].id.clone()]);

        let off_topic = serde_json::json!({
            "sentence_es": "El gato duerme tranquilo en el jardin",
            "translation_zh": "测试"
        });
        let mut out_ids2 = ids;
        assert!(reconcile_target_items_with_content(
            TaskType::Dictation,
            &off_topic,
            &details,
            &mut out_ids2
        )
        .is_err());
    }
}
