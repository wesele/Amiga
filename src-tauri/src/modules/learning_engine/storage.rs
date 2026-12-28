use std::collections::HashMap;

use rusqlite::params;

use crate::modules::database::DatabasePool;

use super::ability::{task_irt_weight, update_irt_theta, update_irt_theta_for_task};
use super::fsrs::{
    apply_review_with_context, calibrate_memory_params, cross_modal_reinforcement,
    daily_encoding_efficiency, fatigue_efficiency,
};
use super::types::{
    CefrLevel, DailySnapshot, EngineEvent, EngineItem, EventType, ItemKind, ItemMemoryState,
    SkillChannel, TaskBankEntry, TaskType, UserEngineParams,
};

pub fn upsert_items(db: &DatabasePool, items: &[EngineItem]) -> Result<usize, String> {
    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to begin le_items tx: {e}"))?;
    let mut count = 0usize;
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO le_items (id, target_lang, kind, cefr_level, key_text, display_text, translation_zh, weight)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                    cefr_level = excluded.cefr_level,
                    display_text = excluded.display_text,
                    translation_zh = excluded.translation_zh,
                    weight = excluded.weight",
            )
            .map_err(|e| format!("Failed to prepare le_items upsert: {e}"))?;

        for item in items {
            stmt.execute(params![
                item.id,
                item.target_lang,
                item.kind.as_str(),
                item.cefr_level.as_str(),
                item.key_text,
                item.display_text,
                item.translation_zh,
                item.weight,
            ])
            .map_err(|e| format!("Failed to upsert le_item {}: {e}", item.id))?;
            count += 1;
        }
    }
    tx.commit()
        .map_err(|e| format!("Failed to commit le_items tx: {e}"))?;
    Ok(count)
}

pub fn load_items(db: &DatabasePool, target_lang: &str) -> Result<Vec<EngineItem>, String> {
    let conn = db.conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT id, target_lang, kind, cefr_level, key_text, display_text, translation_zh, weight
             FROM le_items WHERE target_lang = ?1 ORDER BY cefr_level, id",
        )
        .map_err(|e| format!("Failed to prepare load_items: {e}"))?;

    let rows = stmt
        .query_map(params![target_lang], |row| {
            let kind_s: String = row.get(2)?;
            let cefr_s: String = row.get(3)?;
            Ok(EngineItem {
                id: row.get(0)?,
                target_lang: row.get(1)?,
                kind: ItemKind::from_str(&kind_s).unwrap_or(ItemKind::Vocab),
                cefr_level: CefrLevel::from_str(&cefr_s).unwrap_or(CefrLevel::A1),
                key_text: row.get(4)?,
                display_text: row.get(5)?,
                translation_zh: row.get(6)?,
                weight: row.get(7)?,
            })
        })
        .map_err(|e| format!("Failed to query le_items: {e}"))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("Failed to map le_item row: {e}"))?);
    }
    Ok(out)
}

pub fn load_item_states(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
) -> Result<HashMap<(String, SkillChannel), ItemMemoryState>, String> {
    let conn = db.conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT item_id, channel, stability, difficulty, reps, lapses, last_review_ts, last_review_day, same_day_reps, last_grade
             FROM le_item_state WHERE user_id = ?1 AND target_lang = ?2",
        )
        .map_err(|e| format!("Failed to prepare load_item_states: {e}"))?;

    let rows = stmt
        .query_map(params![user_id, target_lang], |row| {
            let ch_s: String = row.get(1)?;
            let ch = SkillChannel::from_str(&ch_s).unwrap_or(SkillChannel::Listen);
            let grade_i: i64 = row.get(9)?;
            Ok(ItemMemoryState {
                item_id: row.get(0)?,
                channel: ch,
                stability: row.get(2)?,
                difficulty: row.get(3)?,
                reps: row.get::<_, i64>(4)?.max(0) as u32,
                lapses: row.get::<_, i64>(5)?.max(0) as u32,
                last_review_ts: row.get(6)?,
                last_review_day: row.get(7)?,
                same_day_reps: row.get::<_, i64>(8)?.max(0) as u32,
                last_grade: grade_i.clamp(1, 4) as u8,
            })
        })
        .map_err(|e| format!("Failed to query le_item_state: {e}"))?;

    let mut map = HashMap::new();
    for r in rows {
        let st = r.map_err(|e| format!("Failed to map le_item_state row: {e}"))?;
        map.insert((st.item_id.clone(), st.channel), st);
    }
    Ok(map)
}

