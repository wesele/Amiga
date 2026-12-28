/// Database migration definitions
/// Each migration: (version_number, description, SQL)
pub fn all_migrations() -> Vec<(i32, &'static str, &'static str)> {
    vec![
        (1, "Initial schema - core tables", MIGRATION_V1),
        (2, "Add bilingual_cache to news_articles", MIGRATION_V2),
        (
            3,
            "Add prompts table for LLM prompt management",
            MIGRATION_V3,
        ),
        (4, "Add chat sessions and messages tables", MIGRATION_V4),
        (5, "Add contact_type to chat_sessions", MIGRATION_V5),
        (
            6,
            "Merge user_vocab mastery 0 into unseen (drop 状态'未掌握')",
            MIGRATION_V6,
        ),
        (
            7,
            "Wipe user_vocab legacy data (was bulk-set mastery=2 by old init_user_vocab)",
            MIGRATION_V7,
        ),
        (
            8,
            "Add unique index on vocab_bank(word, cefr_level, language) and import default content (zh/en/es A1+A2) from vocabulary.json",
            MIGRATION_V8,
        ),
        (
            9,
            "Move news_articles.bilingual_cache into per-native_lang table news_bilingual_cache",
            MIGRATION_V9,
        ),
        (
            10,
            "Wipe legacy chat history and scope chat_sessions to (user_id, target_language)",
            MIGRATION_V10,
        ),
        (
            11,
            "Add age_range to users (wizard collects 4 buckets instead of exact birth_year)",
            MIGRATION_V11,
        ),
        (
            12,
            "Add unique index on news_articles(source) to prevent duplicates on refresh",
            MIGRATION_V12,
        ),
        (
            13,
            "Track current news batch visibility so refresh replaces the visible list without deleting reading history",
            MIGRATION_V13,
        ),
        (
            14,
            "Deduplicate news_reading_log rows on cloud sync import",
            MIGRATION_V14,
        ),
        (
            15,
            "Add path_section_progress for progression path lesson tracking",
            MIGRATION_V15,
        ),
        (
            16,
            "Add path_grammar_explain_cache for LLM grammar teaching cache",
            MIGRATION_V16,
        ),
        (
            17,
            "Add reading module tables: reading_topics, reading_articles, reading_tests, reading_test_attempts",
            MIGRATION_V17,
        ),
        (
            18,
            "Add speaking practice sessions and turns",
            MIGRATION_V18,
        ),
        (
            19,
            "Add Soul Mate worlds, daily episodes, and chat messages",
            MIGRATION_V19,
        ),
        (
            20,
            "Isolate Soul Mate worlds by target learning language",
            MIGRATION_V20,
        ),
        (
            21,
            "Add open_count column to streak_records for tracking daily app open count",
            MIGRATION_V21,
        ),
        (
            22,
            "Add makeup_checkin_tokens table for makeup check-in feature",
            MIGRATION_V22,
        ),
        (
            23,
            "Add reading_history and imported_articles; backfill reading history and retain only latest AI article",
            MIGRATION_V23,
        ),
        (
            24,
            "Add imported_article_chapters table for YouTube chapter splitting and learning courseware",
            MIGRATION_V24,
        ),
        (25, "Add versioned chapter teaching plans and classroom sessions", MIGRATION_V25),
        (26, "Add scientific learning engine tables (le_*)", MIGRATION_V26),
        (
            27,
            "Upgrade saved gemini-3.8-live multimodal model to gemini-4-live",
            MIGRATION_V27,
        ),
        (
            28,
            "Reconcile vocab_bank with vocabulary.json and deduplicate user_vocab",
            MIGRATION_V28,
        ),
        (
            29,
            "Mark cloud sync dirty when local learning engine state exists",
            MIGRATION_V29,
        ),
    ]
}

const MIGRATION_V29: &str = r#"
INSERT INTO app_settings (key, value)
SELECT 'cloud_sync_dirty', '1'
WHERE EXISTS (
    SELECT 1 FROM le_params WHERE placement_completed = 1 OR updated_ts > 0
)
   OR EXISTS (SELECT 1 FROM le_events)
   OR EXISTS (SELECT 1 FROM le_item_state)
