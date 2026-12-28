use crate::modules::database::DatabasePool;
use log;
use rusqlite::{params, types::ToSql, OptionalExtension};
use serde::{Deserialize, Serialize};

const VOCAB_IMPORT_FINGERPRINT_KEY: &str = "vocab_bank_content_fingerprint";
// 编译期嵌入：content-studio/data/vocabulary.json 必须保持在 git 跟踪状态，
// 否则新克隆无法 cargo build（改内容后需重新编译才会生效）。
const VOCAB_JSON: &str = include_str!("../../../content-studio/data/vocabulary.json");

fn vocabulary_fingerprint(content: &str) -> String {
    // Stable FNV-1a: cheap enough to calculate on every launch and independent
    // of Rust/compiler versions, unlike DefaultHasher.
    let mut hash = 0xcbf29ce484222325u64;
    for byte in content.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn test_pool() -> DatabasePool {
        DatabasePool::new_in_memory()
    }

    fn create_test_user(conn: &Connection) -> String {
        let id = "test-user-id";
        conn.execute(
            "INSERT INTO users (id, nickname) VALUES (?1, 'TestUser')",
            params![id],
        )
        .unwrap();
        id.to_string()
    }

    fn insert_test_word(conn: &Connection, word: &str, level: &str, lang: &str) -> i32 {
        conn.execute(
            "INSERT INTO vocab_bank (word, lemma, pos, cefr_level, language, frequency)
             VALUES (?1, ?2, 'noun', ?3, ?4, 100)",
            params![word, word, level, lang],
        )
        .unwrap();
        conn.last_insert_rowid() as i32
    }

    #[test]
    fn test_import_vocab_bank_returns_count() {
        let pool = test_pool();
        let result = import_vocab_bank(&pool);
        assert!(result.is_ok());
        let count = result.unwrap();
        assert!(count > 0, "Should import at least some vocab words");
    }

    #[test]
    fn test_import_vocab_bank_is_idempotent() {
        let pool = test_pool();
        let first = import_vocab_bank(&pool).unwrap();
        let second = import_vocab_bank(&pool).unwrap();
        // First call inserts new rows and records the source fingerprint;
        // second call skips parsing and walking the full word list.
        assert!(first > 0, "First import should insert rows");
        assert_eq!(second, 0, "Second import should insert 0 new rows");

        let conn = pool.conn().unwrap();
        let stored: String = conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![VOCAB_IMPORT_FINGERPRINT_KEY],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, vocabulary_fingerprint(VOCAB_JSON));
    }

    #[test]
    fn test_import_vocab_bank_includes_all_three_languages() {
        let pool = test_pool();
        import_vocab_bank(&pool).unwrap();

        let conn = pool.conn().unwrap();
        let mut stmt = conn
            .prepare("SELECT language, COUNT(*) FROM vocab_bank GROUP BY language")
            .unwrap();
        let counts: std::collections::HashMap<String, i32> = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i32>(1)?))
            })
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();

        // Every known language in vocabulary.json must end up under the
        // canonical short code (es/zh/en), not the localized label.
        assert!(
            counts.contains_key("es") && counts["es"] > 0,
            "Spanish (es) should be imported, got {:?}",
            counts
        );
        assert!(
            counts.contains_key("zh") && counts["zh"] > 0,
            "Chinese (zh) should be imported, got {:?}",
            counts
        );
        assert!(
            counts.contains_key("en") && counts["en"] > 0,
            "English (en) should be imported, got {:?}",
            counts
        );
        // No rows should be stored under the localized label.
        assert!(
            !counts.contains_key("Espanol")
                && !counts.contains_key("中文")
                && !counts.contains_key("English"),
            "Languages should be normalized to codes, got {:?}",
            counts
        );
    }

    #[test]
    fn test_import_vocab_bank_chinese_a1_present() {
        let pool = test_pool();
        import_vocab_bank(&pool).unwrap();

        let conn = pool.conn().unwrap();
        // 的 is the most common Chinese character; it must end up in zh A1.
        let present: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM vocab_bank WHERE word = '的' AND cefr_level = 'A1' AND language = 'zh'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(present, "Chinese A1 should include 的");
    }

    #[test]
    fn test_import_vocab_bank_english_a1_present() {
        let pool = test_pool();
        import_vocab_bank(&pool).unwrap();

        let conn = pool.conn().unwrap();
        // "the" is the most common English word; it must end up in en A1.
        let present: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM vocab_bank WHERE word = 'the' AND cefr_level = 'A1' AND language = 'en'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(present, "English A1 should include 'the'");
    }

    #[test]
    fn test_reimport_vocab_bank_wipes_then_refills() {
        let pool = test_pool();
        import_vocab_bank(&pool).unwrap();

        // Mutate the bank to confirm reimport really wipes it.
        let conn = pool.conn().unwrap();
        conn.execute("DELETE FROM user_vocab", []).unwrap();
        conn.execute(
            "INSERT INTO vocab_bank (word, lemma, cefr_level, language) VALUES ('zzz_test', 'zzz_test', 'A1', 'es')",
            [],
        ).unwrap();
        let before: i32 = conn
            .query_row("SELECT COUNT(*) FROM vocab_bank", [], |row| row.get(0))
            .unwrap();
        drop(conn);

        reimport_vocab_bank(&pool).unwrap();

        let conn = pool.conn().unwrap();
        let still_dirty: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM vocab_bank WHERE word = 'zzz_test'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!still_dirty, "Reimport should have removed the dirty row");
        let after: i32 = conn
            .query_row("SELECT COUNT(*) FROM vocab_bank", [], |row| row.get(0))
            .unwrap();
        assert!(after > 0, "Reimport should refill vocab_bank");
        assert!(
            after < before,
            "Reimport may drop custom rows but keep the JSON size"
        );
    }

    #[test]
    fn test_init_user_vocab_no_op_does_not_insert_records() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        insert_test_word(&conn, "hola", "A1", "es");
        drop(conn);

        init_user_vocab(&pool, &uid, "A1").unwrap();

        let conn = pool.conn().unwrap();
        let count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM user_vocab uv
                 JOIN vocab_bank vb ON uv.word_id = vb.id
                 WHERE uv.user_id = ?1 AND vb.word = 'hola'",
                params![uid],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            count, 0,
            "No user_vocab record should exist (all words start as unseen)"
        );
    }

    #[test]
    fn test_init_user_vocab_empty_level() {
        let pool = test_pool();
        let result = init_user_vocab(&pool, "user-1", "");
        assert!(result.is_ok());
    }

    #[test]
    fn test_update_word_mastery_inserts_new_record() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let wid = insert_test_word(&conn, "adios", "A1", "es");
        drop(conn);

        update_word_mastery(&pool, &uid, wid, 1, "test").unwrap();

        let conn = pool.conn().unwrap();
        let mastery: i32 = conn
            .query_row(
                "SELECT mastery FROM user_vocab WHERE user_id = ?1 AND word_id = ?2",
                params![uid, wid],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(mastery, 1);
    }

    #[test]
    fn test_update_word_mastery_updates_existing() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let wid = insert_test_word(&conn, "gracias", "A1", "es");
        drop(conn);

        update_word_mastery(&pool, &uid, wid, 1, "test").unwrap();
        update_word_mastery(&pool, &uid, wid, 2, "exercise").unwrap();

        let conn = pool.conn().unwrap();
        let mastery: i32 = conn
            .query_row(
                "SELECT mastery FROM user_vocab WHERE user_id = ?1 AND word_id = ?2",
                params![uid, wid],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(mastery, 2);
    }

    #[test]
    fn test_get_unknown_words_returns_unmastered() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let known = insert_test_word(&conn, "casa", "A1", "es");
        let unknown = insert_test_word(&conn, "perro", "A1", "es");
        // An English word should be ignored when we filter to Spanish.
        let _en_word = insert_test_word(&conn, "house", "A1", "en");
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source)
             VALUES (?1, ?2, 2, 'init')",
            params![uid, known],
        )
        .unwrap();
        drop(conn);

        let words = get_unknown_words(&pool, &uid, "A2", 10, "es").unwrap();
        let ids: Vec<i32> = words.iter().map(|w| w.id).collect();
        assert!(
            !ids.contains(&known),
            "Known word should not appear in unknown"
        );
        assert!(
            ids.contains(&unknown),
            "Unmastered word should appear as unknown"
        );
        assert!(
            words.iter().all(|w| w.language == "es"),
            "Should only return words in the target language"
        );
    }

    #[test]
    fn test_get_unknown_words_respects_limit() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        for i in 0..5 {
            insert_test_word(&conn, &format!("word{}", i), "A1", "es");
        }
        drop(conn);

        let words = get_unknown_words(&pool, &uid, "A2", 3, "es").unwrap();
        assert!(words.len() <= 3, "Should return at most 3 words");
    }

    #[test]
    fn test_get_user_vocab_by_level_returns_all_level_words() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        insert_test_word(&conn, "hola", "A1", "es");
        insert_test_word(&conn, "adios", "A1", "es");
        insert_test_word(&conn, "casa", "A2", "es");
        drop(conn);

        let a1 = get_user_vocab_by_level(&pool, &uid, "es", "A1").unwrap();
        assert_eq!(a1.len(), 2);
        assert!(a1.iter().all(|w| w.cefr_level == "A1"));
    }

    #[test]
    fn test_get_user_vocab_by_level_mastery_status() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let wid = insert_test_word(&conn, "hola", "A1", "es");
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 2, 'test')",
            params![uid, wid],
        )
        .unwrap();
        drop(conn);

        let words = get_user_vocab_by_level(&pool, &uid, "es", "A1").unwrap();
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].mastery, Some(2));
    }

    #[test]
    fn test_get_user_vocab_by_level_empty_language() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        insert_test_word(&conn, "hola", "A1", "es");
        drop(conn);

        let words = get_user_vocab_by_level(&pool, &uid, "fr", "A1").unwrap();
        assert!(words.is_empty(), "Should be empty for unknown language");
    }

    #[test]
    fn test_get_user_vocab_stats_by_level_groups_correctly() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let w1 = insert_test_word(&conn, "uno", "A1", "es");
        let w2 = insert_test_word(&conn, "dos", "A1", "es");
        let _w3 = insert_test_word(&conn, "tres", "A2", "es");

        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 2, 'test')",
            params![uid, w1],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 1, 'test')",
            params![uid, w2],
        )
        .unwrap();
        // w3 has no user_vocab record → unseen
        drop(conn);

        let stats = get_user_vocab_stats_by_level(&pool, &uid, "es").unwrap();
        assert_eq!(stats.len(), 3, "Should have 3 levels (A1, A2, D)");

        let a1 = stats.iter().find(|s| s.level == "A1").unwrap();
        assert_eq!(a1.total, 2);
        assert_eq!(a1.mastered, 1);
        assert_eq!(a1.seen, 1);
        assert_eq!(a1.unseen, 0);

        let a2 = stats.iter().find(|s| s.level == "A2").unwrap();
        assert_eq!(a2.total, 1);
        assert_eq!(a2.unseen, 1);
        assert_eq!(a2.seen, 0);
        assert_eq!(a2.mastered, 0);
    }

    #[test]
    fn test_mark_words_seen_inserts_new_records() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let w1 = insert_test_word(&conn, "hola", "A1", "es");
        let w2 = insert_test_word(&conn, "adios", "A1", "es");
        drop(conn);

        mark_words_seen(&pool, &uid, &[w1, w2]).unwrap();

        let conn = pool.conn().unwrap();
        let count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM user_vocab WHERE user_id = ?1 AND mastery = 1 AND source = 'news_reading'",
                params![uid],
                |row| row.get(0),
            ).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn test_mark_words_seen_does_not_overwrite_existing() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let w1 = insert_test_word(&conn, "hola", "A1", "es");
        let w2 = insert_test_word(&conn, "adios", "A1", "es");

        // Pre-insert a known word (mastery=2)
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 2, 'wizard_init')",
            params![uid, w1],
        ).unwrap();
        drop(conn);

        mark_words_seen(&pool, &uid, &[w1, w2]).unwrap();

        let conn = pool.conn().unwrap();
        let m1: i32 = conn
            .query_row(
                "SELECT mastery FROM user_vocab WHERE user_id = ?1 AND word_id = ?2",
                params![uid, w1],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(m1, 2, "Existing mastery=2 should not be overwritten");

        let m2: i32 = conn
            .query_row(
                "SELECT mastery FROM user_vocab WHERE user_id = ?1 AND word_id = ?2",
                params![uid, w2],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(m2, 1, "New word should be marked as seen (mastery=1)");
    }

    #[test]
    fn test_mark_words_seen_empty_list() {
        let pool = test_pool();
        let result = mark_words_seen(&pool, "user-1", &[]);
        assert!(result.is_ok());
    }

    #[test]
    fn test_lookup_word_ids_finds_exact_matches() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let _w1 = insert_test_word(&conn, "hola", "A1", "es");
        let _w2 = insert_test_word(&conn, "adios", "A1", "es");
        drop(conn);

        let ids = lookup_word_ids(
            &pool,
            &[
                "hola".to_string(),
                "adios".to_string(),
                "unknown".to_string(),
            ],
            "es",
        )
        .unwrap();

        assert_eq!(ids.len(), 2, "Should find 2 of 3 words");
    }

    #[test]
    fn test_lookup_word_ids_case_insensitive() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let _w1 = insert_test_word(&conn, "Hola", "A1", "es");
        drop(conn);

        let ids = lookup_word_ids(&pool, &["hola".to_string()], "es").unwrap();
        assert_eq!(ids.len(), 1, "Should match case-insensitively");
    }

    #[test]
    fn test_get_words_mastery_map() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let w1 = insert_test_word(&conn, "gato", "A1", "es");
        let w2 = insert_test_word(&conn, "perro", "A1", "es");
        let _w3 = insert_test_word(&conn, "pajaro", "A1", "es");

        // w1: mastered (2), w2: learning (1)
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 2, 'test')",
            params![uid, w1],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 1, 'test')",
            params![uid, w2],
        )
        .unwrap();
        drop(conn);

        let map = get_words_mastery_map(
            &pool,
            &uid,
            &[
                "Gato".to_string(),
                "PERRO".to_string(),
                "pajaro".to_string(),
                "inexistente".to_string(),
            ],
            "es",
        )
        .unwrap();

        assert_eq!(map.get("gato"), Some(&2));
        assert_eq!(map.get("perro"), Some(&1));
        assert_eq!(map.get("pajaro"), None);
        assert_eq!(map.get("inexistente"), None);
    }

    #[test]
    fn test_get_user_vocab_stats() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let w1 = insert_test_word(&conn, "uno", "A1", "es");
        let w2 = insert_test_word(&conn, "dos", "A1", "es");
        let _w3 = insert_test_word(&conn, "tres", "A1", "es");
        // A French word should not count toward the Spanish total.
        let _fr = insert_test_word(&conn, "un", "A1", "fr");

        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 2, 'test')",
            params![uid, w1],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 1, 'test')",
            params![uid, w2],
        )
        .unwrap();
        // w3 has no user_vocab record → unseen (not in known/learning counts)
        drop(conn);

        let stats = get_user_vocab_stats(&pool, &uid, "es").unwrap();
        assert_eq!(stats.total_known, 1);
        assert_eq!(stats.total_learning, 1);
        assert!(stats.total >= 3, "Should count at least 3 Spanish words");

        // Adding a mastered French word must not inflate the Spanish stats.
        let conn = pool.conn().unwrap();
        let fr_id: i32 = conn
            .query_row(
                "SELECT id FROM vocab_bank WHERE word = 'un' AND language = 'fr'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 2, 'test')",
            params![uid, fr_id],
        )
        .unwrap();
        drop(conn);

        let stats_after = get_user_vocab_stats(&pool, &uid, "es").unwrap();
        assert_eq!(stats_after.total_known, 1);
        assert_eq!(stats_after.total_learning, 1);
    }

    #[test]
    fn test_add_discovered_word_creates_d_level_entry() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        drop(conn);

        let wid =
            add_discovered_word(&pool, &uid, "mariposa", "es", Some("la mariposa vuela")).unwrap();
        assert!(wid > 0);

        let conn = pool.conn().unwrap();
        let level: String = conn
            .query_row(
                "SELECT cefr_level FROM vocab_bank WHERE id = ?1",
                params![wid],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(level, "D");

        let mastery: i32 = conn
            .query_row(
                "SELECT mastery FROM user_vocab WHERE user_id = ?1 AND word_id = ?2",
                params![uid, wid],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(mastery, 1);
    }

    #[test]
    fn test_add_discovered_word_returns_existing_if_present() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let existing_wid = insert_test_word(&conn, "casa", "A1", "es");
        drop(conn);

        let wid = add_discovered_word(&pool, &uid, "casa", "es", None).unwrap();
        assert_eq!(
            wid, existing_wid,
            "Should return existing word ID, not create a new D entry"
        );
    }

    #[test]
    fn test_add_discovered_word_does_not_overwrite_existing_mastery() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let wid = insert_test_word(&conn, "hola", "A1", "es");
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 2, 'test')",
            params![uid, wid],
        )
        .unwrap();
        drop(conn);

        add_discovered_word(&pool, &uid, "hola", "es", None).unwrap();

        let conn = pool.conn().unwrap();
        let mastery: i32 = conn
            .query_row(
                "SELECT mastery FROM user_vocab WHERE user_id = ?1 AND word_id = ?2",
                params![uid, wid],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(mastery, 2, "Existing mastery=2 should not be downgraded");
    }

    #[test]
    fn test_add_discovered_word_shows_in_d_level_stats() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        drop(conn);

        add_discovered_word(&pool, &uid, "mariposa", "es", None).unwrap();
        add_discovered_word(&pool, &uid, "libelula", "es", None).unwrap();

        let stats = get_user_vocab_stats_by_level(&pool, &uid, "es").unwrap();
        let d_stats = stats.iter().find(|s| s.level == "D");
        assert!(d_stats.is_some(), "D level should appear in stats");
        assert_eq!(d_stats.unwrap().total, 2);
        assert_eq!(d_stats.unwrap().seen, 2);
    }

    #[test]
    fn test_add_discovered_word_case_insensitive_duplicate() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        drop(conn);

        let w1 = add_discovered_word(&pool, &uid, "Mariposa", "es", None).unwrap();
        let w2 = add_discovered_word(&pool, &uid, "mariposa", "es", None).unwrap();
        assert_eq!(
            w1, w2,
            "Same word with different case should return same ID"
        );
    }

    #[test]
    fn test_ensure_words_seen_marks_existing_and_adds_new() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        insert_test_word(&conn, "hola", "A1", "es");
        insert_test_word(&conn, "gato", "A2", "es");
        drop(conn);

        ensure_words_seen(&pool, &uid, &["hola".into(), "gato".into()], "es").unwrap();

        let conn = pool.conn().unwrap();
        let seen_count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM user_vocab WHERE user_id = ?1 AND mastery >= 1",
                params![uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(seen_count, 2);
    }

    #[test]
    fn test_ensure_words_seen_adds_discovered_for_missing_words() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        insert_test_word(&conn, "hola", "A1", "es");
        drop(conn);

        ensure_words_seen(&pool, &uid, &["hola".into(), "desconocido".into()], "es").unwrap();

        let conn = pool.conn().unwrap();
        let d_count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM vocab_bank WHERE cefr_level = 'D' AND language = 'es' AND LOWER(word) = LOWER('desconocido')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(d_count, 1);

        let seen_count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM user_vocab WHERE user_id = ?1 AND word_id IN (SELECT id FROM vocab_bank WHERE cefr_level = 'D')",
                params![uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(seen_count, 1, "Discovered word should also be marked seen");
    }

    #[test]
    fn test_import_vocab_bank_reconciles_stale_and_duplicate_d_words() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        // Simulate a historical D-level duplicate for 'hola' (which is A1 in es)
        let dup_d = insert_test_word(&conn, "hola", "D", "es");
        // Simulate a retired graded word that has user progress -> should move to D
        let retired_used = insert_test_word(&conn, "zzz_retired_used", "A2", "es");
        // Simulate a retired graded word with no user progress -> should be deleted
        let _retired_unused = insert_test_word(&conn, "zzz_retired_unused", "A2", "es");

        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source, updated_at)
             VALUES (?1, ?2, 2, 'vocab_review', '2026-08-01 10:00:00')",
            params![uid, dup_d],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source, updated_at)
             VALUES (?1, ?2, 1, 'news_reading', '2026-08-02 10:00:00')",
            params![uid, retired_used],
        )
        .unwrap();
        drop(conn);

        import_vocab_bank(&pool).unwrap();

        let conn = pool.conn().unwrap();
        // 'hola' must no longer exist at level D, and mastery=2 should survive at A1
        let hola_d_count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM vocab_bank WHERE language = 'es' AND LOWER(word) = 'hola' AND cefr_level = 'D'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hola_d_count, 0);

        let hola_mastery: i32 = conn
            .query_row(
                "SELECT uv.mastery FROM user_vocab uv
                 JOIN vocab_bank vb ON vb.id = uv.word_id
                 WHERE uv.user_id = ?1 AND vb.language = 'es' AND LOWER(vb.word) = 'hola' AND vb.cefr_level = 'A1'",
                params![uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hola_mastery, 2);

        // Retired used word should now live at level D, keeping mastery=1
        let retired_used_level: String = conn
            .query_row(
                "SELECT vb.cefr_level FROM user_vocab uv
                 JOIN vocab_bank vb ON vb.id = uv.word_id
                 WHERE uv.user_id = ?1 AND vb.word = 'zzz_retired_used'",
                params![uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(retired_used_level, "D");

        // Retired unused word should be removed from vocab_bank
        let unused_count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM vocab_bank WHERE word = 'zzz_retired_unused'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(unused_count, 0);
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct VocabWord {
    pub id: i32,
    pub word: String,
    pub lemma: Option<String>,
    pub pos: Option<String>,
    pub cefr_level: String,
    pub language: String,
    pub definition_zh: Option<String>,
    pub definition_es: Option<String>,
    pub example: Option<String>,
    pub frequency: i32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct VocabStats {
    pub total_known: i32,
    pub total_learning: i32,
    pub total: i32,
}

/// Import vocabulary bank from embedded JSON. Idempotent: a content
/// fingerprint avoids walking the full word list again until the embedded
/// source changes, and `INSERT OR IGNORE` protects existing rows.
///
/// This is invoked on every startup so that updating the JSON source
/// (e.g. adding a new graded list) propagates to existing databases on the
/// next launch. The function tolerates new top-level language keys — any
/// language not in `language_label_to_code` is stored verbatim.
pub fn import_vocab_bank(db: &DatabasePool) -> Result<i32, String> {
    let fingerprint = vocabulary_fingerprint(VOCAB_JSON);
    let mut conn = db.conn()?;
    let imported_fingerprint: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![VOCAB_IMPORT_FINGERPRINT_KEY],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("Failed to read vocabulary import fingerprint: {e}"))?;

    if imported_fingerprint.as_deref() == Some(fingerprint.as_str()) {
        log::debug!("Vocab bank content unchanged; skipping import");
        return Ok(0);
    }

    // Parse embedded vocabulary JSON
    let vocab_json: serde_json::Value = serde_json::from_str(VOCAB_JSON)
        .map_err(|e| format!("Failed to parse vocabulary JSON: {}", e))?;

    // A transaction turns thousands of individual durable writes into one
    // commit. On Android this cuts a cold-start import from tens of seconds
    // to well under a second on typical devices.
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to start vocabulary import transaction: {e}"))?;

    let mut total_inserted = 0i32;

    let data = vocab_json
        .get("data")
        .ok_or("No 'data' field in vocabulary JSON")?;

    let mut canonical_keys: Vec<(String, String, String)> = Vec::new();

    for (language, levels) in data.as_object().ok_or("Invalid data structure")? {
        let lang_code = match language.as_str() {
            "Espanol" => "es",
            "中文" => "zh",
            "English" => "en",
            _ => language.as_str(),
        };

        for (level, words_str) in levels.as_object().ok_or("Invalid levels structure")? {
            let words_text = words_str.as_str().ok_or("Invalid words value")?;
            let words: Vec<&str> = words_text
                .split(',')
                .map(|w| w.trim())
                .filter(|w| !w.is_empty())
                .collect();

            for (idx, word) in words.iter().enumerate() {
                let inserted = tx
                    .execute(
                        "INSERT OR IGNORE INTO vocab_bank (word, lemma, pos, cefr_level, language, frequency)
                         VALUES (?1, ?2, NULL, ?3, ?4, ?5)",
                        params![word, word, level, lang_code, (words.len() as i32 - idx as i32)],
                    )
                    .map_err(|e| format!("Failed to insert vocab word '{}': {}", word, e))?;
                total_inserted += inserted as i32;
                canonical_keys.push((
                    lang_code.to_string(),
                    level.to_string(),
                    (*word).to_string(),
                ));
            }
        }
    }

    reconcile_vocab_bank_tx(&tx, &canonical_keys)?;

    tx.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![VOCAB_IMPORT_FINGERPRINT_KEY, fingerprint],
    )
    .map_err(|e| format!("Failed to save vocabulary import fingerprint: {e}"))?;

    let total_in_db: i32 = tx
        .query_row("SELECT COUNT(*) FROM vocab_bank", [], |row| row.get(0))
        .unwrap_or(0);

    tx.commit()
        .map_err(|e| format!("Failed to commit vocabulary import: {e}"))?;

    log::info!(
        "Vocab bank import: inserted {} new, total in DB {}",
        total_inserted,
        total_in_db
    );
    Ok(total_inserted)
}

fn merge_user_vocab_word_id_tx(
    tx: &rusqlite::Transaction<'_>,
    from_word_id: i32,
    to_word_id: i32,
) -> Result<(), String> {
    if from_word_id == to_word_id {
        return Ok(());
    }
    let mut stmt = tx
        .prepare("SELECT user_id, mastery, source, updated_at FROM user_vocab WHERE word_id = ?1")
        .map_err(|e| format!("Failed to prepare user_vocab merge query: {e}"))?;
    let rows: Vec<(String, i32, Option<String>, String)> = stmt
        .query_map(params![from_word_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .map_err(|e| format!("Failed to read user_vocab merge rows: {e}"))?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);

    for (user_id, mastery, source, updated_at) in rows {
        tx.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(user_id, word_id) DO UPDATE SET
               mastery = MAX(user_vocab.mastery, excluded.mastery),
               source = CASE
                 WHEN excluded.mastery > user_vocab.mastery THEN excluded.source
                 WHEN excluded.mastery = user_vocab.mastery
                      AND COALESCE(user_vocab.source, '') IN ('', 'news_auto')
                      AND COALESCE(excluded.source, '') != '' THEN excluded.source
                 WHEN excluded.mastery = user_vocab.mastery
                      AND excluded.updated_at > user_vocab.updated_at
                      AND COALESCE(excluded.source, '') NOT IN ('', 'news_auto') THEN excluded.source
                 ELSE user_vocab.source
               END,
               updated_at = MAX(user_vocab.updated_at, excluded.updated_at)",
            params![user_id, to_word_id, mastery, source, updated_at],
        )
        .map_err(|e| format!("Failed to merge user_vocab row: {e}"))?;
    }

    tx.execute(
        "DELETE FROM user_vocab WHERE word_id = ?1",
        params![from_word_id],
    )
    .map_err(|e| format!("Failed to clean merged user_vocab rows: {e}"))?;
    Ok(())
}

/// Align `vocab_bank` with the embedded `vocabulary.json` while preserving all
/// existing `user_vocab` progress:
/// - Duplicates across levels or `D`-level copies of graded words merge onto
///   the canonical graded `word_id` keeping `MAX(mastery)`.
/// - Retired graded words with user progress move to `'D'`; unused retired
///   graded words are removed so `A1..B2` totals match across all devices.
fn reconcile_vocab_bank_tx(
    tx: &rusqlite::Transaction<'_>,
    canonical_keys: &[(String, String, String)],
) -> Result<(), String> {
    use std::collections::{HashMap, HashSet};

    let mut stmt = tx
        .prepare("SELECT id, word, cefr_level, language FROM vocab_bank ORDER BY id ASC")
        .map_err(|e| format!("Failed to scan vocab_bank for reconciliation: {e}"))?;
    let all_rows: Vec<(i32, String, String, String)> = stmt
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .map_err(|e| format!("Failed to read vocab_bank rows: {e}"))?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);

    let mut exact_ids: HashMap<(String, String, String), i32> =
        HashMap::with_capacity(all_rows.len());
    for (id, word, level, lang) in &all_rows {
        exact_ids
            .entry((lang.clone(), level.clone(), word.clone()))
            .or_insert(*id);
    }

    let mut canonical_by_lower: HashMap<(String, String), i32> =
        HashMap::with_capacity(canonical_keys.len());
    for (lang, level, word) in canonical_keys {
        if let Some(&canon_id) = exact_ids.get(&(lang.clone(), level.clone(), word.clone())) {
            canonical_by_lower
                .entry((lang.clone(), word.to_lowercase()))
                .or_insert(canon_id);
        }
    }

    let mut ref_stmt = tx
        .prepare("SELECT DISTINCT word_id FROM user_vocab")
        .map_err(|e| format!("Failed to scan user_vocab references: {e}"))?;
    let referenced: HashSet<i32> = ref_stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| format!("Failed to read user_vocab references: {e}"))?
        .filter_map(Result::ok)
        .collect();
    drop(ref_stmt);

    let mut d_ids_by_lower: HashMap<(String, String), i32> = HashMap::new();
    let mut merged_count = 0usize;
    let mut deleted_count = 0usize;

    // First pass: deduplicate D-level rows that do NOT belong to canonical graded lists.
    for (id, word, level, lang) in &all_rows {
        if level != "D" {
            continue;
        }
        let lower_key = (lang.clone(), word.to_lowercase());
        if canonical_by_lower.contains_key(&lower_key) {
            continue;
        }
        if let Some(&keep_id) = d_ids_by_lower.get(&lower_key) {
            if referenced.contains(id) {
                merge_user_vocab_word_id_tx(tx, *id, keep_id)?;
                merged_count += 1;
            }
            tx.execute("DELETE FROM vocab_bank WHERE id = ?1", params![id])
                .map_err(|e| format!("Failed to delete duplicate D word: {e}"))?;
            deleted_count += 1;
        } else {
            d_ids_by_lower.insert(lower_key, *id);
        }
    }

    // Second pass: reconcile D-level copies of graded words & stale graded rows.
    for (id, word, level, lang) in &all_rows {
        let lower_key = (lang.clone(), word.to_lowercase());
        if let Some(&canon_id) = canonical_by_lower.get(&lower_key) {
            if *id != canon_id {
                if referenced.contains(id) {
                    merge_user_vocab_word_id_tx(tx, *id, canon_id)?;
                    merged_count += 1;
                }
                tx.execute("DELETE FROM vocab_bank WHERE id = ?1", params![id])
                    .map_err(|e| format!("Failed to delete stale vocab_bank row: {e}"))?;
                deleted_count += 1;
            }
        } else if level != "D" {
            if referenced.contains(id) {
                let target_d_id = if let Some(&existing_d) = d_ids_by_lower.get(&lower_key) {
                    existing_d
                } else {
                    tx.execute(
                        "INSERT OR IGNORE INTO vocab_bank (word, lemma, cefr_level, language, frequency)
                         VALUES (?1, ?1, 'D', ?2, 0)",
                        params![word, lang],
                    )
                    .map_err(|e| format!("Failed to preserve retired word '{}': {e}", word))?;
                    let new_d: i32 = tx
                        .query_row(
                            "SELECT id FROM vocab_bank WHERE LOWER(word) = LOWER(?1) AND language = ?2 AND cefr_level = 'D' LIMIT 1",
                            params![word, lang],
                            |row| row.get(0),
                        )
                        .map_err(|e| format!("Failed to look up preserved D word '{}': {e}", word))?;
                    d_ids_by_lower.insert(lower_key, new_d);
                    new_d
                };
                merge_user_vocab_word_id_tx(tx, *id, target_d_id)?;
                merged_count += 1;
            }
            tx.execute("DELETE FROM vocab_bank WHERE id = ?1", params![id])
                .map_err(|e| format!("Failed to remove retired graded word: {e}"))?;
            deleted_count += 1;
        }
    }

    if merged_count > 0 || deleted_count > 0 {
        log::info!(
            "Vocab bank reconciled: merged {} user_vocab refs, removed {} stale/duplicate vocab_bank rows",
            merged_count,
            deleted_count
        );
    }
    Ok(())
}