pub fn save_item_state(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    state: &ItemMemoryState,
) -> Result<(), String> {
    let conn = db.conn()?;
    conn.execute(
        "INSERT INTO le_item_state
         (user_id, target_lang, item_id, channel, stability, difficulty, reps, lapses, last_review_ts, last_review_day, same_day_reps, last_grade)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(user_id, target_lang, item_id, channel) DO UPDATE SET
            stability = excluded.stability,
            difficulty = excluded.difficulty,
            reps = excluded.reps,
            lapses = excluded.lapses,
            last_review_ts = excluded.last_review_ts,
            last_review_day = excluded.last_review_day,
            same_day_reps = excluded.same_day_reps,
            last_grade = excluded.last_grade",
        params![
            user_id,
            target_lang,
            state.item_id,
            state.channel.as_str(),
            state.stability,
            state.difficulty,
            state.reps as i64,
            state.lapses as i64,
            state.last_review_ts,
            state.last_review_day,
            state.same_day_reps as i64,
            state.last_grade as i64,
        ],
    )
    .map_err(|e| format!("Failed to save le_item_state: {e}"))?;
    Ok(())
}

pub fn save_item_states_batch(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    states: &[&ItemMemoryState],
) -> Result<(), String> {
    if states.is_empty() {
        return Ok(());
    }
    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to begin le_item_state batch tx: {e}"))?;
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO le_item_state
                 (user_id, target_lang, item_id, channel, stability, difficulty, reps, lapses, last_review_ts, last_review_day, same_day_reps, last_grade)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(user_id, target_lang, item_id, channel) DO UPDATE SET
                    stability = excluded.stability,
                    difficulty = excluded.difficulty,
                    reps = excluded.reps,
                    lapses = excluded.lapses,
                    last_review_ts = excluded.last_review_ts,
                    last_review_day = excluded.last_review_day,
                    same_day_reps = excluded.same_day_reps,
                    last_grade = excluded.last_grade",
            )
            .map_err(|e| format!("Failed to prepare batch le_item_state: {e}"))?;
        for state in states {
            stmt.execute(params![
                user_id,
                target_lang,
                state.item_id,
                state.channel.as_str(),
                state.stability,
                state.difficulty,
                state.reps as i64,
                state.lapses as i64,
                state.last_review_ts,
                state.last_review_day,
                state.same_day_reps as i64,
                state.last_grade as i64,
            ])
            .map_err(|e| format!("Failed to save batch le_item_state: {e}"))?;
        }
    }
    tx.commit()
        .map_err(|e| format!("Failed to commit batch le_item_state: {e}"))?;
    Ok(())
}

/// Insert initial placement seed states ONLY for items that do not yet have any
/// recorded FSRS memory trace, so re-taking placement never destroys real study history.
pub fn save_item_states_batch_if_missing(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    states: &[&ItemMemoryState],
) -> Result<(), String> {
    if states.is_empty() {
        return Ok(());
    }
    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to begin le_item_state insert-ignore tx: {e}"))?;
    {
        let mut stmt = tx
            .prepare(
                "INSERT OR IGNORE INTO le_item_state
                 (user_id, target_lang, item_id, channel, stability, difficulty, reps, lapses, last_review_ts, last_review_day, same_day_reps, last_grade)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )
            .map_err(|e| format!("Failed to prepare insert-ignore le_item_state: {e}"))?;
        for state in states {
            stmt.execute(params![
                user_id,
                target_lang,
                state.item_id,
                state.channel.as_str(),
                state.stability,
                state.difficulty,
                state.reps as i64,
                state.lapses as i64,
                state.last_review_ts,
                state.last_review_day,
                state.same_day_reps as i64,
                state.last_grade as i64,
            ])
            .map_err(|e| format!("Failed to seed le_item_state: {e}"))?;
        }
    }
    tx.commit()
        .map_err(|e| format!("Failed to commit insert-ignore le_item_state: {e}"))?;
    Ok(())
}

