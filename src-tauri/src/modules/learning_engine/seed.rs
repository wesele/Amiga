use rusqlite::params;
use serde::Deserialize;

use crate::modules::database::DatabasePool;

use super::types::{CefrLevel, ItemKind, SkillChannel, TaskType};

const PCIC_ITEMS_JSON: &str =
    include_str!("../../../../content-studio/data/learning-engine/es-pcic-items-a1-b1.json");
const TASK_BANK_JSON: &str =
    include_str!("../../../../content-studio/data/learning-engine/es-task-bank-a1-b1.json");

const FINGERPRINT_KEY: &str = "le_seed_es_fingerprint";

#[derive(Debug, Deserialize)]
struct SeedItemsFile {
    items: Vec<SeedItemRow>,
}

#[derive(Debug, Deserialize)]
struct SeedItemRow {
    id: String,
    target_lang: String,
    kind: String,
    cefr_level: String,
    key_text: String,
    display_text: String,
    translation_zh: String,
    weight: f64,
    #[serde(default)]
    meta: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct SeedTasksFile {
    tasks: Vec<SeedTaskRow>,
}

#[derive(Debug, Deserialize)]
struct SeedTaskRow {
    id: String,
    target_lang: String,
    task_type: String,
    channel: String,
    cefr_level: String,
    difficulty_b: f64,
    est_duration_sec: u32,
    target_item_ids: Vec<String>,
    content: serde_json::Value,
    #[serde(default = "default_source")]
    source: String,
}

fn default_source() -> String {
    "builtin".to_string()
}

fn seed_fingerprint() -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in PCIC_ITEMS_JSON
        .as_bytes()
        .iter()
        .chain(TASK_BANK_JSON.as_bytes())
    {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Idempotently import embedded PCIC A1-B1 Spanish items and calibrated task bank into SQLite.
/// Returns `(items_upserted, tasks_upserted)` (0, 0 when fingerprint already matches).
pub fn ensure_es_seed(db: &DatabasePool) -> Result<(usize, usize), String> {
    let fp = seed_fingerprint();
    {
        let conn = db.conn()?;
        let stored: Option<String> = conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![FINGERPRINT_KEY],
                |row| row.get(0),
            )
            .ok();
        if stored.as_deref() == Some(fp.as_str()) {
            let item_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM le_items WHERE target_lang = 'es'",
                    [],
                    |row| row.get(0),
                )
                .unwrap_or(0);
            if item_count > 0 {
                return Ok((0, 0));
            }
        }
    }

    let items_file: SeedItemsFile = serde_json::from_str(PCIC_ITEMS_JSON)
        .map_err(|e| format!("Failed to parse es-pcic-items-a1-b1.json: {e}"))?;
    let tasks_file: SeedTasksFile = serde_json::from_str(TASK_BANK_JSON)
        .map_err(|e| format!("Failed to parse es-task-bank-a1-b1.json: {e}"))?;

    let mut conn = db.conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to begin le seed tx: {e}"))?;

    let mut item_count = 0usize;
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO le_items
                 (id, target_lang, kind, cefr_level, key_text, display_text, translation_zh, weight, meta_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                    kind = excluded.kind,
                    cefr_level = excluded.cefr_level,
                    key_text = excluded.key_text,
                    display_text = excluded.display_text,
                    translation_zh = excluded.translation_zh,
                    weight = excluded.weight,
                    meta_json = excluded.meta_json",
            )
            .map_err(|e| format!("Failed to prepare le_items seed: {e}"))?;