/// Wipe `vocab_bank` (and the dependent `user_vocab` rows) and re-run the
/// default import. Used when the JSON source changes in a way that can't
/// be expressed as a pure-additive diff (e.g. relabelling a level).
pub fn reimport_vocab_bank(db: &DatabasePool) -> Result<i32, String> {
    let conn = db.conn()?;

    conn.execute("DELETE FROM user_vocab", [])
        .map_err(|e| format!("Failed to clear user_vocab: {}", e))?;
    let cleared = conn
        .execute("DELETE FROM vocab_bank", [])
        .map_err(|e| format!("Failed to clear vocab_bank: {}", e))?;
    conn.execute(
        "DELETE FROM app_settings WHERE key = ?1",
        params![VOCAB_IMPORT_FINGERPRINT_KEY],
    )
    .map_err(|e| format!("Failed to clear vocabulary import fingerprint: {e}"))?;
    log::info!("Reimport: cleared {} existing vocab rows", cleared);

    // Release the lock before re-importing (import_vocab_bank will re-acquire it).
    drop(conn);
    import_vocab_bank(db)
}

/// Initialize user vocabulary based on CEFR level from wizard
pub fn init_user_vocab(
    _db: &DatabasePool,
    _user_id: &str,
    _cefr_level: &str,
) -> Result<(), String> {
    log::info!("init_user_vocab is a no-op: all words start as unseen");
    Ok(())
}