pub fn load_or_init_params(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
) -> Result<UserEngineParams, String> {
    let conn = db.conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT listen_theta, listen_sigma, speak_theta, speak_sigma, stability_scale, decay_scale,
                    daily_goal_minutes, placement_completed, quiet_mode, silent_mode, task_skip_penalty_json,
                    calibration_rmse, updated_ts
             FROM le_params WHERE user_id = ?1 AND target_lang = ?2",
        )
        .map_err(|e| format!("Failed to prepare load le_params: {e}"))?;

    let found = stmt.query_row(params![user_id, target_lang], |row| {
        let skip_json: String = row.get(10)?;
        let skip_map: HashMap<String, f64> = serde_json::from_str(&skip_json).unwrap_or_default();
        Ok(UserEngineParams {
            user_id: user_id.to_string(),
            target_lang: target_lang.to_string(),
            listen_theta: row.get(0)?,
            listen_sigma: row.get(1)?,
            speak_theta: row.get(2)?,
            speak_sigma: row.get(3)?,
            stability_scale: row.get(4)?,
            decay_scale: row.get(5)?,
            daily_goal_minutes: row.get::<_, i64>(6)?.clamp(5, 120) as u32,
            placement_completed: row.get::<_, i64>(7)? != 0,
            quiet_mode: row.get::<_, i64>(8)? != 0,
            silent_mode: row.get::<_, i64>(9)? != 0,
            task_skip_penalty: skip_map,
            calibration_rmse: row.get(11)?,
            updated_ts: row.get(12)?,
        })
    });

    match found {
        Ok(p) => Ok(p),
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            let defaults = UserEngineParams {
                user_id: user_id.to_string(),
                target_lang: target_lang.to_string(),
                ..Default::default()
            };
            drop(stmt);
            drop(conn);
            save_params(db, &defaults)?;
            Ok(defaults)
        }
        Err(e) => Err(format!("Failed to load le_params: {e}")),
    }
}

pub fn save_params(db: &DatabasePool, p: &UserEngineParams) -> Result<(), String> {
    let conn = db.conn()?;
    save_params_conn(&conn, p)
}

fn save_params_conn(conn: &rusqlite::Connection, p: &UserEngineParams) -> Result<(), String> {
    let skip_json = serde_json::to_string(&p.task_skip_penalty).unwrap_or_else(|_| "{}".into());
    conn.execute(
        "INSERT INTO le_params
         (user_id, target_lang, listen_theta, listen_sigma, speak_theta, speak_sigma,
          stability_scale, decay_scale, daily_goal_minutes, placement_completed, quiet_mode, silent_mode,
          task_skip_penalty_json, calibration_rmse, updated_ts)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
         ON CONFLICT(user_id, target_lang) DO UPDATE SET
            listen_theta = excluded.listen_theta,
            listen_sigma = excluded.listen_sigma,
            speak_theta = excluded.speak_theta,
            speak_sigma = excluded.speak_sigma,
            stability_scale = excluded.stability_scale,
            decay_scale = excluded.decay_scale,
            daily_goal_minutes = excluded.daily_goal_minutes,
            placement_completed = excluded.placement_completed,
            quiet_mode = excluded.quiet_mode,
            silent_mode = excluded.silent_mode,
            task_skip_penalty_json = excluded.task_skip_penalty_json,
            calibration_rmse = excluded.calibration_rmse,
            updated_ts = excluded.updated_ts",
        params![
            p.user_id,
            p.target_lang,
            p.listen_theta,
            p.listen_sigma,
            p.speak_theta,
            p.speak_sigma,
            p.stability_scale,
            p.decay_scale,
            p.daily_goal_minutes as i64,
            if p.placement_completed { 1 } else { 0 },
            if p.quiet_mode { 1 } else { 0 },
            if p.silent_mode { 1 } else { 0 },
            skip_json,
            p.calibration_rmse,
            p.updated_ts,
        ],
    )
    .map_err(|e| format!("Failed to save le_params: {e}"))?;
    Ok(())
}

