import { beforeEach, describe, expect, it, vi } from "vitest";
import { createMemoryHistory, createRouter } from "vue-router";
import { flushPromises, mount } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import * as api from "@/shared/api.js";
import { setLocale } from "@/shared/i18n";
import i18nPlugin from "@/shared/i18n";
import {
  formatContinuousCefr,
  formatSkillAbility,
  gradeDictationInput,
} from "../engineFormat.js";

vi.mock("@tauri-apps/plugin-shell", () => ({}));
vi.mock("@/shared/speechTts.js", () => ({
  speakText: vi.fn(),
  stopSpeech: vi.fn(),
}));

const EngineHomePage = (await import("../EngineHomePage.vue")).default;
const EngineSessionPage = (await import("../EngineSessionPage.vue")).default;
const EnginePlacementPage = (await import("../EnginePlacementPage.vue")).default;
const TaskShadowing = (await import("../components/TaskShadowing.vue")).default;
const TaskSituationalQa = (await import("../components/TaskSituationalQa.vue")).default;

function makeDashboardFixture(overrides = {}) {
  return {
    abilities: {
      listen: {
        continuous_level: 2.37,
        cefr: "B1",
        progress_pct: 37,
        coverage_level: 2.35,
        irt_level: 2.40,
        uncertainty_sigma: 0.25,
        confidence_low: 2.05,
        confidence_high: 2.69,
      },
      speak: {
        continuous_level: 1.80,
        cefr: "A2",
        progress_pct: 80,
        coverage_level: 1.75,
        irt_level: 1.85,
        uncertainty_sigma: 0.28,
        confidence_low: 1.44,
        confidence_high: 2.16,
      },
    },
    saturation: {
      ratio: 0.32,
      percentage: 32,
      level: "low",
      button_label: "开始学习 · 饱和度 32%",
      realized_gain: 1.6,
      optimal_daily_gain: 5.0,
      remaining_optimal_gain: 3.4,
      due_backlog_count: 14,
    },
    history: [
      {
        local_date: "2026-12-13",
        listen_level_val: 2.32,
        speak_level_val: 1.76,
        listen_sigma: 0.26,
        speak_sigma: 0.29,
        study_minutes: 20,
        effective_gain: 2.0,
        saturation_ratio: 0.9,
      },
      {
        local_date: "2026-12-14",
        listen_level_val: 2.37,
        speak_level_val: 1.80,
        listen_sigma: 0.25,
        speak_sigma: 0.28,
        study_minutes: 10,
        effective_gain: 1.6,
        saturation_ratio: 0.32,
      },
    ],
    forecast: {
      horizon_days: 30,
      recommended_minutes: 20,
      custom_minutes: 20,
      listen: {
        no_study: [
          { day_offset: 0, local_date: "2026-12-14", mean: 2.37, p10: 2.2, p90: 2.5 },
          { day_offset: 30, local_date: "2027-01-13", mean: 2.05, p10: 1.85, p90: 2.25 },
        ],
        recommended: [
          { day_offset: 0, local_date: "2026-12-14", mean: 2.37, p10: 2.2, p90: 2.5 },
          { day_offset: 30, local_date: "2027-01-13", mean: 2.85, p10: 2.6, p90: 3.1 },
        ],
        custom: [
          { day_offset: 0, local_date: "2026-12-14", mean: 2.37, p10: 2.2, p90: 2.5 },
          { day_offset: 30, local_date: "2027-01-13", mean: 2.85, p10: 2.6, p90: 3.1 },
        ],
      },
      speak: {
        no_study: [
          { day_offset: 0, local_date: "2026-12-14", mean: 1.80, p10: 1.6, p90: 2.0 },
          { day_offset: 30, local_date: "2027-01-13", mean: 1.50, p10: 1.3, p90: 1.7 },
        ],
        recommended: [
          { day_offset: 0, local_date: "2026-12-14", mean: 1.80, p10: 1.6, p90: 2.0 },
          { day_offset: 30, local_date: "2027-01-13", mean: 2.35, p10: 2.1, p90: 2.6 },
        ],
        custom: [
          { day_offset: 0, local_date: "2026-12-14", mean: 1.80, p10: 1.6, p90: 2.0 },
          { day_offset: 30, local_date: "2027-01-13", mean: 2.35, p10: 2.1, p90: 2.6 },
        ],
      },
    },
    placement_completed: true,
    quiet_mode: false,
    silent_mode: false,
    daily_goal_minutes: 20,
    ...overrides,
  };
}

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/learn", name: "learn", component: EngineHomePage },
      { path: "/learn/hub", name: "learn-hub", component: { template: "<div/>" } },
      { path: "/learn/session", name: "engine-session", component: EngineSessionPage },
      { path: "/learn/placement", name: "engine-placement", component: EnginePlacementPage },
    ],
  });
}

