use crate::modules::database::DatabasePool;
use crate::modules::sync::settings::is_sensitive_setting;
use crate::modules::sync::types::*;
use crate::modules::user::get_or_create_user;
use log;
use rusqlite::{params, Transaction};
use std::collections::{HashMap, HashSet};

fn now_sql_timestamp() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn export_sync_payload(db: &DatabasePool) -> Result<SyncPayload, String> {
    let user = get_or_create_user(db)?;
    let conn = db.conn()?;
    let user_id = user.id.clone();

    let users = vec![SyncUserRow {
        nickname: user.nickname,
        avatar: user.avatar,
        native_language: user.native_language,
        country: user.country,
        gender: user.gender,
        birth_year: user.birth_year,
        age_range: user.age_range,
        wizard_completed: user.wizard_completed,
        created_at: user.created_at,
        last_active_date: user.last_active_date,
    }];

    let mut stmt = conn
        .prepare(
            "SELECT target_language, cefr_level, daily_minutes, objective, created_at
             FROM learning_goals WHERE user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let learning_goals = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncLearningGoalRow {
                target_language: row.get(0)?,
                cefr_level: row.get(1)?,
                daily_minutes: row.get(2)?,
                objective: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT uv.word_id, uv.mastery, uv.source, uv.updated_at,
                    vb.word, vb.cefr_level, vb.language, vb.definition_zh, vb.example
             FROM user_vocab uv
             JOIN vocab_bank vb ON vb.id = uv.word_id
             WHERE uv.user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let user_vocab = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncUserVocabRow {
                word_id: row.get(0)?,
                mastery: row.get(1)?,
                source: row.get(2)?,
                updated_at: row.get(3)?,
                word: Some(row.get(4)?),
                cefr_level: Some(row.get(5)?),
                language: Some(row.get(6)?),
                definition_zh: row.get(7)?,
                example: row.get(8)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT date, articles_read, words_learned
             FROM streak_records WHERE user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let streak_records = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncStreakRow {
                date: row.get(0)?,
                articles_read: row.get(1)?,
                words_learned: row.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT id, title, user_profile_json, conversation_summary, message_count,
                    contact_type, target_language, last_message, created_at, updated_at
             FROM chat_sessions WHERE user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let chat_sessions: Vec<SyncChatSessionRow> = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncChatSessionRow {
                id: row.get(0)?,
                title: row.get(1)?,
                user_profile_json: row.get(2)?,
                conversation_summary: row.get(3)?,
                message_count: row.get(4)?,
                contact_type: row.get(5)?,
                target_language: row.get(6)?,
                last_message: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let session_ids: Vec<String> = chat_sessions.iter().map(|s| s.id.clone()).collect();
    let chat_messages = if session_ids.is_empty() {
        Vec::new()
    } else {
        let placeholders = session_ids
            .iter()
            .map(|_| "?")
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT session_id, role, content, created_at
             FROM chat_messages WHERE session_id IN ({placeholders})
             ORDER BY created_at ASC"
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let params: Vec<&dyn rusqlite::ToSql> = session_ids
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();
        let rows = stmt
            .query_map(params.as_slice(), |row| {
                Ok(SyncChatMessageRow {
                    session_id: row.get(0)?,
                    role: row.get(1)?,
                    content: row.get(2)?,
                    created_at: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.filter_map(|r| r.ok()).collect()
    };

    let mut stmt = conn
        .prepare("SELECT key, value FROM app_settings")
        .map_err(|e| e.to_string())?;
    let app_settings = stmt
        .query_map([], |row| {
            let key: String = row.get(0)?;
            let value: String = row.get(1)?;
            Ok((key, value))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .filter(|(key, _)| !is_sensitive_setting(key))
        .map(|(key, value)| SyncSettingRow { key, value })
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT key, name, category, system_prompt, user_prompt_template, updated_at
             FROM prompts",
        )
        .map_err(|e| e.to_string())?;
    let prompts = stmt
        .query_map([], |row| {
            Ok(SyncPromptRow {
                key: row.get(0)?,
                name: row.get(1)?,
                category: row.get(2)?,
                system_prompt: row.get(3)?,
                user_prompt_template: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT pair_key, section_id, stars, best_score, attempts, completed_at, updated_at
             FROM path_section_progress WHERE user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let path_section_progress = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncPathProgressRow {
                pair_key: row.get(0)?,
                section_id: row.get(1)?,
                stars: row.get(2)?,
                best_score: row.get(3)?,
                attempts: row.get(4)?,
                completed_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT id, target_language, cefr_level, local_date, slot, topic, title, body,
                    status, test_correct_count, test_total_count, generated_at
             FROM reading_articles WHERE user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let reading_articles: Vec<SyncReadingArticleRow> = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncReadingArticleRow {
                id: row.get(0)?,
                target_language: row.get(1)?,
                cefr_level: row.get(2)?,
                local_date: row.get(3)?,
                slot: row.get(4)?,
                topic: row.get(5)?,
                title: row.get(6)?,
                body: row.get(7)?,
                status: row.get(8)?,
                test_correct_count: row.get(9)?,
                test_total_count: row.get(10)?,
                generated_at: row.get(11)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    let reading_article_ids: HashSet<i64> = reading_articles.iter().map(|row| row.id).collect();
    let mut stmt = conn
        .prepare(
            "SELECT t.article_id, t.questions_json, t.explanations_json, t.created_at
             FROM reading_tests t
             JOIN reading_articles a ON a.id = t.article_id
             WHERE a.user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let reading_tests = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncReadingTestRow {
                article_id: row.get(0)?,
                questions_json: row.get(1)?,
                explanations_json: row.get(2)?,
                created_at: row.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|row| reading_article_ids.contains(&row.article_id))
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT a.article_id, a.answers_json, a.correct_count, a.total_count, a.completed_at
             FROM reading_test_attempts a
             JOIN reading_articles r ON r.id = a.article_id
             WHERE r.user_id = ?1 AND a.user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let reading_test_attempts = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncReadingTestAttemptRow {
                article_id: row.get(0)?,
                answers_json: row.get(1)?,
                correct_count: row.get(2)?,
                total_count: row.get(3)?,
                completed_at: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|row| reading_article_ids.contains(&row.article_id))
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT id, topic_id, target_lang, native_lang, cefr_level, current_turn,
                    current_ai_text, status, total_turns, retry_count, created_at, completed_at
             FROM speaking_sessions WHERE user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let speaking_sessions: Vec<SyncSpeakingSessionRow> = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncSpeakingSessionRow {
                id: row.get(0)?,
                topic_id: row.get(1)?,
                target_lang: row.get(2)?,
                native_lang: row.get(3)?,
                cefr_level: row.get(4)?,
                current_turn: row.get(5)?,
                current_ai_text: row.get(6)?,
                status: row.get(7)?,
                total_turns: row.get(8)?,
                retry_count: row.get(9)?,
                created_at: row.get(10)?,
                completed_at: row.get(11)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();
    let speaking_session_ids: HashSet<&str> = speaking_sessions
        .iter()
        .map(|row| row.id.as_str())
        .collect();
    let mut stmt = conn
        .prepare(
            "SELECT t.session_id, t.turn_number, t.ai_text, t.user_transcript, t.scores_json,
                    t.total_score, t.used_hint, t.attempt_count, t.created_at
             FROM speaking_turns t
             JOIN speaking_sessions s ON s.id = t.session_id
             WHERE s.user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let speaking_turns = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncSpeakingTurnRow {
                session_id: row.get(0)?,
                turn_number: row.get(1)?,
                ai_text: row.get(2)?,
                user_transcript: row.get(3)?,
                scores_json: row.get(4)?,
                total_score: row.get(5)?,
                used_hint: row.get::<_, i32>(6)? != 0,
                attempt_count: row.get(7)?,
                created_at: row.get(8)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|row| speaking_session_ids.contains(row.session_id.as_str()))
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT target_lang, listen_theta, listen_sigma, speak_theta, speak_sigma,
                    stability_scale, decay_scale, daily_goal_minutes, placement_completed,
                    quiet_mode, silent_mode, task_skip_penalty_json, calibration_rmse, updated_ts
             FROM le_params WHERE user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let le_params = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncLeParamsRow {
                target_lang: row.get(0)?,
                listen_theta: row.get(1)?,
                listen_sigma: row.get(2)?,
                speak_theta: row.get(3)?,
                speak_sigma: row.get(4)?,
                stability_scale: row.get(5)?,
                decay_scale: row.get(6)?,
                daily_goal_minutes: row.get(7)?,
                placement_completed: row.get::<_, i32>(8)? != 0,
                quiet_mode: row.get::<_, i32>(9)? != 0,
                silent_mode: row.get::<_, i32>(10)? != 0,
                task_skip_penalty_json: row.get(11)?,
                calibration_rmse: row.get(12)?,
                updated_ts: row.get(13)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT event_uuid, target_lang, event_ts, local_date, event_type, session_id,
                    task_type, channel, item_id, grade, score, difficulty_b, duration_sec,
                    is_probe, predicted_r, payload_json
             FROM le_events WHERE user_id = ?1 ORDER BY event_ts ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let le_events = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncLeEventRow {
                event_uuid: row.get(0)?,
                target_lang: row.get(1)?,
                event_ts: row.get(2)?,
                local_date: row.get(3)?,
                event_type: row.get(4)?,
                session_id: row.get(5)?,
                task_type: row.get(6)?,
                channel: row.get(7)?,
                item_id: row.get(8)?,
                grade: row.get(9)?,
                score: row.get(10)?,
                difficulty_b: row.get(11)?,
                duration_sec: row.get(12)?,
                is_probe: row.get::<_, i32>(13)? != 0,
                predicted_r: row.get(14)?,
                payload_json: row.get(15)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT target_lang, item_id, channel, stability, difficulty, reps, lapses,
                    last_review_ts, last_review_day, same_day_reps, last_grade
             FROM le_item_state WHERE user_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let le_item_state = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncLeItemStateRow {
                target_lang: row.get(0)?,
                item_id: row.get(1)?,
                channel: row.get(2)?,
                stability: row.get(3)?,
                difficulty: row.get(4)?,
                reps: row.get(5)?,
                lapses: row.get(6)?,
                last_review_ts: row.get(7)?,
                last_review_day: row.get(8)?,
                same_day_reps: row.get(9)?,
                last_grade: row.get(10)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT target_lang, local_date, listen_level_val, speak_level_val,
                    listen_sigma, speak_sigma, study_minutes, effective_gain, saturation_ratio
             FROM le_daily_snapshot WHERE user_id = ?1 ORDER BY local_date ASC",
        )
        .map_err(|e| e.to_string())?;
    let le_daily_snapshot = stmt
        .query_map(params![user_id], |row| {
            Ok(SyncLeDailySnapshotRow {
                target_lang: row.get(0)?,
                local_date: row.get(1)?,
                listen_level_val: row.get(2)?,
                speak_level_val: row.get(3)?,
                listen_sigma: row.get(4)?,
                speak_sigma: row.get(5)?,
                study_minutes: row.get(6)?,
                effective_gain: row.get(7)?,
                saturation_ratio: row.get(8)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    Ok(SyncPayload {
        version: 5,
        users,
        learning_goals,
        user_vocab,
        news_reading_log: Vec::new(),
        streak_records,
        chat_sessions,
        chat_messages,
        app_settings,
        prompts,
        path_section_progress,
        reading_articles,
        reading_tests,
        reading_test_attempts,
        speaking_sessions,
        speaking_turns,
        le_params,
        le_events,
        le_item_state,
        le_daily_snapshot,
    })
}

pub fn import_sync_payload(
    db: &DatabasePool,
    payload: &SyncPayload,
) -> Result<SyncImportReport, String> {
    import_sync_payload_inner(db, payload, false)
}

pub fn import_sync_payload_replace(
    db: &DatabasePool,
    payload: &SyncPayload,
) -> Result<SyncImportReport, String> {
    import_sync_payload_inner(db, payload, true)
}

fn import_sync_payload_inner(
    db: &DatabasePool,
    payload: &SyncPayload,
    replace_local: bool,
) -> Result<SyncImportReport, String> {
    let conn = db.conn()?;
    // Ensure the built-in vocab bank exists before resolving user_vocab rows.
    drop(conn);
    if let Err(e) = crate::modules::vocabulary::import_vocab_bank(db) {
        log::warn!(
            "Vocab bank import before sync restore failed (continuing): {}",
            e
        );
    }

    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to start sync import transaction: {}", e))?;
    // Belt-and-suspenders: row-level resolution should prevent FK violations,
    // but never abort an entire restore because of one stale reference.
    tx.execute_batch("PRAGMA foreign_keys = OFF;")
        .map_err(|e| format!("Failed to relax foreign keys for sync import: {}", e))?;
    let report = import_sync_payload_tx(&tx, payload, replace_local)?;
    tx.execute_batch("PRAGMA foreign_keys = ON;")
        .map_err(|e| format!("Failed to re-enable foreign keys after sync import: {}", e))?;
    tx.commit()
        .map_err(|e| format!("Failed to commit sync import: {}", e))?;
    drop(conn);
    if let Err(e) = crate::modules::vocab_bridge::sync_after_cloud_import(db) {
        log::warn!("Post-import vocab bridge failed (continuing): {}", e);
    }
    Ok(report)
}

struct VocabLookupIndex {
    exact_ids: HashMap<(String, String, String), i32>,
    lower_level_ids: HashMap<(String, String, String), i32>,
    any_ids: HashMap<(String, String), (i32, bool)>,
    all_ids: HashSet<i32>,
}

impl VocabLookupIndex {
    fn build(tx: &Transaction<'_>) -> Result<Self, String> {
        let mut stmt = tx
            .prepare("SELECT id, word, cefr_level, language FROM vocab_bank ORDER BY id ASC")
            .map_err(|e| format!("Failed to index vocab_bank for sync import: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i32>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| format!("Failed to read vocab_bank for sync import: {e}"))?;

        let mut idx = Self {
            exact_ids: HashMap::new(),
            lower_level_ids: HashMap::new(),
            any_ids: HashMap::new(),
            all_ids: HashSet::new(),
        };

        for row in rows.flatten() {
            let (id, word, level, lang) = row;
            let lower = word.to_lowercase();
            let is_graded = level != "D";
            idx.all_ids.insert(id);
            idx.exact_ids
                .entry((lang.clone(), level.clone(), word))
                .or_insert(id);
            idx.lower_level_ids
                .entry((lang.clone(), level, lower.clone()))
                .or_insert(id);
            idx.any_ids
                .entry((lang, lower))
                .and_modify(|entry| {
                    if !entry.1 && is_graded {
                        *entry = (id, true);
                    }
                })
                .or_insert((id, is_graded));
        }

        Ok(idx)
    }

    fn resolve_or_insert(&mut self, tx: &Transaction<'_>, row: &SyncUserVocabRow) -> Option<i32> {
        if let (Some(word), Some(cefr_level), Some(language)) = (
            row.word.as_deref().filter(|s| !s.is_empty()),
            row.cefr_level.as_deref().filter(|s| !s.is_empty()),
            row.language.as_deref().filter(|s| !s.is_empty()),
        ) {
            let lower = word.to_lowercase();
            let lang_s = language.to_string();
            let level_s = cefr_level.to_string();

            let def_zh = row.definition_zh.as_deref().unwrap_or("").trim();
            let example = row.example.as_deref().unwrap_or("").trim();
            let update_gloss_if_empty = |resolved_id: i32| {
                if !def_zh.is_empty() || !example.is_empty() {
                    let _ = tx.execute(
                        "UPDATE vocab_bank
                         SET definition_zh = CASE
                               WHEN TRIM(COALESCE(definition_zh, '')) = '' AND ?1 != '' THEN ?1
                               ELSE definition_zh END,
                             example = CASE
                               WHEN TRIM(COALESCE(example, '')) = '' AND ?2 != '' THEN ?2
                               ELSE example END
                         WHERE id = ?3",
                        params![def_zh, example, resolved_id],
                    );
                }
            };

            if let Some(&id) = self
                .exact_ids
                .get(&(lang_s.clone(), level_s.clone(), word.to_string()))
                .or_else(|| {
                    self.lower_level_ids
                        .get(&(lang_s.clone(), level_s, lower.clone()))
                })
            {
                update_gloss_if_empty(id);
                return Some(id);
            }

            // Cross-level fallback (including old 'D' rows whose word now exists
            // in graded A1..B2 lists) avoids creating duplicate D-level records.
            if let Some(&(id, _)) = self.any_ids.get(&(lang_s.clone(), lower.clone())) {
                update_gloss_if_empty(id);
                return Some(id);
            }

            // Missing on this device: always store under 'D' (Discovered) so
            // graded A1..B2 totals stay consistent with vocabulary.json.
            if tx
                .execute(
                    "INSERT OR IGNORE INTO vocab_bank
                        (word, lemma, cefr_level, language, frequency, definition_zh, example)
                     VALUES (?1, ?1, 'D', ?2, 0, NULLIF(?3, ''), NULLIF(?4, ''))",
                    params![word, language, def_zh, example],
                )
                .is_err()
            {
                return None;
            }

            let inserted_id: i32 = tx
                .query_row(
                    "SELECT id FROM vocab_bank WHERE LOWER(word) = LOWER(?1) AND language = ?2 AND cefr_level = 'D' LIMIT 1",
                    params![word, language],
                    |r| r.get(0),
                )
                .ok()?;

            self.all_ids.insert(inserted_id);
            self.exact_ids
                .entry((lang_s.clone(), "D".to_string(), word.to_string()))
                .or_insert(inserted_id);
            self.lower_level_ids
                .entry((lang_s.clone(), "D".to_string(), lower.clone()))
                .or_insert(inserted_id);
            self.any_ids
                .entry((lang_s, lower))
                .or_insert((inserted_id, false));
            return Some(inserted_id);
        }

        if self.all_ids.contains(&row.word_id) {
            Some(row.word_id)
        } else {
            None
        }
    }
}

fn clear_user_data_for_restore_tx(tx: &Transaction<'_>, user_id: &str) -> Result<(), String> {
    tx.execute(
        "DELETE FROM user_vocab WHERE user_id = ?1",
        params![user_id],
    )
    .map_err(|e| format!("Failed to clear user_vocab for restore: {e}"))?;
    tx.execute(
        "DELETE FROM streak_records WHERE user_id = ?1",
        params![user_id],
    )
    .ok();
    tx.execute(
        "DELETE FROM path_section_progress WHERE user_id = ?1",
        params![user_id],
    )
    .ok();
    tx.execute(
        "DELETE FROM reading_test_attempts WHERE user_id = ?1",
        params![user_id],
    )
    .ok();
    tx.execute(
        "DELETE FROM reading_tests WHERE article_id IN (SELECT id FROM reading_articles WHERE user_id = ?1)",
        params![user_id],
    )
    .ok();
    tx.execute(
        "DELETE FROM reading_articles WHERE user_id = ?1",
        params![user_id],
    )
    .ok();
    tx.execute(
        "DELETE FROM speaking_turns WHERE session_id IN (SELECT id FROM speaking_sessions WHERE user_id = ?1)",
        params![user_id],
    )
    .ok();
    tx.execute(
        "DELETE FROM speaking_sessions WHERE user_id = ?1",
        params![user_id],
    )
    .ok();
    tx.execute(
        "DELETE FROM chat_messages WHERE session_id IN (SELECT id FROM chat_sessions WHERE user_id = ?1)",
        params![user_id],
    )
    .ok();
    tx.execute(
        "DELETE FROM chat_sessions WHERE user_id = ?1",
        params![user_id],
    )
    .ok();
    tx.execute(
        "DELETE FROM le_item_state WHERE user_id = ?1",
        params![user_id],
    )
    .ok();
    tx.execute("DELETE FROM le_events WHERE user_id = ?1", params![user_id])
        .ok();
    tx.execute(
        "DELETE FROM le_daily_snapshot WHERE user_id = ?1",
        params![user_id],
    )
    .ok();
    tx.execute("DELETE FROM le_params WHERE user_id = ?1", params![user_id])
        .ok();
    Ok(())
}

fn import_sync_payload_tx(
    tx: &Transaction<'_>,
    payload: &SyncPayload,
    replace_local: bool,
) -> Result<SyncImportReport, String> {
    let mut report = SyncImportReport::default();
    let local_user_id: String = tx
        .query_row("SELECT id FROM users LIMIT 1", [], |row| row.get(0))
        .map_err(|e| format!("No local user for sync import: {}", e))?;

    if replace_local {
        clear_user_data_for_restore_tx(tx, &local_user_id)?;
    }

    if let Some(remote_user) = payload.users.first() {
        if remote_user.nickname.trim().is_empty() {
            report.skipped();
        } else {
            match tx.execute(
                "UPDATE users SET nickname = ?1, avatar = ?2, native_language = ?3, country = ?4,
                 gender = ?5, birth_year = ?6, age_range = ?7, wizard_completed = ?8,
                 last_active_date = ?9 WHERE id = ?10",
                params![
                    remote_user.nickname,
                    if remote_user.avatar.is_empty() {
                        "😊"
                    } else {
                        &remote_user.avatar
                    },
                    if remote_user.native_language.is_empty() {
                        "zh"
                    } else {
                        &remote_user.native_language
                    },
                    if remote_user.country.is_empty() {
                        "CN"
                    } else {
                        &remote_user.country
                    },
                    remote_user.gender,
                    remote_user.birth_year,
                    remote_user.age_range,
                    if remote_user.wizard_completed { 1 } else { 0 },
                    remote_user.last_active_date,
                    local_user_id,
                ],
            ) {
                Ok(_) => report.imported(),
                Err(e) => {
                    report.skipped();
                    log::warn!("Skipped user profile during sync import: {}", e);
                }
            }
        }
    }

    if !payload.learning_goals.is_empty() {
        tx.execute(
            "DELETE FROM learning_goals WHERE user_id = ?1",
            params![local_user_id],
        )
        .ok();
    }
    for goal in &payload.learning_goals {
        if goal.target_language.trim().is_empty() || goal.cefr_level.trim().is_empty() {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO learning_goals (user_id, target_language, cefr_level, daily_minutes, objective, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                local_user_id,
                goal.target_language,
                goal.cefr_level,
                if goal.daily_minutes > 0 { goal.daily_minutes } else { 15 },
                if goal.objective.is_empty() { "daily_conversation" } else { &goal.objective },
                if goal.created_at.is_empty() { now_sql_timestamp() } else { goal.created_at.clone() },
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped learning goal during sync import: {}", e);
            }
        }
    }

    let mut vocab_index = VocabLookupIndex::build(tx)?;
    let mut vocab_stmt = tx
        .prepare_cached(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(user_id, word_id) DO UPDATE SET
               mastery = excluded.mastery,
               source = excluded.source,
               updated_at = excluded.updated_at
             WHERE
               NOT (
                 user_vocab.mastery >= 2
                 AND excluded.mastery < 2
                 AND COALESCE(excluded.source, '') = 'news_auto'
               )
               AND (
                 excluded.updated_at >= user_vocab.updated_at
                 OR (
                   user_vocab.mastery < 2
                   AND COALESCE(user_vocab.source, '') = 'news_auto'
                   AND excluded.mastery >= 2
                 )
               )",
        )
        .map_err(|e| format!("Failed to prepare user_vocab upsert: {e}"))?;
    let mut vocab_imported = 0usize;
    let mut vocab_skipped = 0usize;
    for row in &payload.user_vocab {
        let Some(local_word_id) = vocab_index.resolve_or_insert(tx, row) else {
            vocab_skipped += 1;
            report.skipped();
            continue;
        };
        match vocab_stmt.execute(params![
            local_user_id,
            local_word_id,
            row.mastery,
            row.source,
            row.updated_at,
        ]) {
            Ok(_) => {
                vocab_imported += 1;
                report.imported();
            }
            Err(e) => {
                vocab_skipped += 1;
                report.skipped();
                log::warn!("Skipped user_vocab row during sync import: {}", e);
            }
        }
    }
    drop(vocab_stmt);
    if vocab_skipped > 0 {
        log::warn!(
            "Sync import user_vocab: imported={}, skipped={}",
            vocab_imported,
            vocab_skipped
        );
    }

    // News content/history is intentionally device-local from payload v4 onward.
    // Legacy rows are decoded for forward compatibility but not restored.

    for row in &payload.streak_records {
        if row.date.trim().is_empty() {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO streak_records (user_id, date, articles_read, words_learned)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(user_id, date) DO UPDATE SET
               articles_read = MAX(streak_records.articles_read, excluded.articles_read),
               words_learned = MAX(streak_records.words_learned, excluded.words_learned)",
            params![
                local_user_id,
                row.date,
                row.articles_read,
                row.words_learned,
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped streak record during sync import: {}", e);
            }
        }
    }

    for row in &payload.path_section_progress {
        if row.pair_key.is_empty() || row.section_id.is_empty() {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO path_section_progress
                (user_id, pair_key, section_id, stars, best_score, attempts, completed_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(user_id, pair_key, section_id) DO UPDATE SET
               stars = MAX(path_section_progress.stars, excluded.stars),
               best_score = MAX(path_section_progress.best_score, excluded.best_score),
               attempts = MAX(path_section_progress.attempts, excluded.attempts),
               completed_at = COALESCE(path_section_progress.completed_at, excluded.completed_at),
               updated_at = excluded.updated_at
             WHERE excluded.updated_at >= path_section_progress.updated_at",
            params![
                local_user_id,
                row.pair_key,
                row.section_id,
                row.stars,
                row.best_score,
                row.attempts,
                row.completed_at,
                row.updated_at,
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped path progress during sync import: {}", e);
            }
        }
    }

    let mut reading_id_map = HashMap::<i64, i64>::new();
    for row in &payload.reading_articles {
        let valid_slot = row.slot == "AM" || row.slot == "PM";
        if row.id <= 0
            || row.target_language.trim().is_empty()
            || row.local_date.trim().is_empty()
            || !valid_slot
            || row.title.trim().is_empty()
            || row.body.trim().is_empty()
        {
            report.skipped();
            continue;
        }
        let status = match row.status.as_str() {
            "read" | "completed" => row.status.as_str(),
            _ => "unread",
        };
        let generated_at = if row.generated_at.is_empty() {
            now_sql_timestamp()
        } else {
            row.generated_at.clone()
        };
        let result = tx.execute(
            "INSERT INTO reading_articles
                (user_id, target_language, cefr_level, local_date, slot, topic, title, body,
                 status, test_correct_count, test_total_count, generated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(user_id, target_language, local_date, slot) DO UPDATE SET
               cefr_level = excluded.cefr_level,
               topic = excluded.topic,
               title = excluded.title,
               body = excluded.body,
               status = excluded.status,
               test_correct_count = excluded.test_correct_count,
               test_total_count = excluded.test_total_count,
               generated_at = excluded.generated_at",
            params![
                local_user_id,
                row.target_language,
                if row.cefr_level.is_empty() {
                    "A1"
                } else {
                    &row.cefr_level
                },
                row.local_date,
                row.slot,
                row.topic,
                row.title,
                row.body,
                status,
                row.test_correct_count,
                row.test_total_count,
                generated_at,
            ],
        );
        if let Err(e) = result {
            report.skipped();
            log::warn!("Skipped daily reading article during sync import: {}", e);
            continue;
        }
        match tx.query_row(
            "SELECT id FROM reading_articles
             WHERE user_id = ?1 AND target_language = ?2 AND local_date = ?3 AND slot = ?4",
            params![local_user_id, row.target_language, row.local_date, row.slot],
            |result| result.get(0),
        ) {
            Ok(local_id) => {
                reading_id_map.insert(row.id, local_id);
                report.imported();
            }
            Err(e) => {
                report.skipped();
                log::warn!("Failed to reconnect daily reading article: {}", e);
            }
        }
    }

    let test_article_ids: HashSet<i64> = payload
        .reading_tests
        .iter()
        .filter_map(|row| reading_id_map.get(&row.article_id).copied())
        .collect();
    for article_id in test_article_ids {
        tx.execute(
            "DELETE FROM reading_tests WHERE article_id = ?1",
            params![article_id],
        )
        .ok();
    }
    for row in &payload.reading_tests {
        let Some(local_article_id) = reading_id_map.get(&row.article_id).copied() else {
            report.skipped();
            continue;
        };
        if serde_json::from_str::<serde_json::Value>(&row.questions_json).is_err() {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO reading_tests
                (article_id, questions_json, explanations_json, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                local_article_id,
                row.questions_json,
                if row.explanations_json.is_empty() {
                    "[]"
                } else {
                    &row.explanations_json
                },
                if row.created_at.is_empty() {
                    now_sql_timestamp()
                } else {
                    row.created_at.clone()
                },
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped daily reading test during sync import: {}", e);
            }
        }
    }

    let attempt_article_ids: HashSet<i64> = payload
        .reading_test_attempts
        .iter()
        .filter_map(|row| reading_id_map.get(&row.article_id).copied())
        .collect();
    for article_id in attempt_article_ids {
        tx.execute(
            "DELETE FROM reading_test_attempts WHERE article_id = ?1 AND user_id = ?2",
            params![article_id, local_user_id],
        )
        .ok();
    }
    for row in &payload.reading_test_attempts {
        let Some(local_article_id) = reading_id_map.get(&row.article_id).copied() else {
            report.skipped();
            continue;
        };
        if serde_json::from_str::<serde_json::Value>(&row.answers_json).is_err() {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO reading_test_attempts
                (article_id, user_id, answers_json, correct_count, total_count, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                local_article_id,
                local_user_id,
                row.answers_json,
                row.correct_count,
                row.total_count,
                if row.completed_at.is_empty() {
                    now_sql_timestamp()
                } else {
                    row.completed_at.clone()
                },
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped daily reading attempt during sync import: {}", e);
            }
        }
    }

    let mut valid_speaking_session_ids = HashSet::<String>::new();
    for row in &payload.speaking_sessions {
        if row.id.trim().is_empty()
            || row.topic_id.trim().is_empty()
            || row.target_lang.trim().is_empty()
        {
            report.skipped();
            continue;
        }
        let status = match row.status.as_str() {
            "completed" => "completed",
            _ => "active",
        };
        match tx.execute(
            "INSERT INTO speaking_sessions
                (id, user_id, topic_id, target_lang, native_lang, cefr_level, current_turn,
                 current_ai_text, status, total_turns, retry_count, created_at, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO UPDATE SET
               user_id = excluded.user_id,
               topic_id = excluded.topic_id,
               target_lang = excluded.target_lang,
               native_lang = excluded.native_lang,
               cefr_level = excluded.cefr_level,
               current_turn = excluded.current_turn,
               current_ai_text = excluded.current_ai_text,
               status = excluded.status,
               total_turns = excluded.total_turns,
               retry_count = excluded.retry_count,
               completed_at = excluded.completed_at",
            params![
                row.id,
                local_user_id,
                row.topic_id,
                row.target_lang,
                if row.native_lang.is_empty() {
                    "zh"
                } else {
                    &row.native_lang
                },
                if row.cefr_level.is_empty() {
                    "A1"
                } else {
                    &row.cefr_level
                },
                row.current_turn.max(1),
                row.current_ai_text,
                status,
                row.total_turns.max(1),
                row.retry_count.max(0),
                if row.created_at.is_empty() {
                    now_sql_timestamp()
                } else {
                    row.created_at.clone()
                },
                row.completed_at,
            ],
        ) {
            Ok(_) => {
                valid_speaking_session_ids.insert(row.id.clone());
                report.imported();
            }
            Err(e) => {
                report.skipped();
                log::warn!("Skipped speaking session during sync import: {}", e);
            }
        }
    }

    let turn_session_ids: HashSet<&str> = payload
        .speaking_turns
        .iter()
        .filter(|row| valid_speaking_session_ids.contains(&row.session_id))
        .map(|row| row.session_id.as_str())
        .collect();
    for session_id in turn_session_ids {
        tx.execute(
            "DELETE FROM speaking_turns WHERE session_id = ?1",
            params![session_id],
        )
        .ok();
    }
    for row in &payload.speaking_turns {
        if !valid_speaking_session_ids.contains(&row.session_id)
            || row.turn_number <= 0
            || row.user_transcript.trim().is_empty()
        {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO speaking_turns
                (session_id, turn_number, ai_text, user_transcript, scores_json, total_score,
                 used_hint, attempt_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                row.session_id,
                row.turn_number,
                row.ai_text,
                row.user_transcript,
                if row.scores_json.is_empty() {
                    "{}"
                } else {
                    &row.scores_json
                },
                row.total_score,
                if row.used_hint { 1 } else { 0 },
                row.attempt_count.max(1),
                if row.created_at.is_empty() {
                    now_sql_timestamp()
                } else {
                    row.created_at.clone()
                },
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped speaking turn during sync import: {}", e);
            }
        }
    }

    let remote_session_ids: HashSet<String> = payload
        .chat_sessions
        .iter()
        .filter(|s| !s.id.is_empty())
        .map(|s| s.id.clone())
        .collect();
    if !remote_session_ids.is_empty() {
        let placeholders = remote_session_ids
            .iter()
            .map(|_| "?")
            .collect::<Vec<_>>()
            .join(", ");
        let params: Vec<&dyn rusqlite::ToSql> = remote_session_ids
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();
        let delete_messages =
            format!("DELETE FROM chat_messages WHERE session_id IN ({placeholders})");
        tx.execute(&delete_messages, params.as_slice()).ok();
        let delete_sessions = format!("DELETE FROM chat_sessions WHERE id IN ({placeholders})");
        tx.execute(&delete_sessions, params.as_slice()).ok();
    }

    for session in &payload.chat_sessions {
        if session.id.trim().is_empty() || session.target_language.trim().is_empty() {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO chat_sessions (id, user_id, title, user_profile_json, conversation_summary,
             message_count, contact_type, target_language, last_message, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                session.id,
                local_user_id,
                if session.title.is_empty() { "新对话" } else { &session.title },
                if session.user_profile_json.is_empty() { "{}" } else { &session.user_profile_json },
                session.conversation_summary,
                session.message_count,
                if session.contact_type.is_empty() { "amiga" } else { &session.contact_type },
                session.target_language,
                session.last_message,
                if session.created_at.is_empty() { now_sql_timestamp() } else { session.created_at.clone() },
                if session.updated_at.is_empty() { now_sql_timestamp() } else { session.updated_at.clone() },
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped chat session during sync import: {}", e);
            }
        }
    }

    for message in &payload.chat_messages {
        if !remote_session_ids.contains(&message.session_id)
            || !matches!(message.role.as_str(), "user" | "assistant" | "system")
            || message.content.is_empty()
        {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO chat_messages (session_id, role, content, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                message.session_id,
                message.role,
                message.content,
                if message.created_at.is_empty() {
                    now_sql_timestamp()
                } else {
                    message.created_at.clone()
                },
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped chat message during sync import: {}", e);
            }
        }
    }

    for setting in &payload.app_settings {
        if setting.key.trim().is_empty() || is_sensitive_setting(&setting.key) {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![setting.key, setting.value],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped app setting during sync import: {}", e);
            }
        }
    }

    for prompt in &payload.prompts {
        if prompt.key.trim().is_empty() || prompt.system_prompt.trim().is_empty() {
            report.skipped();
            continue;
        }
        match tx.execute(
            "INSERT INTO prompts (key, name, category, system_prompt, user_prompt_template, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(key) DO UPDATE SET
               name = excluded.name,
               category = excluded.category,
               system_prompt = excluded.system_prompt,
               user_prompt_template = excluded.user_prompt_template,
               updated_at = excluded.updated_at",
            params![
                prompt.key,
                prompt.name,
                prompt.category,
                prompt.system_prompt,
                prompt.user_prompt_template,
                if prompt.updated_at.is_empty() { now_sql_timestamp() } else { prompt.updated_at.clone() },
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped prompt during sync import: {}", e);
            }
        }
    }

    for row in &payload.le_params {
        if row.target_lang.trim().is_empty() {
            report.skipped();
            continue;
        }
        let skip_json = if row.task_skip_penalty_json.trim().is_empty() {
            "{}".to_string()
        } else {
            row.task_skip_penalty_json.clone()
        };
        let daily_goal = if row.daily_goal_minutes > 0 {
            row.daily_goal_minutes.clamp(5, 120)
        } else {
            20
        };
        match tx.execute(
            "INSERT INTO le_params
                (user_id, target_lang, listen_theta, listen_sigma, speak_theta, speak_sigma,
                 stability_scale, decay_scale, daily_goal_minutes, placement_completed,
                 quiet_mode, silent_mode, task_skip_penalty_json, calibration_rmse, updated_ts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(user_id, target_lang) DO UPDATE SET
               listen_theta = CASE
                 WHEN excluded.placement_completed > le_params.placement_completed
                   OR (excluded.placement_completed = le_params.placement_completed AND excluded.updated_ts >= le_params.updated_ts)
                 THEN excluded.listen_theta ELSE le_params.listen_theta END,
               listen_sigma = CASE
                 WHEN excluded.placement_completed > le_params.placement_completed
                   OR (excluded.placement_completed = le_params.placement_completed AND excluded.updated_ts >= le_params.updated_ts)
                 THEN excluded.listen_sigma ELSE le_params.listen_sigma END,
               speak_theta = CASE
                 WHEN excluded.placement_completed > le_params.placement_completed
                   OR (excluded.placement_completed = le_params.placement_completed AND excluded.updated_ts >= le_params.updated_ts)
                 THEN excluded.speak_theta ELSE le_params.speak_theta END,
               speak_sigma = CASE
                 WHEN excluded.placement_completed > le_params.placement_completed
                   OR (excluded.placement_completed = le_params.placement_completed AND excluded.updated_ts >= le_params.updated_ts)
                 THEN excluded.speak_sigma ELSE le_params.speak_sigma END,
               stability_scale = CASE
                 WHEN excluded.placement_completed > le_params.placement_completed
                   OR (excluded.placement_completed = le_params.placement_completed AND excluded.updated_ts >= le_params.updated_ts)
                 THEN excluded.stability_scale ELSE le_params.stability_scale END,
               decay_scale = CASE
                 WHEN excluded.placement_completed > le_params.placement_completed
                   OR (excluded.placement_completed = le_params.placement_completed AND excluded.updated_ts >= le_params.updated_ts)
                 THEN excluded.decay_scale ELSE le_params.decay_scale END,
               calibration_rmse = CASE
                 WHEN excluded.placement_completed > le_params.placement_completed
                   OR (excluded.placement_completed = le_params.placement_completed AND excluded.updated_ts >= le_params.updated_ts)
                 THEN excluded.calibration_rmse ELSE le_params.calibration_rmse END,
               task_skip_penalty_json = CASE
                 WHEN excluded.updated_ts >= le_params.updated_ts
                 THEN excluded.task_skip_penalty_json ELSE le_params.task_skip_penalty_json END,
               daily_goal_minutes = CASE
                 WHEN excluded.updated_ts >= le_params.updated_ts
                 THEN excluded.daily_goal_minutes ELSE le_params.daily_goal_minutes END,
               quiet_mode = CASE
                 WHEN excluded.updated_ts >= le_params.updated_ts
                 THEN excluded.quiet_mode ELSE le_params.quiet_mode END,
               silent_mode = CASE
                 WHEN excluded.updated_ts >= le_params.updated_ts
                 THEN excluded.silent_mode ELSE le_params.silent_mode END,
               placement_completed = MAX(le_params.placement_completed, excluded.placement_completed),
               updated_ts = MAX(le_params.updated_ts, excluded.updated_ts)",
            params![
                local_user_id,
                row.target_lang,
                row.listen_theta,
                row.listen_sigma,
                row.speak_theta,
                row.speak_sigma,
                row.stability_scale,
                row.decay_scale,
                daily_goal,
                if row.placement_completed { 1 } else { 0 },
                if row.quiet_mode { 1 } else { 0 },
                if row.silent_mode { 1 } else { 0 },
                skip_json,
                row.calibration_rmse,
                row.updated_ts,
            ],
        ) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped le_params row during sync import: {}", e);
            }
        }
    }

    let mut le_event_stmt = tx
        .prepare_cached(
            "INSERT OR IGNORE INTO le_events
                (event_uuid, user_id, target_lang, event_ts, local_date, event_type, session_id,
                 task_type, channel, item_id, grade, score, difficulty_b, duration_sec,
                 is_probe, predicted_r, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        )
        .map_err(|e| format!("Failed to prepare le_events import: {e}"))?;
    for row in &payload.le_events {
        let valid_type = matches!(
            row.event_type.as_str(),
            "review" | "task_outcome" | "placement" | "skip" | "scene_change"
        );
        let valid_channel = row
            .channel
            .as_deref()
            .is_none_or(|c| matches!(c, "listen" | "speak"));
        if row.event_uuid.trim().is_empty()
            || row.target_lang.trim().is_empty()
            || row.local_date.trim().is_empty()
            || !valid_type
            || !valid_channel
        {
            report.skipped();
            continue;
        }
        let payload_json = if row.payload_json.trim().is_empty() {
            "{}".to_string()
        } else {
            row.payload_json.clone()
        };
        match le_event_stmt.execute(params![
            row.event_uuid,
            local_user_id,
            row.target_lang,
            row.event_ts,
            row.local_date,
            row.event_type,
            row.session_id,
            row.task_type,
            row.channel,
            row.item_id,
            row.grade,
            row.score,
            row.difficulty_b,
            row.duration_sec.max(0),
            if row.is_probe { 1 } else { 0 },
            row.predicted_r,
            payload_json,
        ]) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped le_events row during sync import: {}", e);
            }
        }
    }
    drop(le_event_stmt);

    let mut le_state_stmt = tx
        .prepare_cached(
            "INSERT INTO le_item_state
                (user_id, target_lang, item_id, channel, stability, difficulty, reps, lapses,
                 last_review_ts, last_review_day, same_day_reps, last_grade)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(user_id, target_lang, item_id, channel) DO UPDATE SET
               stability = excluded.stability,
               difficulty = excluded.difficulty,
               reps = excluded.reps,
               lapses = excluded.lapses,
               last_review_ts = excluded.last_review_ts,
               last_review_day = excluded.last_review_day,
               same_day_reps = excluded.same_day_reps,
               last_grade = excluded.last_grade
             WHERE excluded.last_review_ts > le_item_state.last_review_ts
                OR (excluded.last_review_ts = le_item_state.last_review_ts AND excluded.reps >= le_item_state.reps)",
        )
        .map_err(|e| format!("Failed to prepare le_item_state import: {e}"))?;
    for row in &payload.le_item_state {
        if row.target_lang.trim().is_empty()
            || row.item_id.trim().is_empty()
            || !matches!(row.channel.as_str(), "listen" | "speak")
        {
            report.skipped();
            continue;
        }
        match le_state_stmt.execute(params![
            local_user_id,
            row.target_lang,
            row.item_id,
            row.channel,
            row.stability,
            row.difficulty,
            row.reps.max(0),
            row.lapses.max(0),
            row.last_review_ts,
            row.last_review_day,
            row.same_day_reps.max(0),
            row.last_grade.clamp(1, 4),
        ]) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped le_item_state row during sync import: {}", e);
            }
        }
    }
    drop(le_state_stmt);

    let mut le_snap_stmt = tx
        .prepare_cached(
            "INSERT INTO le_daily_snapshot
                (user_id, target_lang, local_date, listen_level_val, speak_level_val,
                 listen_sigma, speak_sigma, study_minutes, effective_gain, saturation_ratio)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(user_id, target_lang, local_date) DO UPDATE SET
               listen_level_val = excluded.listen_level_val,
               speak_level_val = excluded.speak_level_val,
               listen_sigma = excluded.listen_sigma,
               speak_sigma = excluded.speak_sigma,
               study_minutes = excluded.study_minutes,
               effective_gain = excluded.effective_gain,
               saturation_ratio = excluded.saturation_ratio
             WHERE excluded.study_minutes > le_daily_snapshot.study_minutes
                OR (excluded.study_minutes = le_daily_snapshot.study_minutes
                    AND excluded.effective_gain >= le_daily_snapshot.effective_gain)",
        )
        .map_err(|e| format!("Failed to prepare le_daily_snapshot import: {e}"))?;
    for row in &payload.le_daily_snapshot {
        if row.target_lang.trim().is_empty() || row.local_date.trim().is_empty() {
            report.skipped();
            continue;
        }
        match le_snap_stmt.execute(params![
            local_user_id,
            row.target_lang,
            row.local_date,
            row.listen_level_val,
            row.speak_level_val,
            row.listen_sigma,
            row.speak_sigma,
            row.study_minutes,
            row.effective_gain,
            row.saturation_ratio,
        ]) {
            Ok(_) => report.imported(),
            Err(e) => {
                report.skipped();
                log::warn!("Skipped le_daily_snapshot row during sync import: {}", e);
            }
        }
    }
    drop(le_snap_stmt);

    Ok(report)
}