ON CONFLICT(key) DO UPDATE SET value = '1';
"#;

const MIGRATION_V28: &str = r#"
-- Force import_vocab_bank() on next startup to reconcile stale graded entries
-- and merge duplicate D-level / cross-level user_vocab rows with vocabulary.json.
DELETE FROM app_settings WHERE key = 'vocab_bank_content_fingerprint';
INSERT INTO app_settings (key, value) VALUES ('cloud_sync_dirty', '1')
ON CONFLICT(key) DO UPDATE SET value = '1';
"#;

const MIGRATION_V27: &str = r#"
UPDATE app_settings
SET value = 'gemini-4-live'
WHERE key = 'multimodal_model'
  AND LOWER(REPLACE(TRIM(value), 'models/', '')) IN (
      'gemini-3.8-live',
      'gemini-3.8-live-extended-thinking'
  );
"#;

const MIGRATION_V26: &str = r#"
CREATE TABLE IF NOT EXISTS le_items (
    id TEXT PRIMARY KEY,
    target_lang TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('vocab', 'grammar', 'phonetic', 'function')),
    cefr_level TEXT NOT NULL CHECK(cefr_level IN ('A1', 'A2', 'B1', 'B2', 'C1', 'C2')),
    key_text TEXT NOT NULL,
    display_text TEXT NOT NULL,
    translation_zh TEXT NOT NULL DEFAULT '',
    weight REAL NOT NULL DEFAULT 1.0,
    meta_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(target_lang, kind, key_text)
);

CREATE INDEX IF NOT EXISTS idx_le_items_lang_level
    ON le_items(target_lang, cefr_level, kind);

CREATE TABLE IF NOT EXISTS le_item_state (
    user_id TEXT NOT NULL,
    target_lang TEXT NOT NULL,
    item_id TEXT NOT NULL REFERENCES le_items(id) ON DELETE CASCADE,
    channel TEXT NOT NULL CHECK(channel IN ('listen', 'speak')),
    stability REAL NOT NULL,
    difficulty REAL NOT NULL,
    reps INTEGER NOT NULL DEFAULT 0,
    lapses INTEGER NOT NULL DEFAULT 0,
    last_review_ts INTEGER NOT NULL,
    last_review_day TEXT NOT NULL,
    same_day_reps INTEGER NOT NULL DEFAULT 0,
    last_grade INTEGER NOT NULL DEFAULT 3,
    PRIMARY KEY (user_id, target_lang, item_id, channel)
);

CREATE INDEX IF NOT EXISTS idx_le_item_state_user_lang
    ON le_item_state(user_id, target_lang, channel);

CREATE TABLE IF NOT EXISTS le_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    event_uuid TEXT NOT NULL UNIQUE,
    user_id TEXT NOT NULL,
    target_lang TEXT NOT NULL,
    event_ts INTEGER NOT NULL,
    local_date TEXT NOT NULL,
    event_type TEXT NOT NULL CHECK(event_type IN ('review', 'task_outcome', 'placement', 'skip', 'scene_change')),
    session_id TEXT,
    task_type TEXT,
    channel TEXT CHECK(channel IN ('listen', 'speak')),
    item_id TEXT,
    grade INTEGER,
    score REAL,
    difficulty_b REAL,
    duration_sec INTEGER NOT NULL DEFAULT 0,
    is_probe INTEGER NOT NULL DEFAULT 0,
    predicted_r REAL,
    payload_json TEXT NOT NULL DEFAULT '{}'
);

CREATE INDEX IF NOT EXISTS idx_le_events_user_lang_ts
    ON le_events(user_id, target_lang, event_ts);

CREATE INDEX IF NOT EXISTS idx_le_events_user_lang_date
    ON le_events(user_id, target_lang, local_date);