describe("engineFormat helpers", () => {
  it("formats continuous CEFR values accurately", () => {
    expect(formatContinuousCefr(0)).toEqual({ cefr: "A1", pct: 0, label: "A1 · 0%" });
    expect(formatContinuousCefr(2.37)).toEqual({ cefr: "B1", pct: 37, label: "B1 · 37%" });
    expect(formatContinuousCefr(6.0)).toEqual({ cefr: "C2", pct: 100, label: "C2 · 100%" });
    expect(formatSkillAbility({ cefr: "A2", progress_pct: 80 }).label).toBe("A2 · 80%");
  });

  it("grades dictation with exact, accent-only, and partial credit", () => {
    expect(gradeDictationInput("¿Cómo estás?", "Cómo estás").exactMatch).toBe(true);
    const accent = gradeDictationInput("Como estas", "¿Cómo estás?");
    expect(accent.accentOnlyDiff).toBe(true);
    expect(accent.score).toBeGreaterThan(0.8);
    expect(gradeDictationInput("Buenos días", "Buenas tardes").score).toBeLessThan(0.5);
  });
});

describe("EngineHomePage", () => {
  let mockInvoke;

  beforeEach(() => {
    setActivePinia(createPinia());
    setLocale("zh", { persist: false });
    mockInvoke = vi.fn().mockImplementation((cmd, args) => {
      if (cmd === "get_target_language_cmd") return Promise.resolve("es");
      if (cmd === "le_get_dashboard_cmd") return Promise.resolve(makeDashboardFixture());
      if (cmd === "le_get_forecast_cmd") {
        const mins = args?.customMinutes ?? 60;
        const fc = makeDashboardFixture().forecast;
        fc.custom_minutes = mins;
        fc.listen.custom[1].mean = 3.05;
        return Promise.resolve(fc);
      }
      if (cmd === "le_update_settings_cmd") {
        return Promise.resolve({ quiet_mode: Boolean(args?.quietMode), silent_mode: Boolean(args?.silentMode) });
      }
      return Promise.resolve(null);
    });
    api.__setInvoke(mockInvoke);
  });

  it("renders listening & speaking levels, saturation CTA, and interactive forecast chart", async () => {
    const router = makeRouter();
    await router.push("/learn");
    const wrapper = mount(EngineHomePage, {
      global: { plugins: [router, i18nPlugin] },
    });
    await flushPromises();

    expect(wrapper.get('[data-testid="ability-card-listen"]').text()).toContain("B1");
    expect(wrapper.get('[data-testid="ability-card-listen"]').text()).toContain("37%");
    expect(wrapper.get('[data-testid="ability-card-speak"]').text()).toContain("A2");
    expect(wrapper.get('[data-testid="ability-card-speak"]').text()).toContain("80%");
    expect(wrapper.get('[data-testid="btn-start-engine-session"]').text()).toContain("饱和度 32%");
    expect(wrapper.find("svg.trend-svg").exists()).toBe(true);

    // Toggle silent mode refreshes forecast to reflect modality transfer
    await wrapper.get('[data-testid="toggle-silent-mode"]').trigger("click");
    await flushPromises();
    expect(mockInvoke).toHaveBeenCalledWith(
      "le_update_settings_cmd",
      expect.objectContaining({ silentMode: true }),
    );
    expect(mockInvoke).toHaveBeenCalledWith(
      "le_get_forecast_cmd",
      expect.objectContaining({ targetLang: "es" }),
    );
  });

  it("shows multi-session consolidation tip when slider >= 60 min/day", async () => {
    const router = makeRouter();
    await router.push("/learn");
    const wrapper = mount(EngineHomePage, {
      global: { plugins: [router, i18nPlugin] },
    });
    await flushPromises();

    const slider = wrapper.get('[data-testid="daily-minutes-slider"]');
    await slider.setValue("90");
    await slider.trigger("input");
    await flushPromises();

    expect(wrapper.find(".diminishing-hint").exists()).toBe(true);
  });
});

