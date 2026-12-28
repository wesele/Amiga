use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::State;

use crate::commands::llm::LlmState;
use crate::modules::database::DatabasePool;
use crate::modules::learning_engine as le;
use crate::modules::learning_engine::ability::compute_ability_snapshot;
use crate::modules::learning_engine::content::{SkillBreakdown, TaskPayload};
use crate::modules::learning_engine::placement::PlacementSession;
use crate::modules::learning_engine::speaking_eval::{
    evaluate_spoken_audio, evaluate_spoken_text_fallback, SpeechScoreOutput,
};
use crate::modules::learning_engine::storage::{
    append_event, load_item_states, load_items, load_or_init_params, load_task_bank,
    load_task_content_by_id, save_item_states_batch_if_missing, save_params,
};
use crate::modules::learning_engine::types::{
    AbilitySnapshot, CefrLevel, EngineEvent, EventType, ForecastResult, SkillChannel,
    TaskBankEntry, TaskType, UserEngineParams,
};
use crate::modules::learning_engine::{EngineDashboard, TaskCompletionInput};
use crate::modules::sync;
use crate::modules::user as user_mod;

pub struct LearningEngineState {
    pub placements: Mutex<HashMap<String, PlacementSession>>,
}

impl LearningEngineState {
    pub fn new() -> Self {
        Self {
            placements: Mutex::new(HashMap::new()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlacementItemView {
    pub task_id: String,
    pub task_type: TaskType,
    pub channel: SkillChannel,
    pub cefr_level: CefrLevel,
    pub difficulty_b: f64,
    pub content: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlacementStepResponse {
    pub session_id: String,
    pub finished: bool,
    pub step_number: usize,
    pub total_steps: usize,
    pub task: Option<PlacementItemView>,
    pub abilities: Option<AbilitySnapshot>,
    pub speech_feedback: Option<SpeechScoreOutput>,
}

fn entry_to_placement_view(
    db: &DatabasePool,
    entry: &TaskBankEntry,
) -> Result<PlacementItemView, String> {
    let content = load_task_content_by_id(db, &entry.id)?
        .ok_or_else(|| format!("Missing content for placement task {}", entry.id))?;
    Ok(PlacementItemView {
        task_id: entry.id.clone(),
        task_type: entry.task_type,
        channel: entry.channel,
        cefr_level: entry.cefr_level,
        difficulty_b: entry.difficulty_b,
        content,
    })
}

#[tauri::command]
pub async fn le_get_dashboard_cmd(
    db: State<'_, DatabasePool>,
    target_lang: String,
    history_days: Option<u32>,
    forecast_days: Option<u32>,
    custom_minutes: Option<u32>,
) -> Result<EngineDashboard, String> {
    let user = user_mod::get_or_create_user(&db)?;
    le::get_dashboard(
        &db,
        &user.id,
        &target_lang,
        history_days.unwrap_or(30),
        forecast_days.unwrap_or(30),
        custom_minutes,
    )
}

#[tauri::command]
pub async fn le_get_forecast_cmd(
    db: State<'_, DatabasePool>,
    target_lang: String,
    forecast_days: u32,
    custom_minutes: u32,
) -> Result<ForecastResult, String> {
    let user = user_mod::get_or_create_user(&db)?;
    le::get_forecast_only(&db, &user.id, &target_lang, forecast_days, custom_minutes)
}

#[tauri::command]
pub async fn le_next_task_cmd(
    db: State<'_, DatabasePool>,
    llm: State<'_, LlmState>,
    target_lang: String,
    recent_task_types: Option<Vec<TaskType>>,
    allowed_task_types: Option<Vec<TaskType>>,
) -> Result<Option<TaskPayload>, String> {
    let user = user_mod::get_or_create_user(&db)?;
    le::content::prepare_next_task_payload(
        &db,
        &llm.client,
        &user.id,
        &target_lang,
        recent_task_types.unwrap_or_default(),
        allowed_task_types,
    )
    .await
}

#[tauri::command]
pub async fn le_submit_task_cmd(
    db: State<'_, DatabasePool>,
    target_lang: String,
    input: TaskCompletionInput,
) -> Result<AbilitySnapshot, String> {
    let user = user_mod::get_or_create_user(&db)?;
    let snapshot = le::submit_task_completion(&db, &user.id, &target_lang, input)?;
    sync::schedule_cloud_sync(&db);
    Ok(snapshot)
}

#[tauri::command]
pub async fn le_skip_task_cmd(
    db: State<'_, DatabasePool>,
    target_lang: String,
    task_type: TaskType,
    task_id: String,
) -> Result<(), String> {
    let user = user_mod::get_or_create_user(&db)?;
    le::content::skip_task_for_user(&db, &user.id, &target_lang, task_type, &task_id)?;
    sync::schedule_cloud_sync(&db);
    Ok(())
}

#[tauri::command]
pub async fn le_update_settings_cmd(
    db: State<'_, DatabasePool>,
    target_lang: String,
    quiet_mode: Option<bool>,
    silent_mode: Option<bool>,
    daily_goal_minutes: Option<u32>,
) -> Result<UserEngineParams, String> {
    let user = user_mod::get_or_create_user(&db)?;
    let params = le::content::update_engine_settings(
        &db,
        &user.id,
        &target_lang,
        quiet_mode,
        silent_mode,
        daily_goal_minutes,
    )?;
    sync::schedule_cloud_sync(&db);
    Ok(params)
}

#[tauri::command]
pub async fn le_get_skill_breakdown_cmd(
    db: State<'_, DatabasePool>,
    target_lang: String,
) -> Result<SkillBreakdown, String> {
    let user = user_mod::get_or_create_user(&db)?;
    le::content::get_skill_breakdown(&db, &user.id, &target_lang)
}

#[tauri::command]
pub async fn le_score_speech_cmd(
    db: State<'_, DatabasePool>,
    llm: State<'_, LlmState>,
    task_type: TaskType,
    target_text_es: String,
    prompt_zh: String,
    cefr_level: String,
    audio_base64: Option<String>,
    audio_format: Option<String>,
    transcript_fallback: Option<String>,
) -> Result<SpeechScoreOutput, String> {
    if let Some(b64) = audio_base64.filter(|s| !s.trim().is_empty()) {
        evaluate_spoken_audio(
            &db,
            &llm.client,
            &b64,
            audio_format.as_deref().unwrap_or("webm"),
            task_type,
            &target_text_es,
            &prompt_zh,
            &cefr_level,
        )
        .await
    } else if let Some(txt) = transcript_fallback.filter(|s| !s.trim().is_empty()) {
        evaluate_spoken_text_fallback(
            &db,
            &llm.client,
            &txt,
            task_type,
            &target_text_es,
            &prompt_zh,
            &cefr_level,
        )
        .await
    } else {
        Err("请录制语音或输入西语回答后再评分".to_string())
    }
}

#[tauri::command]
pub async fn le_placement_start_cmd(
    db: State<'_, DatabasePool>,
    engine_state: State<'_, LearningEngineState>,
    target_lang: String,
    self_assessed_cefr: String,
    quiet_mode: Option<bool>,
) -> Result<PlacementStepResponse, String> {
    let _ = user_mod::get_or_create_user(&db)?;
    let prior = CefrLevel::from_str(&self_assessed_cefr).unwrap_or(CefrLevel::A1);
    let session = PlacementSession::from_self_assessment(prior);
    let bank = load_task_bank(&db, &target_lang)?;
    let quiet = quiet_mode.unwrap_or(false);

    let first_entry = session
        .select_next_task_filtered(&bank, quiet)
        .ok_or_else(|| "定级题库为空，无法开始定级".to_string())?;
    let first_view = entry_to_placement_view(&db, first_entry)?;
    let total_steps = session.max_steps;
    let session_id = format!("place-{}", uuid::Uuid::new_v4());

    {
        let mut map = engine_state
            .placements
            .lock()
            .map_err(|_| "Placement lock poisoned".to_string())?;
        map.insert(session_id.clone(), session);
    }

    Ok(PlacementStepResponse {
        session_id,
        finished: false,
        step_number: 1,
        total_steps,
        task: Some(first_view),
        abilities: None,
        speech_feedback: None,
    })
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn le_placement_submit_cmd(
    db: State<'_, DatabasePool>,
    llm: State<'_, LlmState>,
    engine_state: State<'_, LearningEngineState>,
    target_lang: String,
    session_id: String,
    task_id: String,
    task_type: TaskType,
    channel: SkillChannel,
    difficulty_b: f64,
    score: Option<f64>,
    audio_base64: Option<String>,
    audio_format: Option<String>,
    transcript_fallback: Option<String>,
    target_text_es: Option<String>,
    prompt_zh: Option<String>,
    cefr_level: Option<String>,
    quiet_mode: Option<bool>,
) -> Result<PlacementStepResponse, String> {
    let user = user_mod::get_or_create_user(&db)?;
    let mut speech_feedback = None;

    let resolved_score = if let Some(b64) = audio_base64.filter(|s| !s.trim().is_empty()) {
        let eval = evaluate_spoken_audio(
            &db,
            &llm.client,
            &b64,
            audio_format.as_deref().unwrap_or("webm"),
            task_type,
            target_text_es.as_deref().unwrap_or(""),
            prompt_zh.as_deref().unwrap_or(""),
            cefr_level.as_deref().unwrap_or("A2"),
        )
        .await?;
        let s = eval.normalized_score;
        speech_feedback = Some(eval);
        s
    } else if let Some(txt) = transcript_fallback.filter(|s| !s.trim().is_empty()) {
        let eval = evaluate_spoken_text_fallback(
            &db,
            &llm.client,
            &txt,
            task_type,
            target_text_es.as_deref().unwrap_or(""),
            prompt_zh.as_deref().unwrap_or(""),
            cefr_level.as_deref().unwrap_or("A2"),
        )
        .await?;
        let s = eval.normalized_score;
        speech_feedback = Some(eval);
        s
    } else {
        score.unwrap_or(0.5).clamp(0.0, 1.0)
    };

    let now_dt = Local::now();
    let now_ts = now_dt.timestamp();
    let today_str = now_dt.date_naive().format("%Y-%m-%d").to_string();

    let ev = EngineEvent {
        event_uuid: uuid::Uuid::new_v4().to_string(),
        user_id: user.id.clone(),
        target_lang: target_lang.clone(),
        event_ts: now_ts,
        local_date: today_str.clone(),
        event_type: EventType::Placement,
        session_id: Some(session_id.clone()),
        task_type: Some(task_type),
        channel: Some(channel),
        item_id: None,
        grade: None,
        score: Some(resolved_score),
        difficulty_b: Some(difficulty_b),
        duration_sec: 30,
        is_probe: false,
        predicted_r: None,
        payload_json: serde_json::json!({ "task_id": task_id }).to_string(),
    };
    append_event(&db, &ev)?;

    let bank = load_task_bank(&db, &target_lang)?;
    let quiet = quiet_mode.unwrap_or(false);

    let (finished, next_entry, step_num, total_steps, finished_session) = {
        let mut map = engine_state
            .placements
            .lock()
            .map_err(|_| "Placement lock poisoned".to_string())?;
        let session = map
            .get_mut(&session_id)
            .ok_or_else(|| "定级会话已失效，请重新开始".to_string())?;
        session.record_answer_with_type(&task_id, task_type, channel, difficulty_b, resolved_score);
        if session.is_finished_for(quiet) {
            let done = map.remove(&session_id).unwrap();
            let tot = done.max_steps;
            let stp = done.step_count;
            (true, None, stp, tot, Some(done))
        } else {
            let next = session.select_next_task_filtered(&bank, quiet).cloned();
            if next.is_none() {
                let done = map.remove(&session_id).unwrap();
                let tot = done.max_steps;
                let stp = done.step_count;
                (true, None, stp, tot, Some(done))
            } else {
                (false, next, session.step_count + 1, session.max_steps, None)
            }
        }
    };

    if finished {
        let session = finished_session.unwrap();
        let items = load_items(&db, &target_lang)?;
        let mut params = load_or_init_params(&db, &user.id, &target_lang)?;
        let seeded = session.finalize(&mut params, &items, now_ts, &today_str);
        let refs: Vec<_> = seeded.values().collect();
        save_item_states_batch_if_missing(&db, &user.id, &target_lang, &refs)?;
        save_params(&db, &params)?;
        if let Err(e) = crate::modules::vocab_bridge::sync_all_engine_states_to_vocab(
            &db,
            &user.id,
            &target_lang,
            false,
        ) {
            log::warn!("Placement -> vocab bridge failed: {}", e);
        }
        sync::schedule_cloud_sync(&db);
        let merged_states = load_item_states(&db, &user.id, &target_lang)?;
        let abilities = compute_ability_snapshot(
            &items,
            &merged_states,
            &params,
            now_ts,
            Some(now_ts),
            Some(now_ts),
        );
        return Ok(PlacementStepResponse {
            session_id,
            finished: true,
            step_number: step_num,
            total_steps,
            task: None,
            abilities: Some(abilities),
            speech_feedback,
        });
    }

    let next_view = entry_to_placement_view(&db, next_entry.as_ref().unwrap())?;
    Ok(PlacementStepResponse {
        session_id,
        finished: false,
        step_number: step_num,
        total_steps,
        task: Some(next_view),
        abilities: None,
        speech_feedback,
    })
}