/// Update word mastery level
pub fn update_word_mastery(
    db: &DatabasePool,
    user_id: &str,
    word_id: i32,
    mastery: i32,
    source: &str,
) -> Result<(), String> {
    let conn = db.conn()?;

    conn.execute(
        "INSERT INTO user_vocab (user_id, word_id, mastery, source, updated_at)
         VALUES (?1, ?2, ?3, ?4, datetime('now'))
         ON CONFLICT(user_id, word_id) DO UPDATE SET
         mastery = ?3, source = ?4, updated_at = datetime('now')",
        params![user_id, word_id, mastery, source],
    )
    .map_err(|e| format!("Failed to update word mastery: {}", e))?;

    log::debug!(
        "Word mastery updated: user={} word={} mastery={} source={}",
        user_id,
        word_id,
        mastery,
        source
    );
    drop(conn);
    if let Err(e) = crate::modules::vocab_bridge::sync_word_mastery_to_engine(
        db, user_id, word_id, mastery, source,
    ) {
        log::warn!("Vocab -> engine bridge failed: {}", e);
    }
    Ok(())
}

/// Get unknown words for AI rewriting selection
pub fn get_unknown_words(
    db: &DatabasePool,
    user_id: &str,
    cefr_level: &str,
    limit: i32,
    target_lang: &str,
) -> Result<Vec<VocabWord>, String> {
    let conn = db.conn()?;

    let mut stmt = conn
        .prepare(
            "SELECT v.id, v.word, v.lemma, v.pos, v.cefr_level, v.language,
                v.definition_zh, v.definition_es, v.example, v.frequency
         FROM vocab_bank v
         LEFT JOIN user_vocab uv ON v.id = uv.word_id AND uv.user_id = ?1
         WHERE (uv.mastery IS NULL OR uv.mastery < 2)
           AND v.cefr_level <= ?2
           AND v.language = ?4
         ORDER BY v.frequency DESC
         LIMIT ?3",
        )
        .map_err(|e| format!("Query error: {}", e))?;

    let words: Vec<VocabWord> = stmt
        .query_map(params![user_id, cefr_level, limit, target_lang], |row| {
            Ok(VocabWord {
                id: row.get(0)?,
                word: row.get(1)?,
                lemma: row.get(2)?,
                pos: row.get(3)?,
                cefr_level: row.get(4)?,
                language: row.get(5)?,
                definition_zh: row.get(6)?,
                definition_es: row.get(7)?,
                example: row.get(8)?,
                frequency: row.get(9)?,
            })
        })
        .map_err(|e| format!("Failed to query unknown words: {}", e))?
        .filter_map(|r| r.ok())
        .collect();

    Ok(words)
}