/// Atomically persist new events, updated item memory states, and user engine parameters
/// in a single SQLite transaction.
pub fn commit_task_completion_tx(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    events_to_append: &[EngineEvent],
    states_to_save: &[ItemMemoryState],
    params: &UserEngineParams,
) -> Result<(), String> {
    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to begin task completion tx: {e}"))?;

    for ev in events_to_append {
        tx.execute(
            "INSERT OR IGNORE INTO le_events
             (event_uuid, user_id, target_lang, event_ts, local_date, event_type, session_id,
              task_type, channel, item_id, grade, score, difficulty_b, duration_sec, is_probe, predicted_r, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                ev.event_uuid,
                ev.user_id,
                ev.target_lang,
                ev.event_ts,
                ev.local_date,
                ev.event_type.as_str(),
                ev.session_id,
                ev.task_type.map(|t| t.as_str().to_string()),
                ev.channel.map(|c| c.as_str().to_string()),
                ev.item_id,
                ev.grade.map(|g| g as i64),
                ev.score,
                ev.difficulty_b,
                ev.duration_sec as i64,
                if ev.is_probe { 1 } else { 0 },
                ev.predicted_r,
                ev.payload_json,
            ],
        )
        .map_err(|e| format!("Failed to append le_event in tx: {e}"))?;
    }

    for state in states_to_save {
        tx.execute(
            "INSERT INTO le_item_state
             (user_id, target_lang, item_id, channel, stability, difficulty, reps, lapses, last_review_ts, last_review_day, same_day_reps, last_grade)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(user_id, target_lang, item_id, channel) DO UPDATE SET
                stability = excluded.stability,
                difficulty = excluded.difficulty,
                reps = excluded.reps,
                lapses = excluded.lapses,
                last_review_ts = excluded.last_review_ts,
                last_review_day = excluded.last_review_day,
                same_day_reps = excluded.same_day_reps,
                last_grade = excluded.last_grade",
            params![
                user_id,
                target_lang,
                state.item_id,
                state.channel.as_str(),
                state.stability,
                state.difficulty,
                state.reps as i64,
                state.lapses as i64,
                state.last_review_ts,
                state.last_review_day,
                state.same_day_reps as i64,
                state.last_grade as i64,
            ],
        )
        .map_err(|e| format!("Failed to save le_item_state in tx: {e}"))?;
    }

    save_params_conn(&tx, params)?;
    tx.commit()
        .map_err(|e| format!("Failed to commit task completion tx: {e}"))?;
    Ok(())
}

pub fn append_event(db: &DatabasePool, ev: &EngineEvent) -> Result<(), String> {
    let conn = db.conn()?;
    conn.execute(
        "INSERT OR IGNORE INTO le_events
         (event_uuid, user_id, target_lang, event_ts, local_date, event_type, session_id,
          task_type, channel, item_id, grade, score, difficulty_b, duration_sec, is_probe, predicted_r, payload_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        params![
            ev.event_uuid,
            ev.user_id,
            ev.target_lang,
            ev.event_ts,
            ev.local_date,
            ev.event_type.as_str(),
            ev.session_id,
            ev.task_type.map(|t| t.as_str().to_string()),
            ev.channel.map(|c| c.as_str().to_string()),
            ev.item_id,
            ev.grade.map(|g| g as i64),
            ev.score,
            ev.difficulty_b,
            ev.duration_sec as i64,
            if ev.is_probe { 1 } else { 0 },
            ev.predicted_r,
            ev.payload_json,
        ],
    )
    .map_err(|e| format!("Failed to append le_event: {e}"))?;
    Ok(())
}

pub fn load_events(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
) -> Result<Vec<EngineEvent>, String> {
    let conn = db.conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT event_uuid, user_id, target_lang, event_ts, local_date, event_type, session_id,
                    task_type, channel, item_id, grade, score, difficulty_b, duration_sec, is_probe, predicted_r, payload_json
             FROM le_events WHERE user_id = ?1 AND target_lang = ?2 ORDER BY event_ts ASC, id ASC",
        )
        .map_err(|e| format!("Failed to prepare load_events: {e}"))?;

    let rows = stmt
        .query_map(params![user_id, target_lang], |row| {
            let ev_type_s: String = row.get(5)?;
            let task_s: Option<String> = row.get(7)?;
            let ch_s: Option<String> = row.get(8)?;
            let grade_i: Option<i64> = row.get(10)?;
            Ok(EngineEvent {
                event_uuid: row.get(0)?,
                user_id: row.get(1)?,
                target_lang: row.get(2)?,
                event_ts: row.get(3)?,
                local_date: row.get(4)?,
                event_type: EventType::from_str(&ev_type_s).unwrap_or(EventType::Review),
                session_id: row.get(6)?,
                task_type: task_s.and_then(|s| TaskType::from_str(&s).ok()),
                channel: ch_s.and_then(|s| SkillChannel::from_str(&s).ok()),
                item_id: row.get(9)?,
                grade: grade_i.map(|g| g.clamp(1, 4) as u8),
                score: row.get(11)?,
                difficulty_b: row.get(12)?,
                duration_sec: row.get::<_, i64>(13)?.max(0) as u32,
                is_probe: row.get::<_, i64>(14)? != 0,
                predicted_r: row.get(15)?,
                payload_json: row.get(16)?,
            })
        })
        .map_err(|e| format!("Failed to query le_events: {e}"))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("Failed to map le_event row: {e}"))?);
    }
    Ok(out)
}

