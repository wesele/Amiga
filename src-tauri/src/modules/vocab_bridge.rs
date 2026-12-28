use std::collections::HashSet;

use chrono::Local;
use rusqlite::{params, OptionalExtension};

use crate::modules::database::DatabasePool;
use crate::modules::user::get_or_create_user;

const BRIDGE_SETTING_KEY: &str = "vocab_engine_bridge_v6";
const DISCOVERED_ID_PREFIX: &str = "es-vocab-d-";
const DEFAULT_PRIOR_LISTEN_STABILITY: f64 = 8.0;
const DEFAULT_PRIOR_SPEAK_STABILITY: f64 = 4.0;
const DUE_DISCOVERED_STABILITY: f64 = 0.6;
const MASTERED_ENGINE_STABILITY_THRESHOLD: f64 = 6.0;

fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Deterministic `le_items.id` for user-discovered / supplemental Spanish vocab.
pub fn discovered_le_item_id(word: &str) -> String {
    let normalized = word.trim().to_lowercase();
    let ascii_slug: String = normalized
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(24)
        .collect();
    let slug = if ascii_slug.is_empty() {
        "word"
    } else {
        ascii_slug.as_str()
    };
    let hash = fnv1a_hex(&normalized);
    format!("{DISCOVERED_ID_PREFIX}{slug}-{}", &hash[..8])
}

fn map_vocab_cefr_for_le(cefr: &str) -> &'static str {
    match cefr.trim().to_uppercase().as_str() {
        "A1" => "A1",
        "A2" => "A2",
        "B1" => "B1",
        "B2" => "B2",
        "C1" => "C1",
        "C2" => "C2",
        _ => "B1",
    }
}

fn find_matching_le_item_id(
    conn: &rusqlite::Connection,
    target_lang: &str,
    word: &str,
) -> Option<String> {
    conn.query_row(
        "SELECT id FROM le_items
         WHERE target_lang = ?1 AND kind = 'vocab'
           AND (LOWER(key_text) = LOWER(?2) OR LOWER(display_text) = LOWER(?2))
         ORDER BY CASE WHEN weight > 0 THEN 0 ELSE 1 END, id ASC
         LIMIT 1",
        params![target_lang, word.trim()],
        |row| row.get(0),
    )
    .optional()
    .ok()
    .flatten()
}

fn ensure_discovered_le_item(
    conn: &rusqlite::Connection,
    word: &str,
    vocab_cefr: &str,
    definition_zh: &str,
    example: &str,
) -> Result<String, String> {
    let trimmed = word.trim();
    let normalized = trimmed.to_lowercase();
    if let Some(existing_id) = find_matching_le_item_id(conn, "es", trimmed) {
        if !definition_zh.trim().is_empty() {
            let _ = conn.execute(
                "UPDATE le_items
                 SET translation_zh = CASE
                   WHEN TRIM(COALESCE(translation_zh, '')) = '' THEN ?1
                   ELSE translation_zh END
                 WHERE id = ?2",
                params![definition_zh.trim(), existing_id],
            );
        }
        return Ok(existing_id);
    }

    let id = discovered_le_item_id(trimmed);
    let cefr = map_vocab_cefr_for_le(vocab_cefr);
    let meta = serde_json::json!({
        "source": "vocab_discovered",
        "vocab_cefr": vocab_cefr,
        "example_es": example.trim(),
        "example_zh": "",
    })
    .to_string();

    conn.execute(
        "INSERT INTO le_items
            (id, target_lang, kind, cefr_level, key_text, display_text, translation_zh, weight, meta_json)
         VALUES (?1, 'es', 'vocab', ?2, ?3, ?4, ?5, 0.0, ?6)
         ON CONFLICT(target_lang, kind, key_text) DO UPDATE SET
            translation_zh = CASE
              WHEN TRIM(COALESCE(le_items.translation_zh, '')) = '' AND TRIM(excluded.translation_zh) != ''
              THEN excluded.translation_zh ELSE le_items.translation_zh END",
        params![
            id,
            cefr,
            normalized,
            trimmed,
            definition_zh.trim(),
            meta
        ],
    )
    .map_err(|e| format!("Failed to upsert supplemental le_item '{}': {e}", trimmed))?;

    find_matching_le_item_id(conn, "es", trimmed).ok_or_else(|| {
        format!(
            "Inserted supplemental le_item '{}' could not be resolved",
            trimmed
        )
    })
}