/// Get vocabulary statistics for a user, scoped to the given target language.
pub fn get_user_vocab_stats(
    db: &DatabasePool,
    user_id: &str,
    target_lang: &str,
) -> Result<VocabStats, String> {
    let conn = db.conn()?;

    let total: i32 = conn
        .query_row(
            "SELECT COUNT(*) FROM vocab_bank WHERE language = ?1",
            params![target_lang],
            |row| row.get(0),
        )
        .unwrap_or(0);

    let known: i32 = conn
        .query_row(
            "SELECT COUNT(*) FROM user_vocab uv
             JOIN vocab_bank vb ON vb.id = uv.word_id
             WHERE uv.user_id = ?1 AND vb.language = ?2 AND uv.mastery >= 2",
            params![user_id, target_lang],
            |row| row.get(0),
        )
        .unwrap_or(0);

    let learning: i32 = conn
        .query_row(
            "SELECT COUNT(*) FROM user_vocab uv
             JOIN vocab_bank vb ON vb.id = uv.word_id
             WHERE uv.user_id = ?1 AND vb.language = ?2 AND uv.mastery = 1",
            params![user_id, target_lang],
            |row| row.get(0),
        )
        .unwrap_or(0);

    Ok(VocabStats {
        total_known: known,
        total_learning: learning,
        total,
    })
}