        for row in &items_file.items {
            let kind = ItemKind::from_str(&row.kind)?;
            let cefr = CefrLevel::from_str(&row.cefr_level)?;
            let meta_s = serde_json::to_string(&row.meta).unwrap_or_else(|_| "{}".to_string());
            stmt.execute(params![
                row.id,
                row.target_lang,
                kind.as_str(),
                cefr.as_str(),
                row.key_text,
                row.display_text,
                row.translation_zh,
                row.weight,
                meta_s,
            ])
            .map_err(|e| format!("Failed to seed le_item {}: {e}", row.id))?;
            item_count += 1;
        }
    }

    let mut task_count = 0usize;
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO le_task_bank
                 (id, target_lang, task_type, channel, cefr_level, difficulty_b, est_duration_sec, target_item_ids_json, content_json, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(id) DO UPDATE SET
                    task_type = excluded.task_type,
                    channel = excluded.channel,
                    cefr_level = excluded.cefr_level,
                    difficulty_b = excluded.difficulty_b,
                    est_duration_sec = excluded.est_duration_sec,
                    target_item_ids_json = excluded.target_item_ids_json,
                    content_json = excluded.content_json,
                    source = excluded.source",
            )
            .map_err(|e| format!("Failed to prepare le_task_bank seed: {e}"))?;

        for row in &tasks_file.tasks {
            let tt = TaskType::from_str(&row.task_type)?;
            let ch = SkillChannel::from_str(&row.channel)?;
            let cefr = CefrLevel::from_str(&row.cefr_level)?;
            let ids_s =
                serde_json::to_string(&row.target_item_ids).unwrap_or_else(|_| "[]".to_string());
            let content_s =
                serde_json::to_string(&row.content).unwrap_or_else(|_| "{}".to_string());
            stmt.execute(params![
                row.id,
                row.target_lang,
                tt.as_str(),
                ch.as_str(),
                cefr.as_str(),
                row.difficulty_b,
                row.est_duration_sec as i64,
                ids_s,
                content_s,
                row.source,
            ])
            .map_err(|e| format!("Failed to seed le_task_bank {}: {e}", row.id))?;
            task_count += 1;
        }
    }

    tx.execute(
        "INSERT INTO app_settings (key, value)
         VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![FINGERPRINT_KEY, fp],
    )
    .map_err(|e| format!("Failed to save le seed fingerprint: {e}"))?;

    tx.commit()
        .map_err(|e| format!("Failed to commit le seed tx: {e}"))?;
    log::info!(
        "Learning engine ES seed loaded: {} items, {} tasks",
        item_count,
        task_count
    );
    Ok((item_count, task_count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::learning_engine::forecast::simulate_forecast;
    use crate::modules::learning_engine::saturation::compute_saturation;
    use crate::modules::learning_engine::scheduler::{select_next_task, SchedulerContext};
    use crate::modules::learning_engine::storage::{
        load_items, load_or_init_params, load_task_bank,
    };
    use chrono::NaiveDate;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn seed_imports_full_pcic_bank_idempotently_and_drives_engine() {
        let pool = DatabasePool::new_in_memory();
        let (items_n, tasks_n) = ensure_es_seed(&pool).unwrap();
        assert!(
            items_n >= 2800,
            "Expected >= 2800 PCIC items, got {items_n}"
        );
        assert!(
            tasks_n >= 170,
            "Expected >= 170 calibrated tasks, got {tasks_n}"
        );

        // Second call must be a fast idempotent no-op
        let (items_n2, tasks_n2) = ensure_es_seed(&pool).unwrap();
        assert_eq!((items_n2, tasks_n2), (0, 0));

        let items = load_items(&pool, "es").unwrap();
        let tasks = load_task_bank(&pool, "es").unwrap();
        assert_eq!(items.len(), items_n);
        assert_eq!(tasks.len(), tasks_n);

        // Referential integrity: all target_item_ids in task_bank must exist in le_items
        let item_ids: HashSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
        for task in &tasks {
            assert!(!task.target_item_ids.is_empty());
            for tid in &task.target_item_ids {
                assert!(
                    item_ids.contains(tid.as_str()),
                    "Task {} references missing item {}",
                    task.id,
                    tid
                );
            }
        }

        // Verify scheduler, saturation, and forecast all run smoothly on the real 2822-item bank
        let params = load_or_init_params(&pool, "u-test", "es").unwrap();
        let states = HashMap::new();
        let ctx = SchedulerContext {
            local_day: "2026-12-14".to_string(),
            ..Default::default()
        };
        let now = 1_700_000_000;
        let next = select_next_task(&items, &states, &tasks, &params, &ctx, now);
        assert!(next.is_some(), "Scheduler must pick a task from real bank");

        let sat = compute_saturation(&items, &states, &params, 0.0, 0.0, 0, "2026-12-14", now);
        assert_eq!(sat.percentage, 0);

        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let fc = simulate_forecast(
            &items, &states, &tasks, &params, 30, 20, today, now, None, None,
        );
        assert_eq!(fc.listen.recommended.len(), 31);
        assert!(fc.listen.recommended[30].mean > fc.listen.no_study[30].mean);

        // Full 2822-item bank pacing check across 10m / 20m / 60m / 120m over 90 days
        let fc10_90 = simulate_forecast(
            &items, &states, &tasks, &params, 90, 10, today, now, None, None,
        );
        let fc20_90 = simulate_forecast(
            &items, &states, &tasks, &params, 90, 20, today, now, None, None,
        );
        let fc60_90 = simulate_forecast(
            &items, &states, &tasks, &params, 90, 60, today, now, None, None,
        );
        let fc120_90 = simulate_forecast(
            &items, &states, &tasks, &params, 90, 120, today, now, None, None,
        );

        let mut silent_params = params.clone();
        silent_params.silent_mode = true;
        let fc60_silent = simulate_forecast(
            &items,
            &states,
            &tasks,
            &silent_params,
            90,
            60,
            today,
            now,
            None,
            None,
        );
        let mut quiet_params = params.clone();
        quiet_params.quiet_mode = true;
        let fc60_quiet = simulate_forecast(
            &items,
            &states,
            &tasks,
            &quiet_params,
            90,
            60,
            today,
            now,
            None,
            None,
        );

        println!("\n=== FSRS-6 + Structural IRT Benchmark (2822 PCIC items, zero beginner) ===");
        for (label, f) in [
            ("10m/d  ", &fc10_90),
            ("20m/d  ", &fc20_90),
            ("60m/d  ", &fc60_90),
            ("120m/d ", &fc120_90),
            ("60m qut", &fc60_quiet),
            ("60m sil", &fc60_silent),
        ] {
            println!(
                "{label} | L(15d={:.3}, 30d={:.3}, 90d={:.3}) | S(15d={:.3}, 30d={:.3}, 90d={:.3})",
                f.listen.custom[15].mean,
                f.listen.custom[30].mean,
                f.listen.custom[90].mean,
                f.speak.custom[15].mean,
                f.speak.custom[30].mean,
                f.speak.custom[90].mean,
            );
        }

        // 1. Realistic early pacing (5h in 15d or 10h in 30d at 20m/d stays well within A1)
        assert!(
            fc20_90.listen.recommended[15].mean < 0.35,
            "15d at 20m/day (5h) should stay early A1, got {}",
            fc20_90.listen.recommended[15].mean
        );
        assert!(
            fc20_90.listen.recommended[30].mean < 0.50 && fc20_90.speak.recommended[30].mean < 0.50,
            "30d at 20m/day (10h) should still be within A1 (L={}, S={})",
            fc20_90.listen.recommended[30].mean,
            fc20_90.speak.recommended[30].mean
        );
        assert!(
            fc20_90.listen.recommended[90].mean > fc20_90.listen.recommended[30].mean + 0.15,
            "90d should keep compounding above 30d (30d={}, 90d={})",
            fc20_90.listen.recommended[30].mean,
            fc20_90.listen.recommended[90].mean
        );

        // 2. Cervantes / CEFR guided-hour alignment at 90d:
        //    - 120m/d x 90d (180h) comfortably crosses A1 into mid-to-late A2 (>= 1.40)
        //    - Monotonically ordered: 10m < 20m < 60m < 120m
        let l10_90 = fc10_90.listen.custom[90].mean;
        let l20_90 = fc20_90.listen.custom[90].mean;
        let l60_90 = fc60_90.listen.custom[90].mean;
        let l120_90 = fc120_90.listen.custom[90].mean;
        assert!(
            l10_90 < l20_90 && l20_90 < l60_90 && l60_90 < l120_90,
            "90d proficiency must increase strictly with daily minutes (10m={l10_90:.3}, 20m={l20_90:.3}, 60m={l60_90:.3}, 120m={l120_90:.3})"
        );
        assert!(
            l120_90 >= 1.40,
            "120m/day x 90d (180h) should reach well into A2 (>= 1.40), got {l120_90:.3}"
        );

        // 3. Smooth diminishing marginal return per minute at heavy daily loads
        let g20 = l20_90 - fc20_90.listen.custom[0].mean;
        let g120 = l120_90 - fc120_90.listen.custom[0].mean;
        assert!(
            (g120 / 120.0) < (g20 / 20.0) * 0.70,
            "120m/day per-min efficiency ({:.5}) should show diminishing returns vs 20m/day ({:.5})",
            g120 / 120.0,
            g20 / 20.0
        );

        // 4. Modality transfer (Transfer-Appropriate Processing):
        //    - Silent flashcard-only mode lags full audio/speaking mode on both channels
        //    - Quiet mode (audio without mic) keeps strong listening while speaking lags
        assert!(
            fc60_silent.listen.custom[90].mean < l60_90 - 0.15,
            "Silent flashcard-only mode ({:.3}) should lag full interactive listening ({:.3})",
            fc60_silent.listen.custom[90].mean,
            l60_90
        );
        assert!(
            fc60_quiet.speak.custom[90].mean < fc60_90.speak.custom[90].mean - 0.15,
            "Quiet no-mic mode speaking ({:.3}) should lag full speaking ({:.3})",
            fc60_quiet.speak.custom[90].mean,
            fc60_90.speak.custom[90].mean
        );
    }

    #[test]
    fn pcic_and_task_bank_contain_no_corrupted_characters() {
        for (name, raw) in [
            ("es-pcic-items-a1-b1.json", PCIC_ITEMS_JSON),
            ("es-task-bank-a1-b1.json", TASK_BANK_JSON),
        ] {
            for (line_idx, line) in raw.lines().enumerate() {
                assert!(
                    !line.contains('\u{FFFD}'),
                    "{name} line {} contains replacement char U+FFFD: {}",
                    line_idx + 1,
                    line.trim()
                );
                for ch in line.chars() {
                    let cp = ch as u32;
                    let is_bad_ctrl = (cp < 0x20 && ch != '\n' && ch != '\r' && ch != '\t')
                        || (0x7F..=0x9F).contains(&cp);
                    assert!(
                        !is_bad_ctrl,
                        "{name} line {} contains control char U+{cp:04X}: {}",
                        line_idx + 1,
                        line.trim()
                    );
                }
            }
        }
    }
}