CREATE TABLE IF NOT EXISTS le_task_bank (
    id TEXT PRIMARY KEY,
    target_lang TEXT NOT NULL,
    task_type TEXT NOT NULL CHECK(task_type IN ('flashcard', 'listening_comp', 'dictation', 'shadowing', 'situational_qa')),
    channel TEXT NOT NULL CHECK(channel IN ('listen', 'speak')),
    cefr_level TEXT NOT NULL CHECK(cefr_level IN ('A1', 'A2', 'B1', 'B2', 'C1', 'C2')),
    difficulty_b REAL NOT NULL DEFAULT 0.0,
    est_duration_sec INTEGER NOT NULL DEFAULT 45,
    target_item_ids_json TEXT NOT NULL DEFAULT '[]',
    content_json TEXT NOT NULL DEFAULT '{}',
    audio_ref TEXT,
    source TEXT NOT NULL DEFAULT 'builtin',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_le_task_bank_lookup
    ON le_task_bank(target_lang, task_type, cefr_level);

CREATE TABLE IF NOT EXISTS le_daily_snapshot (
    user_id TEXT NOT NULL,
    target_lang TEXT NOT NULL,
    local_date TEXT NOT NULL,
    listen_level_val REAL NOT NULL,
    speak_level_val REAL NOT NULL,
    listen_sigma REAL NOT NULL,
    speak_sigma REAL NOT NULL,
    study_minutes REAL NOT NULL DEFAULT 0.0,
    effective_gain REAL NOT NULL DEFAULT 0.0,
    saturation_ratio REAL NOT NULL DEFAULT 0.0,
    PRIMARY KEY (user_id, target_lang, local_date)
);

CREATE TABLE IF NOT EXISTS le_params (
    user_id TEXT NOT NULL,
    target_lang TEXT NOT NULL,
    listen_theta REAL NOT NULL DEFAULT -2.5,
    listen_sigma REAL NOT NULL DEFAULT 1.2,
    speak_theta REAL NOT NULL DEFAULT -2.7,
    speak_sigma REAL NOT NULL DEFAULT 1.2,
    stability_scale REAL NOT NULL DEFAULT 1.0,
    decay_scale REAL NOT NULL DEFAULT 1.0,
    daily_goal_minutes INTEGER NOT NULL DEFAULT 20,
    placement_completed INTEGER NOT NULL DEFAULT 0,
    quiet_mode INTEGER NOT NULL DEFAULT 0,
    silent_mode INTEGER NOT NULL DEFAULT 0,
    task_skip_penalty_json TEXT NOT NULL DEFAULT '{}',
    calibration_rmse REAL,
    updated_ts INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, target_lang)
);
"#;