fn seed_channel_from_vocab_mastery(
    conn: &rusqlite::Connection,
    user_id: &str,
    item_id: &str,
    channel: &str,
    mastery: i32,
    source: &str,
    now_ts: i64,
    today_str: &str,
) -> Result<(), String> {
    let existing: Option<(f64, i64)> = conn
        .query_row(
            "SELECT stability, reps FROM le_item_state
             WHERE user_id = ?1 AND target_lang = 'es' AND item_id = ?2 AND channel = ?3",
            params![user_id, item_id, channel],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| format!("Failed to check le_item_state: {e}"))?;

    if mastery >= 2 {
        let target_stability = if channel == "listen" {
            DEFAULT_PRIOR_LISTEN_STABILITY
        } else {
            DEFAULT_PRIOR_SPEAK_STABILITY
        };
        let target_diff = if channel == "listen" { 4.5 } else { 5.0 };
        let target_reps = if channel == "listen" { 2 } else { 1 };
        let should_upsert = match existing {
            None => true,
            Some((st, reps)) => reps <= 1 && st < target_stability,
        };
        if should_upsert {
            conn.execute(
                "INSERT INTO le_item_state
                    (user_id, target_lang, item_id, channel, stability, difficulty, reps, lapses,
                     last_review_ts, last_review_day, same_day_reps, last_grade)
                 VALUES (?1, 'es', ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, 0, 3)
                 ON CONFLICT(user_id, target_lang, item_id, channel) DO UPDATE SET
                   stability = MAX(le_item_state.stability, excluded.stability),
                   reps = MAX(le_item_state.reps, excluded.reps),
                   last_review_ts = MAX(le_item_state.last_review_ts, excluded.last_review_ts),
                   last_review_day = excluded.last_review_day,
                   last_grade = 3",
                params![
                    user_id,
                    item_id,
                    channel,
                    target_stability,
                    target_diff,
                    target_reps,
                    now_ts,
                    today_str
                ],
            )
            .map_err(|e| format!("Failed to sync mastered vocab to le_item_state: {e}"))?;
        }
    } else if mastery == 1 && source != "news_auto" {
        let due_dt = Local::now() - chrono::Duration::days(2);
        let due_ts = due_dt.timestamp();
        let due_day = due_dt.date_naive().format("%Y-%m-%d").to_string();
        let explicit_mark = matches!(
            source,
            "vocab_review" | "reading" | "soulmate_chat" | "soulmate_story"
        );
        match existing {
            None => {
                conn.execute(
                    "INSERT INTO le_item_state
                        (user_id, target_lang, item_id, channel, stability, difficulty, reps, lapses,
                         last_review_ts, last_review_day, same_day_reps, last_grade)
                     VALUES (?1, 'es', ?2, ?3, ?4, 6.0, 1, 0, ?5, ?6, 0, 2)",
                    params![
                        user_id,
                        item_id,
                        channel,
                        DUE_DISCOVERED_STABILITY,
                        due_ts,
                        due_day
                    ],
                )
                .map_err(|e| format!("Failed to seed due le_item_state: {e}"))?;
            }
            Some((st, reps)) if explicit_mark && reps <= 2 && st > 1.2 => {
                // User explicitly marked this word unfamiliar in Vocab/Reading: bring it due for review.
                conn.execute(
                    "UPDATE le_item_state
                     SET stability = ?1, last_review_ts = MIN(last_review_ts, ?2),
                         last_review_day = ?3, last_grade = 2
                     WHERE user_id = ?4 AND target_lang = 'es' AND item_id = ?5 AND channel = ?6",
                    params![
                        DUE_DISCOVERED_STABILITY,
                        due_ts,
                        due_day,
                        user_id,
                        item_id,
                        channel
                    ],
                )
                .map_err(|e| format!("Failed to mark le_item_state due: {e}"))?;
            }
            _ => {}
        }
    }

    Ok(())
}