pub fn save_daily_snapshot(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    snap: &DailySnapshot,
) -> Result<(), String> {
    let conn = db.conn()?;
    conn.execute(
        "INSERT INTO le_daily_snapshot
         (user_id, target_lang, local_date, listen_level_val, speak_level_val, listen_sigma, speak_sigma,
          study_minutes, effective_gain, saturation_ratio)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(user_id, target_lang, local_date) DO UPDATE SET
            listen_level_val = excluded.listen_level_val,
            speak_level_val = excluded.speak_level_val,
            listen_sigma = excluded.listen_sigma,
            speak_sigma = excluded.speak_sigma,
            study_minutes = excluded.study_minutes,
            effective_gain = excluded.effective_gain,
            saturation_ratio = excluded.saturation_ratio",
        params![
            user_id,
            target_lang,
            snap.local_date,
            snap.listen_level_val,
            snap.speak_level_val,
            snap.listen_sigma,
            snap.speak_sigma,
            snap.study_minutes,
            snap.effective_gain,
            snap.saturation_ratio,
        ],
    )
    .map_err(|e| format!("Failed to save le_daily_snapshot: {e}"))?;
    Ok(())
}

pub fn load_daily_snapshots(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    limit_days: usize,
) -> Result<Vec<DailySnapshot>, String> {
    let conn = db.conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT local_date, listen_level_val, speak_level_val, listen_sigma, speak_sigma,
                    study_minutes, effective_gain, saturation_ratio
             FROM le_daily_snapshot
             WHERE user_id = ?1 AND target_lang = ?2
             ORDER BY local_date DESC LIMIT ?3",
        )
        .map_err(|e| format!("Failed to prepare load_daily_snapshots: {e}"))?;

    let rows = stmt
        .query_map(params![user_id, target_lang, limit_days as i64], |row| {
            Ok(DailySnapshot {
                local_date: row.get(0)?,
                listen_level_val: row.get(1)?,
                speak_level_val: row.get(2)?,
                listen_sigma: row.get(3)?,
                speak_sigma: row.get(4)?,
                study_minutes: row.get(5)?,
                effective_gain: row.get(6)?,
                saturation_ratio: row.get(7)?,
            })
        })
        .map_err(|e| format!("Failed to query le_daily_snapshot: {e}"))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("Failed to map le_daily_snapshot row: {e}"))?);
    }
    out.reverse();
    Ok(out)
}

pub fn load_task_bank(db: &DatabasePool, target_lang: &str) -> Result<Vec<TaskBankEntry>, String> {
    let conn = db.conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT id, target_lang, task_type, channel, cefr_level, difficulty_b, est_duration_sec, target_item_ids_json, source
             FROM le_task_bank WHERE target_lang = ?1",
        )
        .map_err(|e| format!("Failed to prepare load_task_bank: {e}"))?;

    let rows = stmt
        .query_map(params![target_lang], |row| {
            let tt_s: String = row.get(2)?;
            let ch_s: String = row.get(3)?;
            let cefr_s: String = row.get(4)?;
            let ids_json: String = row.get(7)?;
            let target_item_ids: Vec<String> = serde_json::from_str(&ids_json).unwrap_or_default();
            Ok(TaskBankEntry {
                id: row.get(0)?,
                target_lang: row.get(1)?,
                task_type: TaskType::from_str(&tt_s).unwrap_or(TaskType::Flashcard),
                channel: SkillChannel::from_str(&ch_s).unwrap_or(SkillChannel::Listen),
                cefr_level: CefrLevel::from_str(&cefr_s).unwrap_or(CefrLevel::A1),
                difficulty_b: row.get(5)?,
                est_duration_sec: row.get::<_, i64>(6)?.max(10) as u32,
                target_item_ids,
                source: row.get(8)?,
            })
        })
        .map_err(|e| format!("Failed to query le_task_bank: {e}"))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("Failed to map le_task_bank row: {e}"))?);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct ItemDetail {
    pub item: EngineItem,
    pub meta: serde_json::Value,
}