const MIGRATION_V25: &str = r#"
CREATE TABLE IF NOT EXISTS chapter_classrooms (
    chapter_id INTEGER PRIMARY KEY REFERENCES imported_article_chapters(id) ON DELETE CASCADE,
    plan_json TEXT NOT NULL,
    session_json TEXT,
    revision INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
"#;

const MIGRATION_V24: &str = r#"
CREATE TABLE IF NOT EXISTS imported_article_chapters (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    article_id INTEGER NOT NULL REFERENCES imported_articles(id) ON DELETE CASCADE,
    chapter_index INTEGER NOT NULL,
    title TEXT NOT NULL,
    start_para_idx INTEGER NOT NULL,
    end_para_idx INTEGER NOT NULL,
    start_sec REAL NOT NULL,
    end_sec REAL NOT NULL,
    courseware_status TEXT NOT NULL DEFAULT 'pending',
    slides_json TEXT NOT NULL DEFAULT '[]',
    viewed_pages INTEGER NOT NULL DEFAULT 0,
    total_pages INTEGER NOT NULL DEFAULT 0,
    error_message TEXT,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(article_id, chapter_index)
);

CREATE INDEX IF NOT EXISTS idx_imported_article_chapters_article
ON imported_article_chapters(article_id, chapter_index);
"#;

const MIGRATION_V23: &str = r#"
CREATE TABLE IF NOT EXISTS reading_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL,
    target_language TEXT NOT NULL,
    cefr_level TEXT NOT NULL,
    local_date TEXT NOT NULL,
    slot TEXT NOT NULL,
    topic TEXT NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'read',
    test_correct_count INTEGER,
    test_total_count INTEGER,
    completed_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS imported_articles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL,
    target_language TEXT NOT NULL,
    source_type TEXT NOT NULL DEFAULT 'youtube',
    source_url TEXT NOT NULL,
    source_id TEXT NOT NULL,
    title TEXT NOT NULL,
    channel TEXT,
    duration_sec INTEGER,
    audio_path TEXT,
    subtitles_json TEXT NOT NULL,
    cefr_level TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Backfill existing reading_articles into reading_history
INSERT INTO reading_history (
    user_id, target_language, cefr_level, local_date, slot, topic, title,
    status, test_correct_count, test_total_count, completed_at
)
SELECT
    user_id, target_language, cefr_level, local_date, slot, topic, title,
    status, test_correct_count, test_total_count, generated_at
FROM reading_articles;

-- Delete all old reading_articles, keeping only the latest one per (user_id, target_language)
DELETE FROM reading_articles
WHERE id NOT IN (
    SELECT id FROM (
        SELECT id, ROW_NUMBER() OVER (
            PARTITION BY user_id, target_language
            ORDER BY local_date DESC, slot DESC, id DESC
        ) as rn
        FROM reading_articles
    )
    WHERE rn = 1
);
"#;

const MIGRATION_V22: &str = r#"
CREATE TABLE IF NOT EXISTS makeup_checkin_tokens (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tokens INTEGER NOT NULL DEFAULT 0,
    total_earned INTEGER NOT NULL DEFAULT 0,
    last_week_rewarded INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id)
);
"#;

const MIGRATION_V21: &str = r#"
ALTER TABLE streak_records ADD COLUMN open_count INTEGER NOT NULL DEFAULT 1;
"#;

const MIGRATION_V1: &str = r#"
-- Users table (single-user local mode)
CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY,
    nickname TEXT NOT NULL DEFAULT '学习者',
    avatar TEXT NOT NULL DEFAULT '😊',
    native_language TEXT NOT NULL DEFAULT 'zh',
    country TEXT NOT NULL DEFAULT 'CN',
    gender TEXT DEFAULT 'private',
    birth_year INTEGER,
    wizard_completed INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    last_active_date TEXT
);

-- Learning goals (one per target language)
CREATE TABLE IF NOT EXISTS learning_goals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL REFERENCES users(id),
    target_language TEXT NOT NULL DEFAULT 'es',
    cefr_level TEXT NOT NULL DEFAULT 'A1',
    daily_minutes INTEGER NOT NULL DEFAULT 15,
    objective TEXT NOT NULL DEFAULT 'daily_conversation',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Built-in graded vocabulary bank
CREATE TABLE IF NOT EXISTS vocab_bank (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    word TEXT NOT NULL,
    lemma TEXT,
    pos TEXT,
    cefr_level TEXT NOT NULL,
    language TEXT NOT NULL DEFAULT 'es',
    definition_zh TEXT,
    definition_es TEXT,
    example TEXT,
    frequency INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_vocab_bank_level ON vocab_bank(cefr_level);
CREATE INDEX IF NOT EXISTS idx_vocab_bank_lang ON vocab_bank(language);

-- User vocabulary mastery tracking
CREATE TABLE IF NOT EXISTS user_vocab (
    user_id TEXT NOT NULL REFERENCES users(id),
    word_id INTEGER NOT NULL REFERENCES vocab_bank(id),
    mastery INTEGER NOT NULL DEFAULT 0,
    source TEXT,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (user_id, word_id)
);

-- News articles cache
CREATE TABLE IF NOT EXISTS news_articles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    original_title TEXT NOT NULL,
    original_body TEXT,
    rewritten_body TEXT,
    rewrite_level TEXT,
    source TEXT,
    image_url TEXT,
    region TEXT,
    hot_rank INTEGER,
    new_words TEXT,
    fetched_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_news_region ON news_articles(region);
CREATE INDEX IF NOT EXISTS idx_news_fetched ON news_articles(fetched_at);

-- News reading log
CREATE TABLE IF NOT EXISTS news_reading_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL REFERENCES users(id),
    article_id INTEGER NOT NULL REFERENCES news_articles(id),
    words_looked_up TEXT,
    words_known TEXT,
    words_unknown TEXT,
    reading_time_sec INTEGER NOT NULL DEFAULT 0,
    completed INTEGER NOT NULL DEFAULT 0,
    read_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- App settings (key-value store)
CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value TEXT
);