/// Bridge a single `vocab_bank` / `user_vocab` update into Scientific Learning (`le_items` + `le_item_state`).
pub fn sync_word_mastery_to_engine(
    db: &DatabasePool,
    user_id: &str,
    word_id: i32,
    mastery: i32,
    source: &str,
) -> Result<(), String> {
    if mastery <= 0 || source == "learning_engine" {
        return Ok(());
    }

    let conn = db.conn()?;
    let word_row: Option<(String, String, String, String, String)> = conn
        .query_row(
            "SELECT word, cefr_level, language, COALESCE(definition_zh, ''), COALESCE(example, '')
             FROM vocab_bank WHERE id = ?1",
            params![word_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()
        .map_err(|e| format!("Failed to load vocab_bank row {word_id}: {e}"))?;

    let Some((word, cefr_level, language, definition_zh, example)) = word_row else {
        return Ok(());
    };
    if language != "es" {
        return Ok(());
    }

    sync_word_fields_to_engine_conn(
        &conn,
        user_id,
        &word,
        &cefr_level,
        &definition_zh,
        &example,
        mastery,
        source,
    )
}

#[allow(clippy::too_many_arguments)]
fn sync_word_fields_to_engine_conn(
    conn: &rusqlite::Connection,
    user_id: &str,
    word: &str,
    cefr_level: &str,
    definition_zh: &str,
    example: &str,
    mastery: i32,
    source: &str,
) -> Result<(), String> {
    if mastery <= 0 || source == "learning_engine" || word.trim().is_empty() {
        return Ok(());
    }

    // Never turn passive `news_auto` background scans into active engine items when unmastered.
    if mastery < 2 && source == "news_auto" {
        return Ok(());
    }

    let item_id = if let Some(existing_id) = find_matching_le_item_id(conn, "es", word) {
        if !definition_zh.trim().is_empty() {
            let _ = conn.execute(
                "UPDATE le_items
                 SET translation_zh = CASE
                   WHEN TRIM(COALESCE(translation_zh, '')) = '' THEN ?1
                   ELSE translation_zh END
                 WHERE id = ?2",
                params![definition_zh.trim(), existing_id],
            );
        }
        existing_id
    } else if !definition_zh.trim().is_empty() {
        ensure_discovered_le_item(conn, word, cefr_level, definition_zh, example)?
    } else {
        // No translation yet and not in built-in PCIC bank: wait until dictionary lookup saves definition_zh.
        return Ok(());
    };

    let now_dt = Local::now();
    let now_ts = now_dt.timestamp();
    let today_str = now_dt.date_naive().format("%Y-%m-%d").to_string();

    for channel in ["listen", "speak"] {
        seed_channel_from_vocab_mastery(
            conn, user_id, &item_id, channel, mastery, source, now_ts, &today_str,
        )?;
    }

    Ok(())
}

/// Persist a word's Chinese translation onto `vocab_bank.definition_zh` (and `example`)
/// and immediately bridge any tracked `user_vocab` record into `le_items` / `le_item_state`.
pub fn persist_word_translation(
    db: &DatabasePool,
    word: &str,
    source_lang: &str,
    native_lang: &str,
    translation: &str,
    example: &str,
) -> Result<bool, String> {
    let trimmed_word = word.trim();
    let trimmed_tr = translation.trim();
    if source_lang != "es"
        || native_lang != "zh"
        || trimmed_word.is_empty()
        || trimmed_tr.is_empty()
    {
        return Ok(false);
    }

    let conn = db.conn()?;
    let updated_vocab = conn
        .execute(
            "UPDATE vocab_bank
             SET definition_zh = CASE
                   WHEN TRIM(COALESCE(definition_zh, '')) = '' THEN ?1
                   ELSE definition_zh END,
                 example = CASE
                   WHEN TRIM(COALESCE(example, '')) = '' AND ?2 != '' THEN ?2
                   ELSE example END
             WHERE language = ?3 AND LOWER(word) = LOWER(?4)",
            params![trimmed_tr, example.trim(), source_lang, trimmed_word],
        )
        .unwrap_or(0);

    let updated_le = conn
        .execute(
            "UPDATE le_items
             SET translation_zh = CASE
                   WHEN TRIM(COALESCE(translation_zh, '')) = '' THEN ?1
                   ELSE translation_zh END
             WHERE target_lang = ?2 AND kind = 'vocab'
               AND (LOWER(key_text) = LOWER(?3) OR LOWER(display_text) = LOWER(?3))",
            params![trimmed_tr, source_lang, trimmed_word],
        )
        .unwrap_or(0);

    // If the user has an existing tracked vocab entry (not `news_auto`) that lacked a translation before,
    // materialize its `le_items` + `le_item_state` entry now.
    let mut stmt = conn
        .prepare(
            "SELECT uv.user_id, vb.cefr_level, COALESCE(vb.definition_zh, ''), COALESCE(vb.example, ''),
                    uv.mastery, COALESCE(uv.source, '')
             FROM user_vocab uv
             JOIN vocab_bank vb ON vb.id = uv.word_id
             WHERE vb.language = ?1 AND LOWER(vb.word) = LOWER(?2)
               AND (uv.mastery >= 2 OR COALESCE(uv.source, '') != 'news_auto')",
        )
        .map_err(|e| format!("Failed to query user_vocab after translation: {e}"))?;

    let rows: Vec<(String, String, String, String, i32, String)> = stmt
        .query_map(params![source_lang, trimmed_word], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .map_err(|e| format!("Failed to map user_vocab after translation: {e}"))?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);

    let bridged = !rows.is_empty();
    for (uid, cefr, def_zh, ex, mastery, src) in rows {
        let resolved_def = if def_zh.trim().is_empty() {
            trimmed_tr
        } else {
            def_zh.as_str()
        };
        let resolved_ex = if ex.trim().is_empty() {
            example.trim()
        } else {
            ex.as_str()
        };
        sync_word_fields_to_engine_conn(
            &conn,
            &uid,
            trimmed_word,
            &cefr,
            resolved_def,
            resolved_ex,
            mastery,
            &src,
        )?;
    }

    Ok(updated_vocab > 0 || updated_le > 0 || bridged)
}

/// Bridge Scientific Learning `vocab` outcomes back to `vocab_bank` / `user_vocab`.
pub fn sync_engine_outcomes_to_vocab(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    item_ids: &[String],
    allow_downgrade: bool,
) -> Result<usize, String> {
    if target_lang != "es" || item_ids.is_empty() {
        return Ok(0);
    }

    let conn = db.conn()?;
    sync_engine_item_ids_to_vocab_conn(&conn, user_id, target_lang, item_ids, allow_downgrade)
}

/// Bridge all `le_item_state` (`kind = 'vocab'`) items for `(user_id, target_lang)` into `user_vocab`.
pub fn sync_all_engine_states_to_vocab(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
    allow_downgrade: bool,
) -> Result<usize, String> {
    if target_lang != "es" {
        return Ok(0);
    }
    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to start engine->vocab tx: {e}"))?;
    let count = sync_all_engine_states_to_vocab_conn(&tx, user_id, target_lang, allow_downgrade)?;
    tx.commit()
        .map_err(|e| format!("Failed to commit engine->vocab tx: {e}"))?;
    Ok(count)
}

fn sync_all_engine_states_to_vocab_conn(
    conn: &rusqlite::Connection,
    user_id: &str,
    target_lang: &str,
    allow_downgrade: bool,
) -> Result<usize, String> {
    if target_lang != "es" {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT s.item_id
             FROM le_item_state s
             JOIN le_items i ON i.id = s.item_id
             WHERE s.user_id = ?1 AND s.target_lang = ?2 AND i.kind = 'vocab'",
        )
        .map_err(|e| format!("Failed to list le_item_state ids for vocab sync: {e}"))?;
    let ids: Vec<String> = stmt
        .query_map(params![user_id, target_lang], |row| row.get(0))
        .map_err(|e| format!("Failed to read le_item_state ids: {e}"))?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);

    sync_engine_item_ids_to_vocab_conn(conn, user_id, target_lang, &ids, allow_downgrade)
}

fn sync_engine_item_ids_to_vocab_conn(
    conn: &rusqlite::Connection,
    user_id: &str,
    target_lang: &str,
    item_ids: &[String],
    allow_downgrade: bool,
) -> Result<usize, String> {
    let unique: HashSet<&str> = item_ids.iter().map(|s| s.as_str()).collect();
    let mut updated_count = 0usize;

    for item_id in unique {
        let item_row: Option<(String, String, String, String)> = conn
            .query_row(
                "SELECT kind, key_text, display_text, translation_zh
                 FROM le_items WHERE id = ?1 AND target_lang = ?2",
                params![item_id, target_lang],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|e| format!("Failed to load le_item '{item_id}': {e}"))?;
        let Some((kind, key_text, display_text, translation_zh)) = item_row else {
            continue;
        };
        if kind != "vocab" || key_text.trim().is_empty() {
            continue;
        }

        let mut st_stmt = conn
            .prepare(
                "SELECT stability, reps, last_grade, last_review_ts
                 FROM le_item_state
                 WHERE user_id = ?1 AND target_lang = ?2 AND item_id = ?3",
            )
            .map_err(|e| format!("Failed to prepare state lookup for '{item_id}': {e}"))?;
        let state_rows: Vec<(f64, i64, i64, i64)> = st_stmt
            .query_map(params![user_id, target_lang, item_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .map_err(|e| format!("Failed to query state for '{item_id}': {e}"))?
            .filter_map(Result::ok)
            .collect();
        drop(st_stmt);

        if state_rows.is_empty() {
            continue;
        }

        let mut max_stability = 0.0_f64;
        let mut max_reps = 0_i64;
        let mut latest_ts = i64::MIN;
        let mut latest_grade = 3_i64;
        for (st, reps, grade, ts) in state_rows {
            if st > max_stability {
                max_stability = st;
            }
            if reps > max_reps {
                max_reps = reps;
            }
            if ts >= latest_ts {
                latest_ts = ts;
                latest_grade = grade;
            }
        }
        if max_reps <= 0 {
            continue;
        }

        let target_mastery = if allow_downgrade && latest_grade == 1 && max_stability < 3.0 {
            1
        } else if max_stability >= MASTERED_ENGINE_STABILITY_THRESHOLD {
            2
        } else {
            1
        };

        let mut word_id: Option<i32> = conn
            .query_row(
                "SELECT id FROM vocab_bank
                 WHERE language = ?1 AND (LOWER(word) = LOWER(?2) OR LOWER(word) = LOWER(?3))
                 ORDER BY CASE WHEN cefr_level = 'D' THEN 1 ELSE 0 END, id ASC
                 LIMIT 1",
                params![target_lang, key_text.trim(), display_text.trim()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to match vocab_bank for '{}': {e}", key_text))?;

        if word_id.is_none() {
            let word_text = display_text.trim();
            if word_text.is_empty() {
                continue;
            }
            conn.execute(
                "INSERT OR IGNORE INTO vocab_bank (word, lemma, cefr_level, language, frequency, definition_zh)
                 VALUES (?1, ?2, 'D', ?3, 0, ?4)",
                params![
                    word_text,
                    key_text.trim().to_lowercase(),
                    target_lang,
                    translation_zh.trim(),
                ],
            )
            .map_err(|e| format!("Failed to insert PCIC word '{}' into vocab_bank: {e}", word_text))?;
            word_id = conn
                .query_row(
                    "SELECT id FROM vocab_bank
                     WHERE language = ?1 AND LOWER(word) = LOWER(?2)
                     ORDER BY id ASC LIMIT 1",
                    params![target_lang, word_text],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("Failed to resolve vocab_bank id for '{}': {e}", word_text))?;
        } else if let Some(wid) = word_id {
            if !translation_zh.trim().is_empty() {
                let _ = conn.execute(
                    "UPDATE vocab_bank
                     SET definition_zh = CASE
                       WHEN TRIM(COALESCE(definition_zh, '')) = '' THEN ?1
                       ELSE definition_zh END
                     WHERE id = ?2",
                    params![translation_zh.trim(), wid],
                );
            }
        }

        let Some(wid) = word_id else {
            continue;
        };

        let existing_mastery: Option<i32> = conn
            .query_row(
                "SELECT mastery FROM user_vocab WHERE user_id = ?1 AND word_id = ?2",
                params![user_id, wid],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to check user_vocab: {e}"))?;

        let should_write = match existing_mastery {
            None => true,
            Some(cur) if cur < target_mastery => true,
            Some(cur) if allow_downgrade && cur >= 2 && target_mastery == 1 => true,
            _ => false,
        };
        if !should_write {
            continue;
        }

        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source, updated_at)
             VALUES (?1, ?2, ?3, 'learning_engine', datetime('now'))
             ON CONFLICT(user_id, word_id) DO UPDATE SET
               mastery = excluded.mastery,
               source = excluded.source,
               updated_at = excluded.updated_at",
            params![user_id, wid, target_mastery],
        )
        .map_err(|e| format!("Failed to upsert user_vocab from learning_engine: {e}"))?;
        updated_count += 1;
    }

    Ok(updated_count)
}

fn backfill_all_for_user_conn(conn: &rusqlite::Connection, user_id: &str) -> Result<bool, String> {
    let mut changed = false;
    let mut stmt = conn
        .prepare(
            "SELECT vb.word, vb.cefr_level, COALESCE(vb.definition_zh, ''), COALESCE(vb.example, ''),
                    uv.mastery, COALESCE(uv.source, '')
             FROM user_vocab uv
             JOIN vocab_bank vb ON vb.id = uv.word_id
             WHERE uv.user_id = ?1 AND vb.language = 'es' AND uv.mastery >= 1",
        )
        .map_err(|e| format!("Failed to read user_vocab for bridge backfill: {e}"))?;
    let vocab_rows: Vec<(String, String, String, String, i32, String)> = stmt
        .query_map(params![user_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .map_err(|e| format!("Failed to map user_vocab backfill: {e}"))?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);

    for (word, cefr, def_zh, example, mastery, source) in vocab_rows {
        let eligible_unmastered = source != "news_auto"
            && (matches!(
                source.as_str(),
                "vocab_review" | "reading" | "soulmate_chat" | "soulmate_story" | "path_vocab"
            ) || (cefr == "D"
                && !def_zh.trim().is_empty()
                && !conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM le_items WHERE target_lang = 'es' AND kind = 'vocab' AND weight > 0 AND (LOWER(key_text) = LOWER(?1) OR LOWER(display_text) = LOWER(?1)))",
                        params![word.trim()],
                        |row| row.get::<_, bool>(0),
                    )
                    .unwrap_or(false)));
        if mastery >= 2 || eligible_unmastered {
            sync_word_fields_to_engine_conn(
                conn, user_id, &word, &cefr, &def_zh, &example, mastery, &source,
            )?;
            changed = true;
        }
    }

    let synced_back = sync_all_engine_states_to_vocab_conn(conn, user_id, "es", false)?;
    if synced_back > 0 {
        changed = true;
    }
    Ok(changed)
}

#[cfg(test)]
fn backfill_all_for_user(db: &DatabasePool, user_id: &str) -> Result<bool, String> {
    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to start backfill tx: {e}"))?;
    let changed = backfill_all_for_user_conn(&tx, user_id)?;
    tx.commit()
        .map_err(|e| format!("Failed to commit backfill tx: {e}"))?;
    Ok(changed)
}

/// Remove synthetic `due` rows created by v1 bulk `news_reading` backfill
/// without touching any real `le_events`-backed review/placement history or mastered priors,
/// and restore any placement/review rows whose stability was overwritten to 0.6.
fn cleanup_legacy_news_backfill_due_states_conn(
    conn: &rusqlite::Connection,
    user_id: &str,
) -> Result<bool, String> {
    let removed = conn
        .execute(
            "DELETE FROM le_item_state
             WHERE user_id = ?1
               AND target_lang = 'es'
               AND reps = 1
               AND ABS(stability - ?2) < 0.01
               AND last_grade = 2
               AND NOT EXISTS (
                   SELECT 1 FROM le_events e
                   WHERE e.user_id = le_item_state.user_id
                     AND e.target_lang = le_item_state.target_lang
                     AND e.item_id = le_item_state.item_id
               )
               AND NOT EXISTS (
                   SELECT 1
                   FROM le_items li
                   JOIN vocab_bank vb ON vb.language = 'es'
                     AND (LOWER(vb.word) = LOWER(li.key_text) OR LOWER(vb.word) = LOWER(li.display_text))
                   JOIN user_vocab uv ON uv.word_id = vb.id AND uv.user_id = le_item_state.user_id
                   WHERE li.id = le_item_state.item_id
                     AND (
                         uv.mastery >= 2
                         OR COALESCE(uv.source, '') IN ('vocab_review', 'reading', 'soulmate_chat', 'soulmate_story', 'path_vocab')
                         OR (li.weight <= 0.0 AND TRIM(COALESCE(vb.definition_zh, '')) != '')
                     )
               )",
            params![user_id, DUE_DISCOVERED_STABILITY],
        )
        .map_err(|e| format!("Failed to clean up synthetic news backfill due states: {e}"))?;
    let restored_review = conn
        .execute(
            "UPDATE le_item_state
             SET stability = 2.3065, last_grade = 3
             WHERE user_id = ?1
               AND target_lang = 'es'
               AND reps = 1
               AND ABS(stability - ?2) < 0.01
               AND last_grade = 2
               AND EXISTS (
                   SELECT 1 FROM le_events e
                   WHERE e.user_id = le_item_state.user_id
                     AND e.target_lang = le_item_state.target_lang
                     AND e.item_id = le_item_state.item_id
               )",
            params![user_id, DUE_DISCOVERED_STABILITY],
        )
        .map_err(|e| format!("Failed to restore reviewed le_item_state stability: {e}"))?;
    let restored = conn
        .execute(
            "UPDATE le_item_state
             SET stability = 36.0, last_grade = 3
             WHERE user_id = ?1
               AND target_lang = 'es'
               AND reps = 3
               AND ABS(stability - ?2) < 0.01
               AND last_grade = 2
               AND NOT EXISTS (
                   SELECT 1 FROM le_events e
                   WHERE e.user_id = le_item_state.user_id
                     AND e.target_lang = le_item_state.target_lang
                     AND e.item_id = le_item_state.item_id
               )",
            params![user_id, DUE_DISCOVERED_STABILITY],
        )
        .map_err(|e| format!("Failed to restore placement-seeded le_item_state stability: {e}"))?;
    Ok(removed > 0 || restored_review > 0 || restored > 0)
}

/// One-time startup reconciliation aligning pre-existing `user_vocab` and `le_item_state`.
pub fn reconcile_vocab_and_engine_on_startup(db: &DatabasePool) -> Result<bool, String> {
    {
        let conn = db.conn()?;
        let already: Option<String> = conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![BRIDGE_SETTING_KEY],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if already.as_deref() == Some("1") {
            return Ok(false);
        }
    }

    let user = get_or_create_user(db)?;
    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to start vocab bridge startup tx: {e}"))?;
    let cleaned = cleanup_legacy_news_backfill_due_states_conn(&tx, &user.id)?;
    let changed = backfill_all_for_user_conn(&tx, &user.id)? || cleaned;

    tx.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, '1')
         ON CONFLICT(key) DO UPDATE SET value = '1'",
        params![BRIDGE_SETTING_KEY],
    )
    .map_err(|e| format!("Failed to persist vocab bridge marker: {e}"))?;

    if changed {
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES ('cloud_sync_dirty', '1')
             ON CONFLICT(key) DO UPDATE SET value = '1'",
            [],
        )
        .map_err(|e| format!("Failed to mark cloud_sync_dirty after bridge backfill: {e}"))?;
    }

    tx.commit()
        .map_err(|e| format!("Failed to commit vocab bridge startup tx: {e}"))?;
    Ok(changed)
}