pub fn load_item_details_by_ids(
    db: &DatabasePool,
    target_lang: &str,
    ids: &[String],
) -> Result<Vec<ItemDetail>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let conn = db.conn()?;
    let mut out = Vec::new();
    let mut stmt = conn
        .prepare(
            "SELECT id, target_lang, kind, cefr_level, key_text, display_text, translation_zh, weight, meta_json
             FROM le_items WHERE target_lang = ?1 AND id = ?2",
        )
        .map_err(|e| format!("Failed to prepare load_item_details: {e}"))?;

    for id in ids {
        if let Ok(detail) = stmt.query_row(params![target_lang, id], |row| {
            let kind_s: String = row.get(2)?;
            let cefr_s: String = row.get(3)?;
            let meta_s: String = row.get(8)?;
            let meta: serde_json::Value =
                serde_json::from_str(&meta_s).unwrap_or_else(|_| serde_json::json!({}));
            Ok(ItemDetail {
                item: EngineItem {
                    id: row.get(0)?,
                    target_lang: row.get(1)?,
                    kind: ItemKind::from_str(&kind_s).unwrap_or(ItemKind::Vocab),
                    cefr_level: CefrLevel::from_str(&cefr_s).unwrap_or(CefrLevel::A1),
                    key_text: row.get(4)?,
                    display_text: row.get(5)?,
                    translation_zh: row.get(6)?,
                    weight: row.get(7)?,
                },
                meta,
            })
        }) {
            out.push(detail);
        }
    }
    Ok(out)
}

pub fn load_task_content_by_id(
    db: &DatabasePool,
    task_id: &str,
) -> Result<Option<serde_json::Value>, String> {
    let conn = db.conn()?;
    let content_s: Option<String> = conn
        .query_row(
            "SELECT content_json FROM le_task_bank WHERE id = ?1",
            params![task_id],
            |row| row.get(0),
        )
        .ok();
    match content_s {
        Some(s) => {
            let val: serde_json::Value =
                serde_json::from_str(&s).map_err(|e| format!("Invalid task content_json: {e}"))?;
            Ok(Some(val))
        }
        None => Ok(None),
    }
}

pub fn load_fallback_task_content(
    db: &DatabasePool,
    target_lang: &str,
    task_type: TaskType,
    cefr_level: CefrLevel,
) -> Result<Option<(String, Vec<String>, serde_json::Value)>, String> {
    let conn = db.conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT id, target_item_ids_json, content_json
             FROM le_task_bank
             WHERE target_lang = ?1 AND task_type = ?2
             ORDER BY CASE WHEN cefr_level = ?3 THEN 0 ELSE 1 END, RANDOM()
             LIMIT 1",
        )
        .map_err(|e| format!("Failed to prepare fallback task query: {e}"))?;

    let res = stmt.query_row(
        params![target_lang, task_type.as_str(), cefr_level.as_str()],
        |row| {
            let id: String = row.get(0)?;
            let ids_s: String = row.get(1)?;
            let content_s: String = row.get(2)?;
            let ids: Vec<String> = serde_json::from_str(&ids_s).unwrap_or_default();
            let content: serde_json::Value =
                serde_json::from_str(&content_s).unwrap_or_else(|_| serde_json::json!({}));
            Ok((id, ids, content))
        },
    );
    match res {
        Ok(v) => Ok(Some(v)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(format!("Fallback task query error: {e}")),
    }
}