describe("EngineSessionPage", () => {
  let mockInvoke;
  let step;

  beforeEach(() => {
    setActivePinia(createPinia());
    setLocale("zh", { persist: false });
    step = 0;
    const tasks = [
      {
        scheduled: {
          task_id: "es-flashcard-a1-01",
          task_type: "flashcard",
          channel: "listen",
          cefr_level: "A1",
          difficulty_b: -2.2,
          est_duration_sec: 30,
          target_item_ids: ["es-vocab-a1-casa"],
          is_probe: false,
          utility_per_min: 1.2,
          expected_success_prob: 0.85,
          reason: "DueRescue",
          reason_text: "这 1 个词快忘了，赶紧复习巩固",
        },
        content: {
          mode: "listen_to_meaning",
          cards: [
            {
              item_id: "es-vocab-a1-casa",
              word_es: "casa",
              translation_zh: "房子；家",
              example_es: "Mi casa es grande.",
              example_zh: "我的房子很大。",
              options_zh: ["房子；家", "汽车", "面包", "桌子"],
              answer_idx: 0,
            },
          ],
        },
        generated_by_llm: false,
      },
      {
        scheduled: {
          task_id: "es-listening_comp-a1-01",
          task_type: "listening_comp",
          channel: "listen",
          cefr_level: "A1",
          difficulty_b: -2.0,
          est_duration_sec: 60,
          target_item_ids: ["es-vocab-a1-cafe"],
          is_probe: true,
          utility_per_min: 1.0,
          expected_success_prob: 0.84,
          reason: "CalibrationProbe",
          reason_text: "校准探针：检验听力理解稳定性",
        },
        content: {
          audio_script_es: "Quiero un café con leche, por favor.",
          question_zh: "说话人想要什么？",
          options_zh: ["一杯加奶咖啡", "一杯橙汁", "一杯茶", "一杯水"],
          answer_idx: 0,
          explanation_zh: "café con leche 是加奶咖啡。",
        },
        generated_by_llm: true,
      },
      {
        scheduled: {
          task_id: "es-dictation-a1-01",
          task_type: "dictation",
          channel: "listen",
          cefr_level: "A1",
          difficulty_b: -1.9,
          est_duration_sec: 50,
          target_item_ids: ["es-vocab-a1-hola"],
          is_probe: false,
          utility_per_min: 1.0,
          expected_success_prob: 0.85,
          reason: "NewFrontier",
          reason_text: "引入新词听写练习",
        },
        content: {
          sentence_es: "Hola amigo",
          translation_zh: "你好，朋友",
          word_tiles: ["Hola", "amigo"],
          focus_zh: "注意 h 不发音",
        },
        generated_by_llm: false,
      },
    ];

    mockInvoke = vi.fn().mockImplementation((cmd) => {
      if (cmd === "get_target_language_cmd") return Promise.resolve("es");
      if (cmd === "le_get_dashboard_cmd") return Promise.resolve(makeDashboardFixture());
      if (cmd === "le_next_task_cmd") {
        const next = tasks[Math.min(step, tasks.length - 1)];
        step += 1;
        return Promise.resolve(next);
      }
      if (cmd === "le_submit_task_cmd") {
        return Promise.resolve(makeDashboardFixture().abilities);
      }
      return Promise.resolve(null);
    });
    api.__setInvoke(mockInvoke);
  });

  it("flows through flashcard, listening comprehension, and dictation micro-tasks", async () => {
    const router = makeRouter();
    await router.push("/learn/session");
    const wrapper = mount(EngineSessionPage, {
      global: { plugins: [router, i18nPlugin] },
    });
    await flushPromises();

    // 1. Flashcard
    expect(wrapper.get('[data-testid="task-reason-banner"]').text()).toContain("快忘了");
    await wrapper.findAll(".opt-btn")[0].trigger("click");
    await wrapper.find(".grade-btn.g3").trigger("click");
    await flushPromises();

    // 2. Listening comprehension (probe + AI badge)
    expect(wrapper.get('[data-testid="task-reason-banner"]').text()).toContain("校准探针");
    expect(wrapper.find(".tag-ai").exists()).toBe(true);
    await wrapper.findAll(".opt-item")[0].trigger("click");
    await wrapper.find(".next-btn").trigger("click");
    await flushPromises();

    // 3. Dictation
    expect(wrapper.text()).toContain("听写");
    expect(mockInvoke).toHaveBeenCalledWith(
      "le_submit_task_cmd",
      expect.objectContaining({ targetLang: "es" }),
    );
  });
});

