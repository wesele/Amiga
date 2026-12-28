import { invoke as tauriInvoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

let _invoke = tauriInvoke;

const _isTauriRuntime = typeof isTauri === "function" ? isTauri() : isTauri;
const _isWebRuntime = !_isTauriRuntime && import.meta.env.VITE_AMIGA_WEB === "1";

async function webInvoke(command, args) {
  const { invokeWebCommand } = await import("./web/webBackend.js");
  return invokeWebCommand(command, args);
}

if (_isWebRuntime) {
  _invoke = webInvoke;
} else if (!_isTauriRuntime) {
  _invoke = async (command, args) => {
    console.log("Mocked Tauri IPC command:", command, args);
    if (command === "get_llm_config_cmd") {
      return {
        mode: "custom",
        builtin: {
          base_url: "https://integrate.api.nvidia.com/v1",
          api_key: "nvapi-secret-key-1234567890ABCDEF",
          model: "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning",
          provider: "nvidia_nim",
          thinking_enabled: true
        },
        primary: {
          base_url: "https://api.openai.com/v1",
          api_key: "sk-mock-key-123456",
          model: "gpt-4o-mini",
          provider: "openai",
          thinking_enabled: false
        }
      };
    }
    if (command === "get_multimodal_config_cmd") {
      return {
        mode: "custom",
        builtin: {
          base_url: "https://generativelanguage.googleapis.com",
          api_key: "nvapi-secret-key-1234567890ABCDEF",
          model: "gemini-4-live",
        },
        custom: {
          base_url: "https://api.openai.com/v1",
          api_key: "sk-mock-key-123456",
          model: "gpt-4o-mini",
        }
      };
    }
    if (command === "fetch_models_cmd") {
      await new Promise(r => setTimeout(r, 800));
      const url = args.baseUrl || "";
      if (url.includes("openai")) {
        return ["gpt-4o-mini", "gpt-4o", "o1-mini", "o1-preview"];
      } else if (url.includes("gemini")) {
        return ["gemini-2.5-flash", "gemini-2.5-pro"];
      } else if (url.includes("deepseek")) {
        return ["deepseek-chat", "deepseek-coder"];
      } else {
        return ["nvidia/nemotron-3-nano-omni-30b-a3b-reasoning", "nvidia/llama-3.1-nemotron-70b-instruct"];
      }
    }
    if (command === "test_llm_connection_cmd" || command === "test_multimodal_connection_cmd") {
      await new Promise(r => setTimeout(r, 1200));
      const config = args.config || {};
      if (config.api_key === "invalid" || (config.api_key && config.api_key.includes("error"))) {
        return { success: false };
      }
      return {
        success: true,
        time_to_first_token_ms: 120,
        thinking_speed: 45.5,
        decode_speed: 60.2,
        thinking_tokens: 0,
        completion_tokens: 150
      };
    }
    if (command === "get_target_language_cmd") {
      return "es";
    }
    if (command === "is_wizard_completed_cmd") {
      return true;
    }
    if (command === "get_current_user") {
      return { id: "user-123", native_language: "zh" };
    }
    if (command === "get_learning_goals_cmd") {
      return [{ id: 1, user_id: "user-123", target_language: "es", current_cefr: "A1", target_cefr: "B2", daily_vocab_goal: 15 }];
    }
    if (command === "get_user_vocab_stats_cmd") {
      return { total_count: 380, mastered_count: 210, reviewing_count: 120, unmastered_count: 50, d_level_count: 0 };
    }
    if (command === "get_user_streak_cmd") {
      return { current_streak: 14, best_streak: 30, total_days: 28 };
    }
    if (command === "get_section_progress_cmd") {
      return { completed_count: 8, total_count: 12, stars: 24, is_unlocked: true };
    }
    if (command === "get_imported_article_cmd") {
      return {
        id: args?.id || 1,
        title: "MI NUEVA VIDA EN HONG KONG🇭🇰",
        subtitles_json: JSON.stringify([
          { start: 0, end: 18.1, text: "Este es probablemente uno de los peores hoteles en los que he dormido en mi vida, o más bien debería decir en los que he no dormido en mi vida. Pero esta es mi nueva vida en Hong Kong y es que, como muchos de ustedes saben, hace poco nos rechazaron la visa en China Continental y eso significa que tenemos que encontrar un nuevo lugar donde vivir." },
          { start: 18.1, end: 31.2, text: "Por eso el día de hoy me van a acompañar a ver cómo serían nuestras vidas en Hong Kong y vamos a ver de todo, desde dónde viviríamos, qué comeríamos, cómo nos transportaríamos y cómo es la vida en general en Hong Kong." },
          { start: 31.2, end: 39.6, text: "Pero antes tengo que ir a hacer checkout porque no puedo pasar otra noche aquí. Ya llevo cinco y no he dormido en lo absoluto. Y es que si se dan cuenta, no hay ventilación." },
          { start: 39.6, end: 55.8, text: "No hay nada de ventilación, hay muchísima humedad. Amanecí con condensación en el techo y además me estaba congelando porque hay un letrero que dice que no debes apagar el aire acondicionado porque precisamente se llena de humedad, pero por eso mismo te da muchísimo frío." },
          { start: 55.8, end: 69.5, text: "Me estaba congelando. Entonces, hoy me voy a cambiar a otra zona un poquito más cara, pero necesito dormir algo. Pero bueno, vámonos porque va a ser un día bueno, vámonos porque va a ser un día largo." },
          { start: 69.5, end: 81.5, text: "Listo. A ver, por si se lo preguntan, este hotel se llama Mini Central. Para una noche está fenomenal. Tiene una excelente relación, calidad precio, porque es el hotel más barato que hay en el centro de Hong Kong." },
          { start: 81.5, end: 90.5, text: "Además, como vieron, la habitación no está mal. El problema es la humedad y el encierro. Y es que con el paso de los días pasa más y más factura. Por eso me quedé seis noches ahí." },
        ]),
        cefr_level: "A2",
        created_at: "2026-10-06T12:00:00",
        audio_path: null,
        duration_sec: 180,
      };
    }
    if (command === "speaking_list_topics_cmd") {
      return [
        { id: "free-talk", cefr: "A1", role: "language buddy", scene: "Free conversation on any topic", voice: "Zephyr", goals: ["g1", "g2", "g3"] },
        { id: "self-intro", cefr: "A1", role: "new friend", scene: "Meeting someone for the first time", voice: "Aoede", goals: ["g1", "g2", "g3"] },
        { id: "cafe-order", cefr: "A1", role: "barista", scene: "Ordering at a café", voice: "Puck", goals: ["g1", "g2", "g3"] },
        { id: "directions", cefr: "A1", role: "local passerby", scene: "Asking for directions on the street", voice: "Charon", goals: ["g1", "g2", "g3"] },
        { id: "shopping", cefr: "A2", role: "shop assistant", scene: "Buying something at a store", voice: "Kore", goals: ["g1", "g2", "g3"] },
        { id: "weather", cefr: "A2", role: "friend", scene: "Casual chat about the weather", voice: "Zephyr", goals: ["g1", "g2", "g3"] },
        { id: "meetup", cefr: "A2", role: "friend", scene: "Making plans to meet", voice: "Aoede", goals: ["g1", "g2", "g3"] },
        { id: "doctor", cefr: "A2", role: "doctor", scene: "Describing symptoms at a clinic", voice: "Charon", goals: ["g1", "g2", "g3"] },
        { id: "hotel", cefr: "A2", role: "hotel receptionist", scene: "Checking in at a hotel", voice: "Kore", goals: ["g1", "g2", "g3"] },
        { id: "work-chat", cefr: "B1", role: "colleague", scene: "Simple workplace conversation", voice: "Puck", goals: ["g1", "g2", "g3"] },
        { id: "opinion", cefr: "B1", role: "friend", scene: "Sharing opinions on a familiar topic", voice: "Zephyr", goals: ["g1", "g2", "g3"] },
        { id: "complaint", cefr: "B1", role: "customer service agent", scene: "Politely explaining a problem", voice: "Fenrir", goals: ["g1", "g2", "g3"] },
        { id: "interview", cefr: "B2", role: "interviewer", scene: "Job interview self-introduction", voice: "Charon", goals: ["g1", "g2", "g3"] },
      ];
    }
    if (command === "speaking_start_session_cmd") {
      return {
        session_id: "mock-session-1",
        topic_id: args?.topicId || args?.topic_id || "cafe-order",
        turn: 1,
        total_turns: 8,
        ai_text: "¡Buenos días! Bienvenido a nuestra cafetería. ¿Qué te gustaría tomar hoy?",
        status: "active",
        voice_name: "Puck",
        goals: ["g1", "g2", "g3"],
        system_instruction: "Roleplay barista",
        live_model: "gemini-4-live",
        live_base_url: "https://generativelanguage.googleapis.com",
        live_api_key: "AIzaSyMockKeyForPreview",
      };
    }
    if (command === "speaking_translate_cmd") {
      return "早上好！欢迎来到我们的咖啡馆。今天你想喝点什么？";
    }
    if (command === "speaking_hint_cmd") {
      return "Hola, me gustaría un café con leche caliente, por favor.";
    }
    if (command === "speaking_record_live_turn_cmd") {
      return 2;
    }
    if (command === "speaking_finish_cmd") {
      return "本场咖啡厅点单练习表现非常棒！你不仅自然地完成了点单和杯型确认，发音清晰度也很高。建议继续巩固礼貌点单句型「Me gustaría...」与询问价格的常用表达。";
    }
    if (command === "get_completed_speaking_count_cmd") {
      return 0;
    }
    if (command === "speaking_score_turn_cmd") {
      return {
        transcript: "Me gustaría un café",
        scores: { relevance: 90, grammar: 85, pronunciation: 88 },
        total: 88,
        pass: true,
        feedback: "Muy bien!",
        feedback_target: null,
        completed: false,
        turn: 1,
        next_ai_text: "¡Perfecto! ¿De qué tamaño lo prefieres?",
      };
    }
    return null;
  };
}

const _multimodalConfigListeners = new Set();

export function onMultimodalConfigSaved(fn) {
  _multimodalConfigListeners.add(fn);
  return () => _multimodalConfigListeners.delete(fn);
}

function invokeWithOptionalArgs(invoke, command, args) {
  return args === undefined ? invoke(command) : invoke(command, args);
}

export function createApiClient(invoke) {
  if (typeof invoke !== "function") {
    throw new TypeError("createApiClient requires an invoke function");
  }

  const call = (command, args) => invokeWithOptionalArgs(invoke, command, args);
  async function generatePlan(command, args, onProgress) {
    if (!onProgress) return call(command, args);
    if (!_isTauriRuntime) return call(command, { ...args, onProgress });
    const requestId = crypto.randomUUID();
    const unlisten = await listen("classroom-plan-progress", ({ payload }) => {
      if (payload.id === requestId) onProgress(payload.stage, payload.tokenCount);
    });
    try {
      return await call(command, { ...args, requestId });
    } finally {
      unlisten();
    }
  }

  return {
    // Database
    isSchemaCompatible: () => call("is_schema_compatible_cmd"),
    resetDatabase: () => call("reset_database_cmd"),
    getDatabaseStatus: () => call("get_database_status_cmd"),
    deleteDatabaseFile: () => call("delete_database_file_cmd"),
    deleteDatabaseAndRestart: () => call("delete_database_and_restart_cmd"),
    exitApp: () => call("exit_app_cmd"),

    // User
    getCurrentUser: () => call("get_current_user"),
    createUser: (request) => call("create_user", { request }),
    updateUser: (request) => call("update_user_cmd", { request }),
    saveLearningGoal: (goal) => call("save_learning_goal_cmd", { goal }),
    getLearningGoals: (userId) => call("get_learning_goals_cmd", { userId }),
    isWizardCompleted: () => call("is_wizard_completed_cmd"),
    resetWizard: () => call("reset_wizard_cmd"),
    setTargetLanguage: (language) => call("set_target_language_cmd", { language }),
    getTargetLanguage: () => call("get_target_language_cmd"),
    updateLearningGoalCefr: (targetLanguage, cefrLevel) =>
      call("update_learning_goal_cefr_cmd", { targetLanguage, cefrLevel }),

    // Vocabulary
    importVocabBank: () => call("import_vocab_bank_cmd"),
    reimportVocabBank: () => call("reimport_vocab_bank_cmd"),
    initUserVocab: (userId, cefrLevel) =>
      call("init_user_vocab_cmd", { userId, cefrLevel }),
    updateWordMastery: (userId, wordId, mastery, source) =>
      call("update_word_mastery_cmd", { userId, wordId, mastery, source }),
    getUnknownWords: (userId, cefrLevel, limit, targetLang) =>
      call("get_unknown_words_cmd", { userId, cefrLevel, limit, targetLang }),
    getUserVocabStats: (userId, targetLang) =>
      call("get_user_vocab_stats_cmd", { userId, targetLang }),
    getUserVocabByLevel: (userId, language, cefrLevel) =>
      call("get_user_vocab_by_level_cmd", { userId, language, cefrLevel }),
    getUserVocabStatsByLevel: (userId, language) =>
      call("get_user_vocab_stats_by_level_cmd", { userId, language }),
    markWordsSeen: (userId, wordIds) =>
      call("mark_words_seen_cmd", { userId, wordIds }),
    lookupWordIds: (words, language) =>
      call("lookup_word_ids_cmd", { words, language }),
    getWordsMasteryMap: (userId, words, language) =>
      call("get_words_mastery_map_cmd", { userId, words, language }),
    addDiscoveredWord: (userId, word, language, context) =>
      call("add_discovered_word_cmd", { userId, word, language, context }),
    ensureWordsSeen: (userId, words, language) =>
      call("ensure_words_seen_cmd", { userId, words, language }),
    resetUserVocabByLevel: (userId, language, cefrLevel) =>
      call("reset_user_vocab_by_level_cmd", { userId, language, cefrLevel }),

    // Progression path
    getPathCurriculum: (nativeLang, targetLang, cefr) =>
      call("get_path_curriculum_cmd", { nativeLang, targetLang, cefr }),
    getSectionLesson: (nativeLang, targetLang, cefr, sectionId) =>
      call("get_section_lesson_cmd", { nativeLang, targetLang, cefr, sectionId }),
    getTeachingContent: (nativeLang, targetLang, cefr, nodeId) =>
      call("get_teaching_content_cmd", { nativeLang, targetLang, cefr, nodeId }),
    getGrammarExplanationCached: (cefr, unitId, pointText) =>
      call("get_grammar_explanation_cached_cmd", { cefr, unitId, pointText }),
    explainGrammarPoint: (cefr, targetLang, unitId, pointText, unitTitle, unitGoal) =>
      call("explain_grammar_point_cmd", {
        cefr,
        targetLang,
        unitId,
        pointText,
        unitTitle,
        unitGoal,
      }),
    completeTeachingNode: (nativeLang, targetLang, cefr, nodeId) =>
      call("complete_teaching_node_cmd", { nativeLang, targetLang, cefr, nodeId }),
    completeSection: (nativeLang, targetLang, cefr, sectionId, correctCount, totalCount) =>
      call("complete_section_cmd", {
        nativeLang,
        targetLang,
        cefr,
        sectionId,
        correctCount,
        totalCount,
      }),

    // News
    fetchNews: (region, targetLang, keyword) =>
      call("fetch_news_cmd", { region, targetLang, keyword }),
    getArticles: (region) => call("get_articles_cmd", { region }),
    getArticle: (articleId) => call("get_article_cmd", { articleId }),
    saveReadingLog: (logEntry) => call("save_reading_log_cmd", { logEntry }),
    getReadArticleCount: (userId) => call("get_read_article_count_cmd", { userId }),
    getLearningDays: (userId) => call("get_learning_days_cmd", { userId }),

    // Achievements
    getAchievementDays: (userId, startDate, endDate) =>
      call("get_achievement_days_cmd", { userId, startDate, endDate }),
    recordAppOpen: () => call("record_app_open_cmd"),
    getAchievementProgress: (userId) =>
      call("get_achievement_progress_cmd", { userId }),
    getMakeupCheckinStatus: () => call("get_makeup_checkin_status_cmd"),
    useMakeupCheckin: (date) => call("use_makeup_checkin_cmd", { date }),

    // LLM
    rewriteArticle: (articleId, cefrLevel, userId, targetLang) =>
      call("rewrite_article_cmd", { articleId, cefrLevel, userId, targetLang }),
    translateWord: (word, context, sourceLang, nativeLang) =>
      call("translate_word_cmd", { word, context, sourceLang, nativeLang }),
    testLlmConnection: (config) => call("test_llm_connection_cmd", { config }),
    saveLlmConfig: (key, config) => call("save_llm_config_cmd", { key, config }),
    getLlmConfig: () => call("get_llm_config_cmd"),
    fetchModels: (baseUrl, apiKey) => call("fetch_models_cmd", { baseUrl, apiKey }),
    getBilingual: (articleId, sourceLang, nativeLang) =>
      call("get_bilingual_cmd", { articleId, sourceLang, nativeLang }),
    translateText: (text, sourceLang, nativeLang) =>
      call("translate_text_cmd", { text, sourceLang, nativeLang }),
    gradeTranslation: (sourceText, acceptedAnswers, userAnswer, targetLang) =>
      call("grade_translation_cmd", { sourceText, acceptedAnswers, userAnswer, targetLang }),

    // Settings
    saveSetting: (key, value) => call("save_setting_cmd", { key, value }),
    getSetting: (key) => call("get_setting_cmd", { key }),

    // Prompts
    getAllPrompts: () => call("get_all_prompts_cmd"),
    getPrompt: (key) => call("get_prompt_cmd", { key }),
    savePrompt: (key, name, category, systemPrompt, userPromptTemplate) =>
      call("save_prompt_cmd", { key, name, category, systemPrompt, userPromptTemplate }),
    resetPrompt: (key) => call("reset_prompt_cmd", { key }),
    resetAllPrompts: () => call("reset_all_prompts_cmd"),

    // Update
    checkUpdate: () => call("check_update"),

    // Chat
    chatCompletion: (messages, nativeLang, targetLang) =>
      call("chat_completion_cmd", { messages, nativeLang, targetLang }),
    chatCompletionWithSession: (sessionId, message, nativeLang, targetLang) =>
      call("chat_completion_with_session_cmd", { sessionId, message, nativeLang, targetLang }),
    chatStreamWithSession: (eventChannel, sessionId, message, nativeLang, targetLang) =>
      call("chat_stream_with_session_cmd", { eventChannel, sessionId, message, nativeLang, targetLang }),
    createChatSession: (userId, title, contactType, targetLang) =>
      call("create_chat_session_cmd", { userId, title, contactType, targetLang }),
    getChatSessions: (targetLang) => call("get_chat_sessions_cmd", { targetLang }),
    deleteChatSession: (sessionId) => call("delete_chat_session_cmd", { sessionId }),
    getChatMessages: (sessionId, limit = 50) =>
      call("get_chat_messages_cmd", { sessionId, limit }),
    updateChatSessionTitle: (sessionId, title) =>
      call("update_chat_session_title_cmd", { sessionId, title }),
    getAmigaProfile: (targetLang) => call("get_amiga_profile_cmd", { targetLang }),

    shareText: (text) => call("share_text_cmd", { text }),

    // Reading
    getReadingArticles: (userId, targetLanguage) =>
      call("get_reading_articles_cmd", { userId, targetLanguage }),
    regenerateReadingArticle: (articleId, cefrLevel, nativeLang) =>
      call("regenerate_reading_article_cmd", { articleId, cefrLevel, nativeLang }),
    ensureReadingArticle: (userId, targetLanguage, cefrLevel, nativeLang) =>
      call("ensure_reading_article_cmd", { userId, targetLanguage, cefrLevel, nativeLang }),
    getReadingArticle: (articleId) =>
      call("get_reading_article_cmd", { articleId }),
    markReadingArticleRead: (articleId) =>
      call("mark_reading_article_read_cmd", { articleId }),
    getOrGenerateReadingTest: (articleId, targetLanguage, cefrLevel) =>
      call("get_or_generate_reading_test_cmd", { articleId, targetLanguage, cefrLevel }),
    explainReadingAnswer: (articleId, questionIndex, questionJson, userAnswer, correctAnswer, targetLanguage, nativeLang) =>
      call("explain_reading_answer_cmd", { articleId, questionIndex, questionJson, userAnswer, correctAnswer, targetLanguage, nativeLang }),
    submitReadingTest: (articleId, userId, answersJson, correctCount, totalCount) =>
      call("submit_reading_test_cmd", { articleId, userId, answersJson, correctCount, totalCount }),
    getReadingTestExplanations: (articleId) =>
      call("get_reading_test_explanations_cmd", { articleId }),
    getCompletedReadingCount: (userId) =>
      call("get_completed_reading_count_cmd", { userId }),
    generateInitialReadingArticle: (userId, targetLanguage, cefrLevel, nativeLang) =>
      call("generate_initial_reading_article_cmd", { userId, targetLanguage, cefrLevel, nativeLang }),
    finishAndGenerateNextReadingArticle: (currentArticleId, cefrLevel, nativeLang) =>
      call("finish_and_generate_next_reading_article_cmd", { currentArticleId, cefrLevel, nativeLang }),
    getImportedArticles: (userId, targetLanguage) =>
      call("get_imported_articles_cmd", { userId, targetLanguage }),
    getImportedArticle: (id) =>
      call("get_imported_article_cmd", { id }),
    deleteImportedArticle: (id) =>
      call("delete_imported_article_cmd", { id }),
    getImportedArticleChapters: (articleId) =>
      call("get_imported_article_chapters_cmd", { articleId }),
    generateChapterCourseware: (chapterId) =>
      call("generate_chapter_courseware_cmd", { chapterId }),
    updateChapterCoursewareProgress: (chapterId, viewedPages) =>
      call("update_chapter_courseware_progress_cmd", { chapterId, viewedPages }),

    // YouTube
    getChapterClassroom: (chapterId) => call("get_chapter_classroom_cmd", { chapterId }),
    generateTopicTeachingPlan: (goal, locale, onProgress, images = []) =>
      generatePlan(
        "generate_topic_teaching_plan_cmd",
        Array.isArray(images) && images.length ? { goal, locale, images } : { goal, locale },
        onProgress,
      ),
    generateChapterTeachingPlan: (chapterId, regenerate = false, onProgress) =>
      generatePlan("generate_chapter_teaching_plan_cmd", { chapterId, regenerate }, onProgress),
    saveChapterClassroom: (chapterId, session) => call("save_chapter_classroom_cmd", { chapterId, session }),
    getClassroomLiveConfig: () => call("get_classroom_live_config_cmd"),
    fetchYoutubeMetadata: (url, targetLang) =>
      call("fetch_youtube_metadata_cmd", { url, targetLang }),
    startYoutubeImport: (taskId, url, targetLang, userId, cefrLevel, meta) =>
      call("start_youtube_import_cmd", { taskId, url, targetLang, userId, cefrLevel, meta }),
    getYoutubeImportProgress: (taskId) =>
      call("get_youtube_import_progress_cmd", { taskId }),
    cancelYoutubeImport: (taskId) =>
      call("cancel_youtube_import_cmd", { taskId }),
    updateYtdlp: () =>
      call("update_ytdlp_cmd"),

    // Speaking
    speakingListTopics: () => call("speaking_list_topics_cmd"),
    speakingStartSession: (userId, topicId, targetLang, nativeLang, cefrLevel) =>
      call("speaking_start_session_cmd", {
        userId,
        topicId,
        targetLang,
        nativeLang,
        cefrLevel,
      }),
    speakingScoreTurn: (sessionId, audioBase64, audioFormat, usedHint) =>
      call("speaking_score_turn_cmd", {
        sessionId,
        audioBase64,
        audioFormat,
        usedHint,
      }),
    speakingHint: (sessionId, aiText) => call("speaking_hint_cmd", { sessionId, aiText }),
    speakingTranslate: (sessionId, aiText) => call("speaking_translate_cmd", { sessionId, aiText }),
    speakingRecordLiveTurn: (input) => call("speaking_record_live_turn_cmd", { input }),
    speakingFinish: (sessionId) => call("speaking_finish_cmd", { sessionId }),
    getCompletedSpeakingCount: (userId) =>
      call("get_completed_speaking_count_cmd", { userId }),
    getMultimodalConfig: () => call("get_multimodal_config_cmd"),
    saveMultimodalConfig: (config) => {
      _multimodalConfigListeners.forEach((fn) => {
        try {
          fn(config);
        } catch (e) {}
      });
      return call("save_multimodal_config_cmd", { config });
    },
    testMultimodalConnection: (config) =>
      call("test_multimodal_connection_cmd", { config }),

    // Soul Mate (worlds are isolated by target learning language)
    initializeSoulMate: (request) => call("initialize_soulmate_cmd", { request }),
    getSoulMateWorld: (userId, targetLang) =>
      call("get_soulmate_world_cmd", { userId, targetLang }),
    updateSoulMate: (request) => call("update_soulmate_cmd", { request }),
    getSoulMateHome: (userId, targetLang) =>
      call("get_soulmate_home_cmd", { userId, targetLang }),
    generateSoulMateEpisode: (userId, targetLang) =>
      call("generate_soulmate_episode_cmd", { userId, targetLang }),
    getSoulMateEpisode: (episodeId) =>
      call("get_soulmate_episode_cmd", { episodeId }),
    markSoulMateStoryRead: (episodeId) =>
      call("mark_soulmate_story_read_cmd", { episodeId }),
    getSoulMateChat: (userId, targetLang, episodeId) =>
      call("get_soulmate_chat_cmd", { userId, targetLang, episodeId }),
    submitSoulMateTurn: (userId, targetLang, episodeId, message) =>
      call("submit_soulmate_turn_cmd", { userId, targetLang, episodeId, message }),
    getSoulMateReplyOptions: (userId, targetLang, episodeId) =>
      call("get_soulmate_reply_options_cmd", { userId, targetLang, episodeId }),
    resetSoulMate: (userId, targetLang) =>
      call("reset_soulmate_cmd", { userId, targetLang }),

    // Cloud sync
    testCloudSync: () => call("test_cloud_sync_cmd"),
    getCloudSyncStatus: () => call("get_cloud_sync_status_cmd"),
    setCloudSyncEnabled: (enabled, forceEnable = false) =>
      call("set_cloud_sync_enabled_cmd", { enabled, forceEnable }),
    runCloudSync: () => call("run_cloud_sync_cmd"),
    checkCloudRestore: (nickname) =>
      call("check_cloud_restore_cmd", { nickname }),
    restoreFromCloudWizard: (nickname) =>
      call("restore_from_cloud_wizard_cmd", { nickname }),

    // Scientific learning engine
    leGetDashboard: (targetLang, historyDays = 30, forecastDays = 30, customMinutes = null) =>
      call("le_get_dashboard_cmd", { targetLang, historyDays, forecastDays, customMinutes }),
    leGetForecast: (targetLang, forecastDays, customMinutes) =>
      call("le_get_forecast_cmd", { targetLang, forecastDays, customMinutes }),
    leNextTask: (targetLang, recentTaskTypes = [], allowedTaskTypes = null) =>
      call("le_next_task_cmd", { targetLang, recentTaskTypes, allowedTaskTypes }),
    leSubmitTask: (targetLang, input) =>
      call("le_submit_task_cmd", { targetLang, input }),
    leSkipTask: (targetLang, taskType, taskId) =>
      call("le_skip_task_cmd", { targetLang, taskType, taskId }),
    leUpdateSettings: (targetLang, { quietMode = null, silentMode = null, dailyGoalMinutes = null } = {}) =>
      call("le_update_settings_cmd", { targetLang, quietMode, silentMode, dailyGoalMinutes }),
    leGetSkillBreakdown: (targetLang) =>
      call("le_get_skill_breakdown_cmd", { targetLang }),
    leScoreSpeech: (payload) =>
      call("le_score_speech_cmd", payload),
    lePlacementStart: (targetLang, selfAssessedCefr, quietMode = false) =>
      call("le_placement_start_cmd", { targetLang, selfAssessedCefr, quietMode }),
    lePlacementSubmit: (payload) =>
      call("le_placement_submit_cmd", payload),
  };
}

// In a plain browser (vite dev without Tauri shell), every Tauri call throws.
// The components already handle that with try/catch + empty states, so we just
// route the calls through `tauriInvoke` and let them reject. The reason we
// expose `isTauri` is so pages can skip certain interactions entirely in
// browser dev mode if needed.
export const inTauri = isTauri;

export const defaultApiClient = createApiClient((command, args) =>
  invokeWithOptionalArgs(_invoke, command, args),
);

export function __setInvoke(fn) {
  _invoke = fn;
}

export function __resetInvoke() {
  _invoke = tauriInvoke;
}

// --- Database ---
export const isSchemaCompatible = (...args) => defaultApiClient.isSchemaCompatible(...args);
export const resetDatabase = (...args) => defaultApiClient.resetDatabase(...args);
export const getDatabaseStatus = (...args) => defaultApiClient.getDatabaseStatus(...args);
export const deleteDatabaseFile = (...args) => defaultApiClient.deleteDatabaseFile(...args);
export const deleteDatabaseAndRestart = (...args) =>
  defaultApiClient.deleteDatabaseAndRestart(...args);
export const exitApp = (...args) => defaultApiClient.exitApp(...args);

// --- User ---
export const getCurrentUser = (...args) => defaultApiClient.getCurrentUser(...args);
export const createUser = (...args) => defaultApiClient.createUser(...args);
export const updateUser = (...args) => defaultApiClient.updateUser(...args);
export const saveLearningGoal = (...args) => defaultApiClient.saveLearningGoal(...args);
export const getLearningGoals = (...args) => defaultApiClient.getLearningGoals(...args);
export const isWizardCompleted = (...args) => defaultApiClient.isWizardCompleted(...args);
export const resetWizard = (...args) => defaultApiClient.resetWizard(...args);
export const setTargetLanguage = (...args) => defaultApiClient.setTargetLanguage(...args);
export const getTargetLanguage = (...args) => defaultApiClient.getTargetLanguage(...args);
export const updateLearningGoalCefr = (...args) =>
  defaultApiClient.updateLearningGoalCefr(...args);

// --- Vocabulary ---
export const importVocabBank = (...args) => defaultApiClient.importVocabBank(...args);
export const reimportVocabBank = (...args) => defaultApiClient.reimportVocabBank(...args);
export const initUserVocab = (...args) => defaultApiClient.initUserVocab(...args);
export const updateWordMastery = (...args) => defaultApiClient.updateWordMastery(...args);
export const getUnknownWords = (...args) => defaultApiClient.getUnknownWords(...args);
export const getUserVocabStats = (...args) => defaultApiClient.getUserVocabStats(...args);
export const getUserVocabByLevel = (...args) => defaultApiClient.getUserVocabByLevel(...args);
export const getUserVocabStatsByLevel = (...args) =>
  defaultApiClient.getUserVocabStatsByLevel(...args);
export const markWordsSeen = (...args) => defaultApiClient.markWordsSeen(...args);
export const lookupWordIds = (...args) => defaultApiClient.lookupWordIds(...args);
export const getWordsMasteryMap = (...args) => defaultApiClient.getWordsMasteryMap(...args);
export const addDiscoveredWord = (...args) => defaultApiClient.addDiscoveredWord(...args);
export const ensureWordsSeen = (...args) => defaultApiClient.ensureWordsSeen(...args);
export const resetUserVocabByLevel = (...args) =>
  defaultApiClient.resetUserVocabByLevel(...args);

// --- Progression path ---
export const getPathCurriculum = (...args) => defaultApiClient.getPathCurriculum(...args);
export const getSectionLesson = (...args) => defaultApiClient.getSectionLesson(...args);
export const getTeachingContent = (...args) => defaultApiClient.getTeachingContent(...args);
export const getGrammarExplanationCached = (...args) =>
  defaultApiClient.getGrammarExplanationCached(...args);
export const explainGrammarPoint = (...args) => defaultApiClient.explainGrammarPoint(...args);
export const completeTeachingNode = (...args) => defaultApiClient.completeTeachingNode(...args);
export const completeSection = (...args) => defaultApiClient.completeSection(...args);

// --- News ---
export const fetchNews = (...args) => defaultApiClient.fetchNews(...args);
export const getArticles = (...args) => defaultApiClient.getArticles(...args);
export const getArticle = (...args) => defaultApiClient.getArticle(...args);
export const saveReadingLog = (...args) => defaultApiClient.saveReadingLog(...args);
export const getReadArticleCount = (...args) => defaultApiClient.getReadArticleCount(...args);
export const getLearningDays = (...args) => defaultApiClient.getLearningDays(...args);

// --- Achievements ---
export const getAchievementDays = (...args) => defaultApiClient.getAchievementDays(...args);
export const recordAppOpen = (...args) => defaultApiClient.recordAppOpen(...args);
export const getAchievementProgress = (...args) => defaultApiClient.getAchievementProgress(...args);
export const getMakeupCheckinStatus = (...args) => defaultApiClient.getMakeupCheckinStatus(...args);
export const useMakeupCheckin = (...args) => defaultApiClient.useMakeupCheckin(...args);

// --- LLM ---
export const rewriteArticle = (...args) => defaultApiClient.rewriteArticle(...args);
export const translateWord = (...args) => defaultApiClient.translateWord(...args);
export const testLlmConnection = (...args) => defaultApiClient.testLlmConnection(...args);
export const saveLlmConfig = (...args) => defaultApiClient.saveLlmConfig(...args);
export const getLlmConfig = (...args) => defaultApiClient.getLlmConfig(...args);
export const fetchModels = (...args) => defaultApiClient.fetchModels(...args);
export const getBilingual = (...args) => defaultApiClient.getBilingual(...args);
export const translateText = (...args) => defaultApiClient.translateText(...args);
export const gradeTranslation = (...args) => defaultApiClient.gradeTranslation(...args);

// --- Settings ---
export const saveSetting = (...args) => defaultApiClient.saveSetting(...args);
export const getSetting = (...args) => defaultApiClient.getSetting(...args);

// --- Prompts ---
export const getAllPrompts = (...args) => defaultApiClient.getAllPrompts(...args);
export const getPrompt = (...args) => defaultApiClient.getPrompt(...args);
export const savePrompt = (...args) => defaultApiClient.savePrompt(...args);
export const resetPrompt = (...args) => defaultApiClient.resetPrompt(...args);
export const resetAllPrompts = (...args) => defaultApiClient.resetAllPrompts(...args);

// --- Update ---
export const checkUpdate = (...args) => defaultApiClient.checkUpdate(...args);

// --- Chat ---
export const chatCompletion = (...args) => defaultApiClient.chatCompletion(...args);
export const chatCompletionWithSession = (...args) =>
  defaultApiClient.chatCompletionWithSession(...args);
export const chatStreamWithSession = (...args) =>
  defaultApiClient.chatStreamWithSession(...args);
export const createChatSession = (...args) => defaultApiClient.createChatSession(...args);
export const getChatSessions = (...args) => defaultApiClient.getChatSessions(...args);
export const deleteChatSession = (...args) => defaultApiClient.deleteChatSession(...args);
export const getChatMessages = (...args) => defaultApiClient.getChatMessages(...args);
export const updateChatSessionTitle = (...args) =>
  defaultApiClient.updateChatSessionTitle(...args);
export const getAmigaProfile = (...args) => defaultApiClient.getAmigaProfile(...args);

export const shareText = (...args) => defaultApiClient.shareText(...args);

// --- Cloud sync ---
export const testCloudSync = (...args) => defaultApiClient.testCloudSync(...args);
export const getCloudSyncStatus = (...args) => defaultApiClient.getCloudSyncStatus(...args);
export const setCloudSyncEnabled = (...args) => defaultApiClient.setCloudSyncEnabled(...args);
export const runCloudSync = (...args) => defaultApiClient.runCloudSync(...args);
export const checkCloudRestore = (...args) => defaultApiClient.checkCloudRestore(...args);
export const restoreFromCloudWizard = (...args) =>
  defaultApiClient.restoreFromCloudWizard(...args);

// --- Reading ---
export const getReadingArticles = (...args) => defaultApiClient.getReadingArticles(...args);
export const regenerateReadingArticle = (...args) =>
  defaultApiClient.regenerateReadingArticle(...args);
export const ensureReadingArticle = (...args) => defaultApiClient.ensureReadingArticle(...args);
export const getReadingArticle = (...args) => defaultApiClient.getReadingArticle(...args);
export const markReadingArticleRead = (...args) => defaultApiClient.markReadingArticleRead(...args);
export const getOrGenerateReadingTest = (...args) =>
  defaultApiClient.getOrGenerateReadingTest(...args);
export const explainReadingAnswer = (...args) => defaultApiClient.explainReadingAnswer(...args);
export const submitReadingTest = (...args) => defaultApiClient.submitReadingTest(...args);
export const getReadingTestExplanations = (...args) =>
  defaultApiClient.getReadingTestExplanations(...args);
export const getCompletedReadingCount = (...args) =>
  defaultApiClient.getCompletedReadingCount(...args);
export const generateInitialReadingArticle = (...args) =>
  defaultApiClient.generateInitialReadingArticle(...args);
export const finishAndGenerateNextReadingArticle = (...args) =>
  defaultApiClient.finishAndGenerateNextReadingArticle(...args);
export const getImportedArticles = (...args) =>
  defaultApiClient.getImportedArticles(...args);
export const getImportedArticle = (...args) =>
  defaultApiClient.getImportedArticle(...args);
export const deleteImportedArticle = (...args) =>
  defaultApiClient.deleteImportedArticle(...args);
export const getImportedArticleChapters = (...args) =>
  defaultApiClient.getImportedArticleChapters(...args);
export const generateChapterCourseware = (...args) =>
  defaultApiClient.generateChapterCourseware(...args);
export const updateChapterCoursewareProgress = (...args) =>
  defaultApiClient.updateChapterCoursewareProgress(...args);
export const fetchYoutubeMetadata = (...args) =>
  defaultApiClient.fetchYoutubeMetadata(...args);
export const startYoutubeImport = (...args) =>
  defaultApiClient.startYoutubeImport(...args);
export const getYoutubeImportProgress = (...args) =>
  defaultApiClient.getYoutubeImportProgress(...args);
export const cancelYoutubeImport = (...args) =>
  defaultApiClient.cancelYoutubeImport(...args);
export const updateYtdlp = (...args) =>
  defaultApiClient.updateYtdlp(...args);

// --- Speaking ---
export const speakingListTopics = (...args) => defaultApiClient.speakingListTopics(...args);
export const getChapterClassroom = (...args) => defaultApiClient.getChapterClassroom(...args);
export const generateTopicTeachingPlan = (...args) => defaultApiClient.generateTopicTeachingPlan(...args);
export const generateChapterTeachingPlan = (...args) => defaultApiClient.generateChapterTeachingPlan(...args);
export const saveChapterClassroom = (...args) => defaultApiClient.saveChapterClassroom(...args);
export const getClassroomLiveConfig = (...args) => defaultApiClient.getClassroomLiveConfig(...args);
export const speakingStartSession = (...args) => defaultApiClient.speakingStartSession(...args);
export const speakingScoreTurn = (...args) => defaultApiClient.speakingScoreTurn(...args);
export const speakingRecordLiveTurn = (...args) =>
  defaultApiClient.speakingRecordLiveTurn(...args);
export const speakingHint = (...args) => defaultApiClient.speakingHint(...args);
export const speakingTranslate = (...args) => defaultApiClient.speakingTranslate(...args);
export const speakingFinish = (...args) => defaultApiClient.speakingFinish(...args);
export const getCompletedSpeakingCount = (...args) =>
  defaultApiClient.getCompletedSpeakingCount(...args);
export const getMultimodalConfig = (...args) => defaultApiClient.getMultimodalConfig(...args);
export const saveMultimodalConfig = (...args) => defaultApiClient.saveMultimodalConfig(...args);
export const testMultimodalConnection = (...args) =>
  defaultApiClient.testMultimodalConnection(...args);

// --- Soul Mate ---
export const initializeSoulMate = (...args) => defaultApiClient.initializeSoulMate(...args);
export const getSoulMateWorld = (...args) => defaultApiClient.getSoulMateWorld(...args);
export const updateSoulMate = (...args) => defaultApiClient.updateSoulMate(...args);
export const getSoulMateHome = (...args) => defaultApiClient.getSoulMateHome(...args);
export const generateSoulMateEpisode = (...args) =>
  defaultApiClient.generateSoulMateEpisode(...args);
export const getSoulMateEpisode = (...args) => defaultApiClient.getSoulMateEpisode(...args);
export const markSoulMateStoryRead = (...args) =>
  defaultApiClient.markSoulMateStoryRead(...args);
export const getSoulMateChat = (...args) => defaultApiClient.getSoulMateChat(...args);
export const submitSoulMateTurn = (...args) => defaultApiClient.submitSoulMateTurn(...args);
export const getSoulMateReplyOptions = (...args) =>
  defaultApiClient.getSoulMateReplyOptions(...args);
export const resetSoulMate = (...args) => defaultApiClient.resetSoulMate(...args);

// --- Scientific Learning Engine ---
export const leGetDashboard = (...args) => defaultApiClient.leGetDashboard(...args);
export const leGetForecast = (...args) => defaultApiClient.leGetForecast(...args);
export const leNextTask = (...args) => defaultApiClient.leNextTask(...args);
export const leSubmitTask = (...args) => defaultApiClient.leSubmitTask(...args);
export const leSkipTask = (...args) => defaultApiClient.leSkipTask(...args);
export const leUpdateSettings = (...args) => defaultApiClient.leUpdateSettings(...args);
export const leGetSkillBreakdown = (...args) => defaultApiClient.leGetSkillBreakdown(...args);
export const leScoreSpeech = (...args) => defaultApiClient.leScoreSpeech(...args);
export const lePlacementStart = (...args) => defaultApiClient.lePlacementStart(...args);
export const lePlacementSubmit = (...args) => defaultApiClient.lePlacementSubmit(...args);