-- Streak records (daily activity)
CREATE TABLE IF NOT EXISTS streak_records (
    user_id TEXT NOT NULL REFERENCES users(id),
    date TEXT NOT NULL,
    articles_read INTEGER NOT NULL DEFAULT 0,
    words_learned INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, date)
);
"#;

const MIGRATION_V2: &str = r#"
ALTER TABLE news_articles ADD COLUMN bilingual_cache TEXT;
"#;

const MIGRATION_V3: &str = r#"
CREATE TABLE IF NOT EXISTS prompts (
    key TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'general',
    system_prompt TEXT NOT NULL,
    user_prompt_template TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
"#;

const MIGRATION_V4: &str = r#"
CREATE TABLE IF NOT EXISTS chat_sessions (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id),
    title TEXT NOT NULL DEFAULT '新对话',
    user_profile_json TEXT NOT NULL DEFAULT '{}',
    conversation_summary TEXT NOT NULL DEFAULT '',
    message_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_chat_sessions_user ON chat_sessions(user_id);

CREATE TABLE IF NOT EXISTS chat_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK(role IN ('user', 'assistant', 'system')),
    content TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_chat_messages_session ON chat_messages(session_id);
"#;

const MIGRATION_V5: &str = r#"
ALTER TABLE chat_sessions ADD COLUMN contact_type TEXT NOT NULL DEFAULT 'amiga';
ALTER TABLE chat_sessions ADD COLUMN last_message TEXT NOT NULL DEFAULT '';
"#;

const MIGRATION_V6: &str = r#"
-- Merge "已展示" (mastery=1) and "未掌握" (mastery=0) into a single "已展示" state.
-- Drop the obsolete mastery=0 records (now equivalent to unseen).
DELETE FROM user_vocab WHERE mastery = 0;
"#;

const MIGRATION_V7: &str = r#"
-- Reset user_vocab to recover from a legacy bug where the wizard's
-- init_user_vocab() bulk-inserted every CEFR-level word as mastery=2
-- (source='wizard_init'). That made "已掌握词汇" report inflated counts.
-- Wipe all per-user mastery rows so each user starts fresh; the no-op
-- init_user_vocab() in code means new records only appear via real
-- reading/review actions.
DELETE FROM user_vocab;
"#;

const MIGRATION_V8: &str = r#"
-- Wipe user_vocab first to satisfy the FK from user_vocab.word_id → vocab_bank.id.
-- Wiping user_vocab is acceptable here: a content update (adding Chinese / English
-- graded lists) is a reasonable moment to reset per-user mastery, which was just
-- bulk-inserted by the legacy init path in earlier versions.
DELETE FROM user_vocab;
DELETE FROM vocab_bank;

-- Enforce uniqueness so the import function (which uses INSERT OR IGNORE) can
-- be re-run safely and won't duplicate rows when the JSON source is updated.
CREATE UNIQUE INDEX IF NOT EXISTS idx_vocab_bank_unique
  ON vocab_bank(word, cefr_level, language);
"#;

const MIGRATION_V9: &str = r#"
-- Per-article bilingual translations must be cached once per user native
-- language, otherwise a Chinese user and an English user would either
-- share a Chinese-only cache or invalidate each other's translations.
-- The legacy `news_articles.bilingual_cache` TEXT column held a single
-- Vec<String> for the whole article regardless of native_lang, so we
-- move it into a dedicated table with a (article_id, native_lang) key.

CREATE TABLE IF NOT EXISTS news_bilingual_cache (
    article_id INTEGER NOT NULL REFERENCES news_articles(id) ON DELETE CASCADE,
    native_lang TEXT NOT NULL DEFAULT 'zh',
    paragraphs_json TEXT NOT NULL,
    fetched_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (article_id, native_lang)
);

-- Migrate any existing single-language cache rows. We cannot recover the
-- original native_lang from the old column, so we default to 'zh'; if
-- that's wrong, the next request from a different native_lang will simply
-- re-translate and overwrite.
INSERT OR IGNORE INTO news_bilingual_cache (article_id, native_lang, paragraphs_json)
SELECT id, 'zh', bilingual_cache
FROM news_articles
WHERE bilingual_cache IS NOT NULL AND bilingual_cache != '';
"#;

const MIGRATION_V10: &str = r#"
-- Per (user, target_language, contact_type) we now keep an independent
-- chat history. The previous schema shared a single history across all
-- target languages, which caused cross-language contamination in the
-- system prompt (vocab/weaknesses/summary) and the recent-message
-- context. Wipe the legacy data and add a target_language column with
-- an index scoped to the new lookup key.

-- CASCADE on chat_messages.session_id handles the messages table.
DELETE FROM chat_sessions;

ALTER TABLE chat_sessions
    ADD COLUMN target_language TEXT NOT NULL DEFAULT 'es';

CREATE INDEX IF NOT EXISTS idx_chat_sessions_user_lang
    ON chat_sessions(user_id, target_language, contact_type);
"#;

const MIGRATION_V11: &str = r#"
-- Wizard now collects a 4-bucket age range (under_18 / 18_36 / 37_54 / over_54)
-- instead of an exact birth_year. Keep the legacy column for now; we just stop
-- reading it from the new wizard.
ALTER TABLE users ADD COLUMN age_range;
"#;

const MIGRATION_V12: &str = r#"
-- Clean up duplicates (keep the row with the smallest id per source URL).
-- Rows with NULL source are untouched.
DELETE FROM news_articles WHERE id NOT IN (
    SELECT MIN(id) FROM news_articles GROUP BY source
) AND source IS NOT NULL;

-- Prevent future duplicates on refresh
CREATE UNIQUE INDEX IF NOT EXISTS idx_news_source_unique ON news_articles(source);
"#;

const MIGRATION_V13: &str = r#"
-- Refresh should replace the visible list immediately, but deleting old rows
-- breaks the FK from news_reading_log.article_id -> news_articles.id. Keep old
-- rows for history and hide them from the list via an is_current flag.
ALTER TABLE news_articles ADD COLUMN is_current INTEGER NOT NULL DEFAULT 1;

CREATE INDEX IF NOT EXISTS idx_news_region_current
  ON news_articles(region, is_current, hot_rank, fetched_at);
"#;

const MIGRATION_V14: &str = r#"
CREATE UNIQUE INDEX IF NOT EXISTS idx_reading_log_user_article_read_at
  ON news_reading_log(user_id, article_id, read_at);
"#;

const MIGRATION_V15: &str = r#"
CREATE TABLE IF NOT EXISTS path_section_progress (
    user_id TEXT NOT NULL REFERENCES users(id),
    pair_key TEXT NOT NULL,
    section_id TEXT NOT NULL,
    stars INTEGER NOT NULL DEFAULT 0,
    best_score INTEGER NOT NULL DEFAULT 0,
    attempts INTEGER NOT NULL DEFAULT 0,
    completed_at TEXT,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (user_id, pair_key, section_id)
);

CREATE INDEX IF NOT EXISTS idx_path_progress_user_pair
  ON path_section_progress(user_id, pair_key);
"#;

const MIGRATION_V16: &str = r#"
CREATE TABLE IF NOT EXISTS path_grammar_explain_cache (
    pair_key TEXT NOT NULL,
    cefr TEXT NOT NULL,
    unit_id TEXT NOT NULL,
    point_text TEXT NOT NULL,
    explanation TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (pair_key, cefr, unit_id, point_text)
);
"#;

const MIGRATION_V17: &str = r#"
-- Reading module: daily AI-generated reading articles with tests
CREATE TABLE IF NOT EXISTS reading_topics (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    topic TEXT NOT NULL,
    scene TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS reading_articles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL,
    target_language TEXT NOT NULL,
    cefr_level TEXT NOT NULL,
    local_date TEXT NOT NULL,
    slot TEXT NOT NULL CHECK(slot IN ('AM', 'PM')),
    topic TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'unread',
    test_correct_count INTEGER,
    test_total_count INTEGER,
    generated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_reading_article_slot
    ON reading_articles(user_id, target_language, local_date, slot);

CREATE TABLE IF NOT EXISTS reading_tests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    article_id INTEGER NOT NULL REFERENCES reading_articles(id) ON DELETE CASCADE,
    questions_json TEXT NOT NULL,
    explanations_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS reading_test_attempts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    article_id INTEGER NOT NULL REFERENCES reading_articles(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL,
    answers_json TEXT NOT NULL,
    correct_count INTEGER NOT NULL DEFAULT 0,
    total_count INTEGER NOT NULL DEFAULT 10,
    completed_at TEXT NOT NULL DEFAULT (datetime('now'))
);
"#;

const MIGRATION_V18: &str = r#"
CREATE TABLE IF NOT EXISTS speaking_sessions (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    topic_id TEXT NOT NULL,
    target_lang TEXT NOT NULL,
    native_lang TEXT NOT NULL,
    cefr_level TEXT NOT NULL,
    current_turn INTEGER NOT NULL DEFAULT 1,
    current_ai_text TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'active',
    total_turns INTEGER NOT NULL DEFAULT 8,
    retry_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    completed_at TEXT
);

CREATE TABLE IF NOT EXISTS speaking_turns (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL REFERENCES speaking_sessions(id) ON DELETE CASCADE,
    turn_number INTEGER NOT NULL,
    ai_text TEXT NOT NULL,
    user_transcript TEXT NOT NULL,
    scores_json TEXT NOT NULL,
    total_score INTEGER NOT NULL,
    used_hint INTEGER NOT NULL DEFAULT 0,
    attempt_count INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
"#;

const MIGRATION_V19: &str = r#"
CREATE TABLE IF NOT EXISTS soulmate_worlds (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL UNIQUE REFERENCES users(id) ON DELETE CASCADE,
    companion_type TEXT NOT NULL,
    companion_name TEXT NOT NULL,
    companion_gender TEXT NOT NULL DEFAULT 'female',
    personality TEXT NOT NULL DEFAULT 'warm',
    story_location TEXT NOT NULL DEFAULT 'Madrid',
    intensity INTEGER NOT NULL DEFAULT 2,
    romance_tension INTEGER NOT NULL DEFAULT 1,
    surprise INTEGER NOT NULL DEFAULT 2,
    knowledge INTEGER NOT NULL DEFAULT 2,
    target_lang TEXT NOT NULL,
    native_lang TEXT NOT NULL,
    cefr_level TEXT NOT NULL DEFAULT 'A1',
    relationship_stage TEXT NOT NULL DEFAULT 'new',
    story_summary TEXT NOT NULL DEFAULT '',
    memory_summary TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS soulmate_episodes (
    id TEXT PRIMARY KEY,
    world_id TEXT NOT NULL REFERENCES soulmate_worlds(id) ON DELETE CASCADE,
    story_date TEXT NOT NULL,
    day_number INTEGER NOT NULL,
    title TEXT NOT NULL,
    teaser TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'reading',
    read_position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    read_at TEXT,
    UNIQUE(world_id, story_date)
);

CREATE TABLE IF NOT EXISTS soulmate_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    world_id TEXT NOT NULL REFERENCES soulmate_worlds(id) ON DELETE CASCADE,
    episode_id TEXT REFERENCES soulmate_episodes(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_soulmate_episodes_world_date
ON soulmate_episodes(world_id, story_date DESC);

CREATE INDEX IF NOT EXISTS idx_soulmate_messages_world_episode
ON soulmate_messages(world_id, episode_id, id);
"#;

const MIGRATION_V20: &str = r#"
-- Rebuild soulmate_worlds so each (user_id, target_lang) pair can own a
-- separate companion. Drop children first so FK checks pass, then restore.
CREATE TABLE soulmate_worlds_new (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    companion_type TEXT NOT NULL,
    companion_name TEXT NOT NULL,
    companion_gender TEXT NOT NULL DEFAULT 'female',
    personality TEXT NOT NULL DEFAULT 'warm',
    story_location TEXT NOT NULL DEFAULT 'Madrid',
    intensity INTEGER NOT NULL DEFAULT 2,
    romance_tension INTEGER NOT NULL DEFAULT 1,
    surprise INTEGER NOT NULL DEFAULT 2,
    knowledge INTEGER NOT NULL DEFAULT 2,
    target_lang TEXT NOT NULL,
    native_lang TEXT NOT NULL,
    cefr_level TEXT NOT NULL DEFAULT 'A1',
    relationship_stage TEXT NOT NULL DEFAULT 'new',
    story_summary TEXT NOT NULL DEFAULT '',
    memory_summary TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(user_id, target_lang)
);

CREATE TABLE soulmate_episodes_new (
    id TEXT PRIMARY KEY,
    world_id TEXT NOT NULL REFERENCES soulmate_worlds_new(id) ON DELETE CASCADE,
    story_date TEXT NOT NULL,
    day_number INTEGER NOT NULL,
    title TEXT NOT NULL,
    teaser TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'reading',
    read_position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    read_at TEXT,
    UNIQUE(world_id, story_date)
);

CREATE TABLE soulmate_messages_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    world_id TEXT NOT NULL REFERENCES soulmate_worlds_new(id) ON DELETE CASCADE,
    episode_id TEXT REFERENCES soulmate_episodes_new(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

INSERT INTO soulmate_worlds_new (
    id, user_id, companion_type, companion_name, companion_gender, personality,
    story_location, intensity, romance_tension, surprise, knowledge,
    target_lang, native_lang, cefr_level, relationship_stage, story_summary,
    memory_summary, created_at, updated_at
)
SELECT
    id, user_id, companion_type, companion_name, companion_gender, personality,
    story_location, intensity, romance_tension, surprise, knowledge,
    target_lang, native_lang, cefr_level, relationship_stage, story_summary,
    memory_summary, created_at, updated_at
FROM soulmate_worlds;

INSERT INTO soulmate_episodes_new (
    id, world_id, story_date, day_number, title, teaser, body, status,
    read_position, created_at, read_at
)
SELECT
    id, world_id, story_date, day_number, title, teaser, body, status,
    read_position, created_at, read_at
FROM soulmate_episodes;

INSERT INTO soulmate_messages_new (id, world_id, episode_id, role, content, created_at)
SELECT id, world_id, episode_id, role, content, created_at
FROM soulmate_messages;

DROP TABLE soulmate_messages;
DROP TABLE soulmate_episodes;
DROP TABLE soulmate_worlds;

ALTER TABLE soulmate_worlds_new RENAME TO soulmate_worlds;
ALTER TABLE soulmate_episodes_new RENAME TO soulmate_episodes;
ALTER TABLE soulmate_messages_new RENAME TO soulmate_messages;

CREATE INDEX IF NOT EXISTS idx_soulmate_episodes_world_date
ON soulmate_episodes(world_id, story_date DESC);

CREATE INDEX IF NOT EXISTS idx_soulmate_messages_world_episode
ON soulmate_messages(world_id, episode_id, id);
"#;