describe("Phase 4: Placement, Shadowing, and Situational Q&A", () => {
  let mockInvoke;

  beforeEach(() => {
    setActivePinia(createPinia());
    setLocale("zh", { persist: false });
    mockInvoke = vi.fn().mockImplementation((cmd) => {
      if (cmd === "get_target_language_cmd") return Promise.resolve("es");
      if (cmd === "le_score_speech_cmd") {
        return Promise.resolve({
          transcript: "Quiero un café con leche.",
          pronunciation_score: 88,
          fluency_score: 84,
          relevance_score: 92,
          total_score: 88,
          normalized_score: 0.88,
          feedback_zh: "发音自然清晰",
          improved_example_es: "Quisiera un café con leche, por favor.",
        });
      }
      if (cmd === "le_placement_start_cmd") {
        return Promise.resolve({
          session_id: "place-1",
          finished: false,
          step_number: 1,
          total_steps: 2,
          task: {
            task_id: "es-listening_comp-a2-01",
            task_type: "listening_comp",
            channel: "listen",
            cefr_level: "A2",
            difficulty_b: -1.2,
            content: {
              audio_script_es: "Buenos días.",
              question_zh: "对方说了什么？",
              options_zh: ["早上好", "晚安", "再见", "谢谢"],
              answer_idx: 0,
            },
          },
        });
      }
      if (cmd === "le_placement_submit_cmd") {
        return Promise.resolve({
          session_id: "place-1",
          finished: true,
          step_number: 2,
          total_steps: 2,
          abilities: makeDashboardFixture().abilities,
        });
      }
      return Promise.resolve(null);
    });
    api.__setInvoke(mockInvoke);
  });

  it("completes adaptive placement flow from prior to calibrated result", async () => {
    const router = makeRouter();
    await router.push("/learn/placement");
    const wrapper = mount(EnginePlacementPage, {
      global: { plugins: [router, i18nPlugin] },
    });
    await flushPromises();

    await wrapper.get('[data-testid="prior-A2"]').trigger("click");
    await wrapper.get('[data-testid="btn-start-placement"]').trigger("click");
    await flushPromises();

    expect(wrapper.text()).toContain("对方说了什么？");
    await wrapper.findAll(".opt-btn")[0].trigger("click");
    await flushPromises();

    expect(wrapper.find('[data-testid="placement-result"]').exists()).toBe(true);
    expect(wrapper.text()).toContain("B1 · 37%");
  });

  it("scores shadowing and situational QA via text fallback when mic is unavailable", async () => {
    const shadow = mount(TaskShadowing, {
      props: {
        content: {
          sentence_es: "Buenos días, ¿cómo está?",
          translation_zh: "早上好，您怎么样？",
          phonetic_focus_zh: "注意重音",
        },
        targetItemIds: ["es-vocab-a1-buenos"],
        silentMode: true,
      },
      global: { plugins: [i18nPlugin] },
    });
    await shadow.find(".text-toggle").trigger("click");
    await shadow.find(".fallback-input").setValue("Buenos días");
    await shadow.find(".rec-btn").trigger("click");
    await flushPromises();
    expect(shadow.text()).toContain("88 / 100");
    await shadow.find(".next-btn").trigger("click");
    expect(shadow.emitted("complete")[0][0].score).toBe(0.88);

    const qa = mount(TaskSituationalQa, {
      props: {
        content: {
          scene_zh: "在咖啡店点单",
          ai_prompt_es: "¿Qué desea tomar?",
          ai_prompt_zh: "您想喝点什么？",
          expected_points_zh: ["说出饮品"],
          sample_reply_es: "Un café con leche.",
        },
        targetItemIds: ["es-vocab-a1-cafe"],
        silentMode: true,
      },
      global: { plugins: [i18nPlugin] },
    });
    await qa.find(".text-toggle").trigger("click");
    await qa.find(".fallback-input").setValue("Quiero un café con leche.");
    await qa.find(".rec-btn").trigger("click");
    await flushPromises();
    expect(qa.text()).toContain("发音自然清晰");
    await qa.find(".next-btn").trigger("click");
    expect(qa.emitted("complete")[0][0].score).toBe(0.88);
  });

  it("disables dictation mode switch after checking answer and colors low speech score badge red", async () => {
    const TaskDictation = (await import("../components/TaskDictation.vue")).default;
    const dict = mount(TaskDictation, {
      props: {
        content: {
          sentence_es: "Buenos días",
          translation_zh: "早上好",
          word_tiles: ["Buenos", "días"],
        },
        silentMode: true,
      },
      global: { plugins: [i18nPlugin] },
    });
    const modeBtns = dict.findAll(".mode-btn");
    await modeBtns[1].trigger("click");
    await dict.find(".dictation-input").setValue("Buenos dias");
    await dict.find(".check-btn").trigger("click");
    expect(dict.findAll(".mode-btn")[0].attributes("disabled")).toBeDefined();

    mockInvoke = vi.fn().mockImplementation((cmd) => {
      if (cmd === "le_score_speech_cmd") {
        return Promise.resolve({
          transcript: "Hola",
          pronunciation_score: 0,
          fluency_score: 0,
          relevance_score: 40,
          total_score: 40,
          normalized_score: 0.4,
          feedback_zh: "回答偏题",
          improved_example_es: "Un café, por favor.",
          is_text_fallback: true,
        });
      }
      return Promise.resolve(null);
    });
    api.__setInvoke(mockInvoke);
    const qaLow = mount(TaskSituationalQa, {
      props: {
        content: {
          scene_zh: "点单",
          ai_prompt_es: "¿Qué desea?",
          ai_prompt_zh: "需要什么？",
        },
        silentMode: true,
      },
      global: { plugins: [i18nPlugin] },
    });
    await qaLow.find(".text-toggle").trigger("click");
    await qaLow.find(".fallback-input").setValue("Hola");
    await qaLow.find(".rec-btn").trigger("click");
    await flushPromises();
    expect(qaLow.find(".total-badge").classes()).toContain("bad");
    expect(qaLow.text()).toContain("文本模式");
  });

  it("enforces blind audio placement, collapsible daily prompts, listen-first flashcards, and order-sensitive dictation", async () => {
    const { gradeDictationInput } = await import("../engineFormat.js");
    const ordered = gradeDictationInput("tengo un perro", "tengo un perro");
    const scrambled = gradeDictationInput("perro un tengo", "tengo un perro");
    expect(ordered.score).toBe(1.0);
    expect(scrambled.score).toBeLessThan(0.5);

    // 1. Placement hides Spanish prompt text and removes hint button
    mockInvoke = vi.fn().mockImplementation((cmd) => {
      if (cmd === "get_target_language_cmd") return Promise.resolve("es");
      if (cmd === "le_get_dashboard_cmd") return Promise.resolve(makeDashboardFixture());
      if (cmd === "le_placement_start_cmd") {
        return Promise.resolve({
          session_id: "place-blind",
          finished: false,
          step_number: 1,
          total_steps: 10,
          task: {
            task_id: "es-situational_qa-a1-08",
            task_type: "situational_qa",
            channel: "speak",
            cefr_level: "A1",
            difficulty_b: -1.85,
            content: {
              scene_zh: "马德里街头 · 问路",
              ai_prompt_es: "Hola, ¿está buscando algún lugar por aquí?",
              ai_prompt_zh: "您好，您在这附近找什么地方吗？",
            },
          },
        });
      }
      return Promise.resolve(null);
    });
    api.__setInvoke(mockInvoke);
    const router = makeRouter();
    await router.push("/learn/placement");
    const placeWrap = mount(EnginePlacementPage, {
      global: { plugins: [router, i18nPlugin] },
    });
    await flushPromises();
    await placeWrap.get('[data-testid="btn-start-placement"]').trigger("click");
    await flushPromises();
    expect(placeWrap.find('[data-testid="placement-blind-audio-cue"]').exists()).toBe(true);
    expect(placeWrap.text()).not.toContain("Hola, ¿está buscando algún lugar por aquí?");
    expect(placeWrap.text()).not.toContain("参考提示");

    // 2. Daily TaskSituationalQa hides prompt text until toggled when not silent
    const qaDaily = mount(TaskSituationalQa, {
      props: {
        content: {
          scene_zh: "马德里咖啡馆 · 点单",
          ai_prompt_es: "Buenos días, ¿qué le pongo para beber hoy?",
          ai_prompt_zh: "早上好，今天您想喝点什么？",
        },
        silentMode: false,
      },
      global: { plugins: [i18nPlugin] },
    });
    expect(qaDaily.find('[data-testid="qa-prompt-text"]').exists()).toBe(false);
    await qaDaily.get('[data-testid="btn-toggle-qa-text"]').trigger("click");
    expect(qaDaily.find('[data-testid="qa-prompt-text"]').text()).toContain("Buenos días");

    // 3. TaskFlashcard hides spelling in listen_to_meaning before answer when not silent
    const TaskFlashcard = (await import("../components/TaskFlashcard.vue")).default;
    const fc = mount(TaskFlashcard, {
      props: {
        content: {
          mode: "listen_to_meaning",
          cards: [
            {
              item_id: "es-vocab-a1-hola",
              word_es: "hola",
              translation_zh: "你好",
              options_zh: ["你好", "再见", "谢谢", "早上好"],
              answer_idx: 0,
            },
          ],
        },
        silentMode: false,
      },
      global: { plugins: [i18nPlugin] },
    });
    expect(fc.find('[data-testid="flashcard-word-es"]').exists()).toBe(false);
    expect(fc.find('[data-testid="flashcard-listen-first-hint"]').exists()).toBe(true);
    await fc.findAll(".opt-btn")[0].trigger("click");
    expect(fc.find('[data-testid="flashcard-word-es"]').text()).toBe("hola");

    // 4. TaskFlashcard forces grade=1 (Again) and disables Hard/Good/Easy when wrong option picked
    const fcWrong = mount(TaskFlashcard, {
      props: {
        content: {
          mode: "listen_to_meaning",
          cards: [
            {
              item_id: "es-vocab-a1-hola",
              word_es: "hola",
              translation_zh: "你好",
              options_zh: ["你好", "再见", "谢谢", "早上好"],
              answer_idx: 0,
            },
          ],
        },
        silentMode: true,
      },
      global: { plugins: [i18nPlugin] },
    });
    await fcWrong.findAll(".opt-btn")[1].trigger("click");
    expect(fcWrong.find(".grade-btn.g2").attributes("disabled")).toBeDefined();
    expect(fcWrong.find(".grade-btn.g3").attributes("disabled")).toBeDefined();
    expect(fcWrong.find(".grade-btn.g4").attributes("disabled")).toBeDefined();
    await fcWrong.find(".grade-btn.g1").trigger("click");
    expect(fcWrong.emitted("complete")[0][0].itemOutcomes[0].grade).toBe(1);
  });
});