// ─── New structures for Vocab module ───

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct UserVocabWord {
    pub id: i32,
    pub word: String,
    pub lemma: Option<String>,
    pub pos: Option<String>,
    pub cefr_level: String,
    pub mastery: Option<i32>,
    pub source: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LevelStats {
    pub level: String,
    pub total: i32,
    pub unseen: i32,
    pub seen: i32,
    pub mastered: i32,
}

/// Get user vocab words by level with mastery status
pub fn get_user_vocab_by_level(
    db: &DatabasePool,
    user_id: &str,
    language: &str,
    cefr_level: &str,
) -> Result<Vec<UserVocabWord>, String> {
    let conn = db.conn()?;

    let mut stmt = conn
        .prepare(
            "SELECT vb.id, vb.word, vb.lemma, vb.pos, vb.cefr_level,
                uv.mastery, uv.source, uv.updated_at
         FROM vocab_bank vb
         LEFT JOIN user_vocab uv ON vb.id = uv.word_id AND uv.user_id = ?1
         WHERE vb.language = ?2 AND vb.cefr_level = ?3
         ORDER BY vb.frequency DESC",
        )
        .map_err(|e| format!("Query error: {}", e))?;

    let words: Vec<UserVocabWord> = stmt
        .query_map(params![user_id, language, cefr_level], |row| {
            Ok(UserVocabWord {
                id: row.get(0)?,
                word: row.get(1)?,
                lemma: row.get(2)?,
                pos: row.get(3)?,
                cefr_level: row.get(4)?,
                mastery: row.get(5)?,
                source: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })
        .map_err(|e| format!("Failed to query user vocab: {}", e))?
        .filter_map(|r| r.ok())
        .collect();

    Ok(words)
}

/// Get vocabulary statistics grouped by CEFR level
pub fn get_user_vocab_stats_by_level(
    db: &DatabasePool,
    user_id: &str,
    language: &str,
) -> Result<Vec<LevelStats>, String> {
    let conn = db.conn()?;

    let mut stmt = conn
        .prepare(
            "SELECT vb.cefr_level,
                COUNT(*) as total,
                COUNT(*) - COUNT(uv.mastery) as unseen,
                SUM(CASE WHEN uv.mastery = 1 THEN 1 ELSE 0 END) as seen,
                SUM(CASE WHEN uv.mastery >= 2 THEN 1 ELSE 0 END) as mastered
         FROM vocab_bank vb
         LEFT JOIN user_vocab uv ON vb.id = uv.word_id AND uv.user_id = ?1
         WHERE vb.language = ?2
         GROUP BY vb.cefr_level
         ORDER BY vb.cefr_level",
        )
        .map_err(|e| format!("Query error: {}", e))?;

    let mut stats: Vec<LevelStats> = stmt
        .query_map(params![user_id, language], |row| {
            Ok(LevelStats {
                level: row.get(0)?,
                total: row.get(1)?,
                unseen: row.get(2)?,
                seen: row.get(3)?,
                mastered: row.get(4)?,
            })
        })
        .map_err(|e| format!("Failed to query level stats: {}", e))?
        .filter_map(|r| r.ok())
        .collect();

    // Always show the D (Discovered) level card, even when it has zero words,
    // so the user knows the collection exists.
    if !stats.iter().any(|s| s.level == "D") {
        stats.push(LevelStats {
            level: "D".to_string(),
            total: 0,
            unseen: 0,
            seen: 0,
            mastered: 0,
        });
    }

    Ok(stats)
}

/// Mark words as seen (mastery=1) when they appear in a read article.
/// Only inserts if no user_vocab record exists yet (respects existing user choices).
pub fn mark_words_seen(db: &DatabasePool, user_id: &str, word_ids: &[i32]) -> Result<(), String> {
    if word_ids.is_empty() {
        return Ok(());
    }

    let conn = db.conn()?;

    let placeholders: Vec<String> = (0..word_ids.len()).map(|i| format!("?{}", i + 2)).collect();
    let sql = format!(
        "INSERT OR IGNORE INTO user_vocab (user_id, word_id, mastery, source, updated_at)
         SELECT ?1, id, 1, 'news_reading', datetime('now')
         FROM vocab_bank WHERE id IN ({})",
        placeholders.join(",")
    );

    let mut params_vec: Vec<Box<dyn ToSql>> = vec![Box::new(user_id.to_string())];
    for wid in word_ids {
        params_vec.push(Box::new(*wid));
    }
    let param_refs: Vec<&dyn ToSql> = params_vec.iter().map(|p| p.as_ref()).collect();

    conn.execute(&sql, param_refs.as_slice())
        .map_err(|e| format!("Failed to mark words seen: {}", e))?;

    log::debug!(
        "Marked {} words as seen for user {}",
        word_ids.len(),
        user_id
    );
    Ok(())
}

/// Look up word IDs by text (case-insensitive) for a given language
pub fn lookup_word_ids(
    db: &DatabasePool,
    words: &[String],
    language: &str,
) -> Result<Vec<i32>, String> {
    if words.is_empty() {
        return Ok(vec![]);
    }

    let conn = db.conn()?;

    let placeholders: Vec<String> = (0..words.len()).map(|i| format!("?{}", i + 2)).collect();
    let sql = format!(
        "SELECT DISTINCT v.id FROM vocab_bank v
         WHERE LOWER(v.word) IN ({}) AND v.language = ?1",
        placeholders.join(",")
    );

    let mut params_vec: Vec<Box<dyn ToSql>> = vec![Box::new(language.to_string())];
    for w in words {
        params_vec.push(Box::new(w.to_lowercase()));
    }
    let param_refs: Vec<&dyn ToSql> = params_vec.iter().map(|p| p.as_ref()).collect();

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Query error: {}", e))?;

    let ids: Vec<i32> = stmt
        .query_map(param_refs.as_slice(), |row| row.get(0))
        .map_err(|e| format!("Failed to lookup word IDs: {}", e))?
        .filter_map(|r| r.ok())
        .collect();

    Ok(ids)
}

/// Look up word mastery for given words (case-insensitive) for a user and language.
/// Returns a map of lowercase word -> mastery (1: unfamiliar/learning, 2: mastered).
pub fn get_words_mastery_map(
    db: &DatabasePool,
    user_id: &str,
    words: &[String],
    language: &str,
) -> Result<std::collections::HashMap<String, i32>, String> {
    if words.is_empty() {
        return Ok(std::collections::HashMap::new());
    }

    let conn = db.conn()?;
    let placeholders: Vec<String> = (0..words.len()).map(|i| format!("?{}", i + 3)).collect();
    let sql = format!(
        "SELECT LOWER(v.word), uv.mastery
         FROM vocab_bank v
         JOIN user_vocab uv ON uv.word_id = v.id
         WHERE uv.user_id = ?1 AND v.language = ?2 AND LOWER(v.word) IN ({})",
        placeholders.join(",")
    );

    let mut params_vec: Vec<Box<dyn ToSql>> = vec![
        Box::new(user_id.to_string()),
        Box::new(language.to_string()),
    ];
    for w in words {
        params_vec.push(Box::new(w.trim().to_lowercase()));
    }
    let param_refs: Vec<&dyn ToSql> = params_vec.iter().map(|p| p.as_ref()).collect();

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Query error: {}", e))?;

    let rows = stmt
        .query_map(param_refs.as_slice(), |row| {
            let word: String = row.get(0)?;
            let mastery: i32 = row.get(1)?;
            Ok((word, mastery))
        })
        .map_err(|e| format!("Failed to lookup word mastery: {}", e))?;

    let mut map = std::collections::HashMap::new();
    for item in rows.flatten() {
        map.insert(item.0, item.1);
    }

    Ok(map)
}

/// Add a word that is not in the pre-imported graded vocabulary to the
/// "D" (Discovered) level of `vocab_bank`, then mark it as seen
/// (mastery=1, source='news_reading') in `user_vocab`.  If the word
/// already exists in `vocab_bank` (at *any* level, not just D), this
/// is a no-op — it simply returns the existing `word_id`.
///
/// Returns the `vocab_bank.id` of the (existing or new) row.
pub fn add_discovered_word(
    db: &DatabasePool,
    user_id: &str,
    word: &str,
    language: &str,
    context: Option<&str>,
) -> Result<i32, String> {
    let conn = db.conn()?;

    // Check if the word already exists in vocab_bank (any level).
    let existing_id: Option<i32> = conn
        .query_row(
            "SELECT id FROM vocab_bank WHERE LOWER(word) = LOWER(?1) AND language = ?2 LIMIT 1",
            params![word, language],
            |row| row.get(0),
        )
        .ok();

    let word_id = if let Some(id) = existing_id {
        id
    } else {
        conn.execute(
            "INSERT OR IGNORE INTO vocab_bank (word, lemma, cefr_level, language, frequency, example)
             VALUES (?1, ?1, 'D', ?2, 0, ?3)",
            params![word, language, context.unwrap_or("")],
        )
        .map_err(|e| format!("Failed to insert discovered word '{}': {}", word, e))?;

        // If INSERT OR IGNORE was a no-op due to a concurrent insert under a
        // different case form, fall back to querying the id.
        conn.query_row(
            "SELECT id FROM vocab_bank WHERE LOWER(word) = LOWER(?1) AND language = ?2 AND cefr_level = 'D' LIMIT 1",
            params![word, language],
            |row| row.get(0),
        )
        .map_err(|e| format!("Failed to get id for discovered word '{}': {}", word, e))?
    };

    // Mark as seen (mastery=1) with INSERT OR IGNORE so we never
    // downgrade an existing mastery level.
    conn.execute(
        "INSERT OR IGNORE INTO user_vocab (user_id, word_id, mastery, source, updated_at)
         VALUES (?1, ?2, 1, 'news_reading', datetime('now'))",
        params![user_id, word_id],
    )
    .map_err(|e| {
        format!(
            "Failed to set mastery for discovered word '{}': {}",
            word, e
        )
    })?;

    log::debug!(
        "Discovered word: user={} word={} language={} id={}",
        user_id,
        word,
        language,
        word_id
    );

    drop(conn);
    if let Err(e) = crate::modules::vocab_bridge::sync_word_mastery_to_engine(
        db,
        user_id,
        word_id,
        1,
        "news_reading",
    ) {
        log::warn!("Discovered word -> engine bridge failed: {}", e);
    }

    Ok(word_id)
}

/// Ensure every word in `words` is tracked for the user:
/// - If the word already exists in `vocab_bank` (any level), mark it as
///   seen (mastery=1) via `INSERT OR IGNORE` (never downgrades).
/// - If the word does NOT exist in `vocab_bank`, insert it into the "D"
///   (Discovered) level, then mark it seen.
///
/// This is the batch equivalent of `mark_words_seen` + `add_discovered_word`,
/// called automatically after an article is rewritten so that *all* words
/// — including those outside the pre-imported CEFR-graded vocabulary — are
/// captured in one pass, without requiring the user to manually tap each
/// unknown word.
pub fn ensure_words_seen(
    db: &DatabasePool,
    user_id: &str,
    words: &[String],
    language: &str,
) -> Result<(), String> {
    if words.is_empty() {
        return Ok(());
    }

    let conn = db.conn()?;

    for word in words {
        let existing_id: Option<i32> = conn
            .query_row(
                "SELECT id FROM vocab_bank
                 WHERE LOWER(word) = LOWER(?1) AND language = ?2
                 LIMIT 1",
                params![word, language],
                |row| row.get(0),
            )
            .ok();

        let word_id = if let Some(id) = existing_id {
            id
        } else {
            conn.execute(
                "INSERT OR IGNORE INTO vocab_bank
                    (word, lemma, cefr_level, language, frequency)
                 VALUES (?1, ?1, 'D', ?2, 0)",
                params![word, language],
            )
            .map_err(|e| format!("Failed to insert discovered word '{}': {}", word, e))?;

            conn.query_row(
                "SELECT id FROM vocab_bank
                 WHERE LOWER(word) = LOWER(?1) AND language = ?2 AND cefr_level = 'D'
                 LIMIT 1",
                params![word, language],
                |row| row.get(0),
            )
            .map_err(|e| format!("Failed to get id for discovered word '{}': {}", word, e))?
        };

        conn.execute(
            "INSERT OR IGNORE INTO user_vocab (user_id, word_id, mastery, source, updated_at)
             VALUES (?1, ?2, 1, 'news_auto', datetime('now'))",
            params![user_id, word_id],
        )
        .map_err(|e| format!("Failed to mark word '{}' seen: {}", word, e))?;
    }

    log::debug!(
        "ensure_words_seen: processed {} words for user {} ({})",
        words.len(),
        user_id,
        language
    );

    Ok(())
}

/// Reset all user_vocab records for a given level back to unseen
pub fn reset_user_vocab_by_level(
    db: &DatabasePool,
    user_id: &str,
    language: &str,
    cefr_level: &str,
) -> Result<(), String> {
    let conn = db.conn()?;

    let deleted = conn
        .execute(
            "DELETE FROM user_vocab WHERE user_id = ?1 AND word_id IN (
                SELECT id FROM vocab_bank WHERE language = ?2 AND cefr_level = ?3
            )",
            params![user_id, language, cefr_level],
        )
        .map_err(|e| format!("Failed to reset vocab: {}", e))?;

    log::info!(
        "Reset {} user_vocab records for {} {} {}",
        deleted,
        user_id,
        language,
        cefr_level
    );
    Ok(())
}

#[cfg(test)]
mod reset_tests {
    use super::*;

    fn test_pool() -> DatabasePool {
        DatabasePool::new_in_memory()
    }

    fn create_test_user(conn: &rusqlite::Connection) -> String {
        let id = "test-user-id";
        conn.execute(
            "INSERT INTO users (id, nickname) VALUES (?1, 'TestUser')",
            params![id],
        )
        .unwrap();
        id.to_string()
    }

    fn insert_test_word(conn: &rusqlite::Connection, word: &str, level: &str, lang: &str) -> i32 {
        conn.execute(
            "INSERT INTO vocab_bank (word, lemma, pos, cefr_level, language, frequency)
             VALUES (?1, ?2, 'noun', ?3, ?4, 100)",
            params![word, word, level, lang],
        )
        .unwrap();
        conn.last_insert_rowid() as i32
    }

    #[test]
    fn test_reset_deletes_user_vocab_records() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let w1 = insert_test_word(&conn, "hola", "A1", "es");
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 2, 'test')",
            params![uid, w1],
        )
        .unwrap();
        drop(conn);

        reset_user_vocab_by_level(&pool, &uid, "es", "A1").unwrap();

        let conn = pool.conn().unwrap();
        let count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM user_vocab WHERE user_id = ?1",
                params![uid],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0, "All user_vocab records for A1 should be deleted");
    }

    #[test]
    fn test_reset_only_deletes_specified_level() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        let w1 = insert_test_word(&conn, "hola", "A1", "es");
        let w2 = insert_test_word(&conn, "adios", "A2", "es");
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 2, 'test')",
            params![uid, w1],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO user_vocab (user_id, word_id, mastery, source) VALUES (?1, ?2, 1, 'test')",
            params![uid, w2],
        )
        .unwrap();
        drop(conn);

        reset_user_vocab_by_level(&pool, &uid, "es", "A1").unwrap();

        let conn = pool.conn().unwrap();
        let count: i32 = conn
            .query_row(
                "SELECT COUNT(*) FROM user_vocab WHERE user_id = ?1",
                params![uid],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "A2 record should remain");
    }

    #[test]
    fn test_reset_idempotent() {
        let pool = test_pool();
        let conn = pool.conn().unwrap();
        let uid = create_test_user(&conn);
        drop(conn);

        let r1 = reset_user_vocab_by_level(&pool, &uid, "es", "A1");
        let r2 = reset_user_vocab_by_level(&pool, &uid, "es", "A1");
        assert!(r1.is_ok());
        assert!(r2.is_ok());
    }
}