/// Hydrate discovered `le_items` and reconcile mastery after cloud sync import.
pub fn sync_after_cloud_import(db: &DatabasePool) -> Result<(), String> {
    let user = get_or_create_user(db)?;
    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to start post-import vocab bridge tx: {e}"))?;
    let _ = cleanup_legacy_news_backfill_due_states_conn(&tx, &user.id)?;
    let _ = backfill_all_for_user_conn(&tx, &user.id)?;
    tx.commit()
        .map_err(|e| format!("Failed to commit post-import vocab bridge tx: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::learning_engine::ability::compute_coverage_level;
    use crate::modules::learning_engine::seed::ensure_es_seed;
    use crate::modules::learning_engine::storage::{load_item_states, load_items};
    use crate::modules::learning_engine::types::{SkillChannel, TaskType};
    use crate::modules::learning_engine::{
        submit_task_completion, ItemOutcomeInput, TaskCompletionInput,
    };
    use crate::modules::vocabulary::{add_discovered_word, import_vocab_bank, update_word_mastery};
    use std::collections::HashMap;

    #[test]
    fn vocab_mastery_bridges_to_pcic_engine_without_breaking_higher_stability() {
        let db = DatabasePool::new_in_memory();
        import_vocab_bank(&db).unwrap();
        ensure_es_seed(&db).unwrap();
        let user = get_or_create_user(&db).unwrap();

        let conn = db.conn().unwrap();
        let casa_id: i32 = conn
            .query_row(
                "SELECT id FROM vocab_bank WHERE LOWER(word) = 'casa' AND language = 'es' LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        drop(conn);

        update_word_mastery(&db, &user.id, casa_id, 2, "vocab_review").unwrap();

        let states = load_item_states(&db, &user.id, "es").unwrap();
        let casa_le_id = {
            let c = db.conn().unwrap();
            find_matching_le_item_id(&c, "es", "casa").unwrap()
        };
        let listen = states
            .get(&(casa_le_id.clone(), SkillChannel::Listen))
            .unwrap();
        let speak = states
            .get(&(casa_le_id.clone(), SkillChannel::Speak))
            .unwrap();
        assert!((listen.stability - DEFAULT_PRIOR_LISTEN_STABILITY).abs() < 1e-6);
        assert!((speak.stability - DEFAULT_PRIOR_SPEAK_STABILITY).abs() < 1e-6);
    }

    #[test]
    fn discovered_news_word_with_translation_enters_le_items_without_diluting_cefr_coverage() {
        let db = DatabasePool::new_in_memory();
        import_vocab_bank(&db).unwrap();
        ensure_es_seed(&db).unwrap();
        let user = get_or_create_user(&db).unwrap();

        let before_items = load_items(&db, "es").unwrap();
        let empty_states = HashMap::new();
        let (cov_before, cov_arr_before, _) = compute_coverage_level(
            &before_items,
            &empty_states,
            SkillChannel::Listen,
            1_700_000_000,
            1.0,
        );

        let wid = add_discovered_word(&db, &user.id, "cosecha", "es", Some("La cosecha fue buena"))
            .unwrap();
        let saved = persist_word_translation(
            &db,
            "cosecha",
            "es",
            "zh",
            "收获；收成",
            "La cosecha fue buena.",
        )
        .unwrap();
        assert!(saved);

        let after_items = load_items(&db, "es").unwrap();
        assert_eq!(after_items.len(), before_items.len() + 1);
        let disc = after_items
            .iter()
            .find(|it| it.key_text == "cosecha")
            .unwrap();
        assert_eq!(disc.weight, 0.0);
        assert_eq!(disc.translation_zh, "收获；收成");

        let states = load_item_states(&db, &user.id, "es").unwrap();
        assert!(states.contains_key(&(disc.id.clone(), SkillChannel::Listen)));

        // Supplemental weight=0.0 items must not change CEFR syllabus coverage denominators.
        let (cov_after, cov_arr_after, _) = compute_coverage_level(
            &after_items,
            &empty_states,
            SkillChannel::Listen,
            1_700_000_000,
            1.0,
        );
        assert!((cov_before - cov_after).abs() < 1e-9);
        assert_eq!(cov_arr_before, cov_arr_after);

        // Clean mastery check via task completion also syncs discovered word back to user_vocab.
        submit_task_completion(
            &db,
            &user.id,
            "es",
            TaskCompletionInput {
                session_id: "s-bridge".to_string(),
                task_id: "dyn-flash-bridge".to_string(),
                task_type: TaskType::Flashcard,
                channel: SkillChannel::Listen,
                difficulty_b: 0.0,
                duration_sec: 20,
                score: 0.95,
                is_probe: false,
                item_outcomes: vec![ItemOutcomeInput {
                    item_id: disc.id.clone(),
                    grade: Some(4),
                    score: Some(1.0),
                }],
            },
        )
        .unwrap();
        sync_engine_outcomes_to_vocab(&db, &user.id, "es", &[disc.id.clone()], true).unwrap();

        let conn = db.conn().unwrap();
        let mastery: i32 = conn
            .query_row(
                "SELECT mastery FROM user_vocab WHERE user_id = ?1 AND word_id = ?2",
                params![user.id, wid],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(mastery, 2);
    }

    #[test]
    fn news_auto_words_do_not_spam_learning_engine() {
        let db = DatabasePool::new_in_memory();
        import_vocab_bank(&db).unwrap();
        ensure_es_seed(&db).unwrap();
        let user = get_or_create_user(&db).unwrap();

        crate::modules::vocabulary::ensure_words_seen(
            &db,
            &user.id,
            &["palabradesconocida".to_string()],
            "es",
        )
        .unwrap();

        // Also seed a legacy batch news_reading word with empty definition_zh (e.g., 'casa');
        // bulk backfill must not flood le_item_state with 1000s of synthetic due items.
        let casa_id: i32 = db
            .conn()
            .unwrap()
            .query_row(
                "SELECT id FROM vocab_bank WHERE LOWER(word) = 'casa' AND language = 'es' LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        crate::modules::vocabulary::mark_words_seen(&db, &user.id, &[casa_id]).unwrap();

        let _ = backfill_all_for_user(&db, &user.id).unwrap();
        let items = load_items(&db, "es").unwrap();
        assert!(!items.iter().any(|it| it.key_text == "palabradesconocida"));
        assert!(load_item_states(&db, &user.id, "es").unwrap().is_empty());
    }
}