/// Pure deterministic replay of append-only `le_events` to reconstruct materialized
/// `le_item_state` and `UserEngineParams` from scratch.
pub fn replay_events(
    user_id: &str,
    target_lang: &str,
    events: &[EngineEvent],
) -> (
    HashMap<(String, SkillChannel), ItemMemoryState>,
    UserEngineParams,
) {
    let mut states: HashMap<(String, SkillChannel), ItemMemoryState> = HashMap::new();
    let mut params = UserEngineParams {
        user_id: user_id.to_string(),
        target_lang: target_lang.to_string(),
        ..Default::default()
    };

    let mut daily_mins: HashMap<String, f64> = HashMap::new();
    let mut daily_new: HashMap<String, usize> = HashMap::new();
    let mut probe_obs: Vec<(f64, f64)> = Vec::new();
    let mut last_cal_obs_len = 0usize;

    for ev in events {
        let mins_entry = daily_mins.entry(ev.local_date.clone()).or_insert(0.0);
        let eff = fatigue_efficiency(*mins_entry);
        *mins_entry += (ev.duration_sec as f64) / 60.0;

        match ev.event_type {
            EventType::Review => {
                if let (Some(item_id), Some(ch), Some(grade)) = (&ev.item_id, ev.channel, ev.grade)
                {
                    if let Some(pred_r) = ev.predicted_r {
                        let obs = if grade >= 2 { 1.0 } else { 0.0 };
                        probe_obs.push((pred_r, obs));
                    }
                    let key = (item_id.clone(), ch);
                    let other_ch = match ch {
                        SkillChannel::Listen => SkillChannel::Speak,
                        SkillChannel::Speak => SkillChannel::Listen,
                    };
                    let other_key = (item_id.clone(), other_ch);
                    let prev = states.get(&key).cloned();
                    let other_prev = states.get(&other_key).cloned();
                    let new_count = daily_new.entry(ev.local_date.clone()).or_insert(0);
                    if prev.is_none() {
                        *new_count += 1;
                    }
                    let enc_eff = daily_encoding_efficiency(*new_count);
                    let (next, _) = apply_review_with_context(
                        prev.as_ref(),
                        other_prev.as_ref(),
                        item_id,
                        ch,
                        grade,
                        ev.event_ts,
                        &ev.local_date,
                        &params,
                        eff,
                        enc_eff,
                    );
                    states.insert(key, next);
                    if let Some(transferred) = cross_modal_reinforcement(
                        ch,
                        grade,
                        other_prev.as_ref(),
                        item_id,
                        ev.event_ts,
                        &ev.local_date,
                        &params,
                    ) {
                        states.insert(other_key, transferred);
                    }
                    params.updated_ts = ev.event_ts;
                }
            }
            EventType::TaskOutcome => {
                if let (Some(ch), Some(score), Some(b)) = (ev.channel, ev.score, ev.difficulty_b) {
                    let irt_w = task_irt_weight(ev.task_type, ev.is_probe);
                    match ch {
                        SkillChannel::Listen => {
                            let (nt, ns) = update_irt_theta_for_task(
                                params.listen_theta,
                                params.listen_sigma,
                                b,
                                score,
                                irt_w * eff,
                                ev.is_probe,
                            );
                            params.listen_theta = nt;
                            params.listen_sigma = ns;
                        }
                        SkillChannel::Speak => {
                            let (nt, ns) = update_irt_theta_for_task(
                                params.speak_theta,
                                params.speak_sigma,
                                b,
                                score,
                                irt_w * eff,
                                ev.is_probe,
                            );
                            params.speak_theta = nt;
                            params.speak_sigma = ns;
                        }
                    }
                    if probe_obs.len() >= 15 && probe_obs.len() / 5 != last_cal_obs_len / 5 {
                        let (ns, nd, rmse) = calibrate_memory_params(
                            &probe_obs,
                            params.stability_scale,
                            params.decay_scale,
                        );
                        params.stability_scale = ns;
                        params.decay_scale = nd;
                        params.calibration_rmse = rmse;
                        last_cal_obs_len = probe_obs.len();
                    }
                    params.updated_ts = ev.event_ts;
                }
            }
            EventType::Placement => {
                if let (Some(ch), Some(score), Some(b)) = (ev.channel, ev.score, ev.difficulty_b) {
                    match ch {
                        SkillChannel::Listen => {
                            let (nt, ns) = update_irt_theta(
                                params.listen_theta,
                                params.listen_sigma,
                                b,
                                score,
                                1.0,
                            );
                            params.listen_theta = nt;
                            params.listen_sigma = ns.max(0.30);
                        }
                        SkillChannel::Speak => {
                            let (nt, ns) = update_irt_theta(
                                params.speak_theta,
                                params.speak_sigma,
                                b,
                                score,
                                1.0,
                            );
                            params.speak_theta = nt;
                            params.speak_sigma = ns.max(0.30);
                        }
                    }
                    params.placement_completed = true;
                    params.updated_ts = ev.event_ts;
                }
            }
            EventType::Skip => {}
            EventType::SceneChange => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.payload_json) {
                    if let Some(q) = v.get("quiet_mode").and_then(|x| x.as_bool()) {
                        params.quiet_mode = q;
                    }
                    if let Some(s) = v.get("silent_mode").and_then(|x| x.as_bool()) {
                        params.silent_mode = s;
                    }
                    if let Some(m) = v.get("daily_goal_minutes").and_then(|x| x.as_u64()) {
                        params.daily_goal_minutes = (m as u32).clamp(5, 120);
                    }
                }
            }
        }
    }

    if let Some(last_ev) = events.last() {
        params.task_skip_penalty =
            super::scheduler::compute_decayed_skip_penalties(events, last_ev.event_ts);
    }
    if probe_obs.len() >= 15 && last_cal_obs_len == 0 {
        let (ns, nd, rmse) =
            calibrate_memory_params(&probe_obs, params.stability_scale, params.decay_scale);
        params.stability_scale = ns;
        params.decay_scale = nd;
        params.calibration_rmse = rmse;
    }

    (states, params)
}

/// Rebuild `le_item_state` and `le_params` in SQLite directly from `le_events`.
pub fn rebuild_db_state_from_events(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
) -> Result<(usize, UserEngineParams), String> {
    let events = load_events(db, user_id, target_lang)?;
    let (states, params) = replay_events(user_id, target_lang, &events);

    {
        let mut conn = db.conn()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to start rebuild tx: {e}"))?;
        tx.execute(
            "DELETE FROM le_item_state WHERE user_id = ?1 AND target_lang = ?2",
            params![user_id, target_lang],
        )
        .map_err(|e| format!("Failed to clear le_item_state: {e}"))?;
        tx.commit()
            .map_err(|e| format!("Failed to commit clear le_item_state: {e}"))?;
    }

    for st in states.values() {
        save_item_state(db, user_id, target_lang, st)?;
    }
    save_params(db, &params)?;
    Ok((states.len(), params))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_v26_and_event_replay_roundtrip() {
        let pool = DatabasePool::new_in_memory();
        let items = vec![
            EngineItem {
                id: "es-hola".to_string(),
                target_lang: "es".to_string(),
                kind: ItemKind::Vocab,
                cefr_level: CefrLevel::A1,
                key_text: "hola".to_string(),
                display_text: "hola".to_string(),
                translation_zh: "你好".to_string(),
                weight: 1.0,
            },
            EngineItem {
                id: "es-cafe".to_string(),
                target_lang: "es".to_string(),
                kind: ItemKind::Vocab,
                cefr_level: CefrLevel::A1,
                key_text: "café".to_string(),
                display_text: "café".to_string(),
                translation_zh: "咖啡".to_string(),
                weight: 1.0,
            },
        ];
        upsert_items(&pool, &items).unwrap();
        let loaded = load_items(&pool, "es").unwrap();
        assert_eq!(loaded.len(), 2);

        let events = vec![
            EngineEvent {
                event_uuid: "ev-1".to_string(),
                user_id: "u1".to_string(),
                target_lang: "es".to_string(),
                event_ts: 1_700_000_000,
                local_date: "2026-12-10".to_string(),
                event_type: EventType::Review,
                session_id: Some("s1".to_string()),
                task_type: Some(TaskType::Flashcard),
                channel: Some(SkillChannel::Listen),
                item_id: Some("es-hola".to_string()),
                grade: Some(3),
                score: None,
                difficulty_b: None,
                duration_sec: 20,
                is_probe: false,
                predicted_r: None,
                payload_json: "{}".to_string(),
            },
            EngineEvent {
                event_uuid: "ev-2".to_string(),
                user_id: "u1".to_string(),
                target_lang: "es".to_string(),
                event_ts: 1_700_259_200,
                local_date: "2026-12-13".to_string(),
                event_type: EventType::Review,
                session_id: Some("s2".to_string()),
                task_type: Some(TaskType::Dictation),
                channel: Some(SkillChannel::Listen),
                item_id: Some("es-hola".to_string()),
                grade: Some(4),
                score: None,
                difficulty_b: None,
                duration_sec: 45,
                is_probe: false,
                predicted_r: Some(0.90),
                payload_json: "{}".to_string(),
            },
            EngineEvent {
                event_uuid: "ev-3".to_string(),
                user_id: "u1".to_string(),
                target_lang: "es".to_string(),
                event_ts: 1_700_259_300,
                local_date: "2026-12-13".to_string(),
                event_type: EventType::TaskOutcome,
                session_id: Some("s2".to_string()),
                task_type: Some(TaskType::ListeningComp),
                channel: Some(SkillChannel::Listen),
                item_id: None,
                grade: None,
                score: Some(0.9),
                difficulty_b: Some(-1.8),
                duration_sec: 60,
                is_probe: false,
                predicted_r: None,
                payload_json: "{}".to_string(),
            },
        ];

        for ev in &events {
            append_event(&pool, ev).unwrap();
        }

        let (count, params) = rebuild_db_state_from_events(&pool, "u1", "es").unwrap();
        assert_eq!(count, 1);
        assert!(params.listen_theta > -2.90);

        let states = load_item_states(&pool, "u1", "es").unwrap();
        let hola = states
            .get(&("es-hola".to_string(), SkillChannel::Listen))
            .unwrap();
        assert_eq!(hola.reps, 2);
        assert!(hola.stability > 4.0);
    }
}
