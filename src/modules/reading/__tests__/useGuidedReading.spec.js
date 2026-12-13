import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { ref } from "vue";
import {
  buildGuidedContextPayload,
  buildGuidedReadingGroups,
  findStartGroupIndex,
  normalizeGuidedSettings,
} from "../guidedReadingSegments.js";
import { useGuidedReading } from "../useGuidedReading.js";

function createFakeLiveHarness() {
  let handlers = null;
  const connected = ref(false);
  const micEnabled = ref(false);
  const micError = ref("");
  const speaking = ref(false);
  const error = ref("");

  const instance = {
    connected,
    micEnabled,
    micError,
    speaking,
    error,
    status: ref("idle"),
    connect: vi.fn(async () => {
      connected.value = true;
      handlers.onEvent({ type: "ready" });
    }),
    disconnect: vi.fn(async () => {
      connected.value = false;
      micEnabled.value = false;
      speaking.value = false;
    }),
    startMic: vi.fn(async () => {
      micEnabled.value = true;
    }),
    stopMic: vi.fn(async () => {
      micEnabled.value = false;
    }),
    stopAudio: vi.fn(() => {
      speaking.value = false;
    }),
    silence: vi.fn(),
    send: vi.fn(),
  };

  return {
    instance,
    factory: (opts) => {
      handlers = opts;
      return instance;
    },
    emit: (event) => handlers.onEvent(event),
    callTool: (name, args) => handlers.onTool(name, args),
    setSpeaking: (val) => {
      speaking.value = val;
    },
  };
}

function createFakeAudioEl() {
  const listeners = new Map();
  return {
    src: "blob:fake-audio",
    currentTime: 0,
    playbackRate: 1,
    paused: true,
    play: vi.fn(function () {
      this.paused = false;
      return Promise.resolve();
    }),
    pause: vi.fn(function () {
      this.paused = true;
    }),
    addEventListener: vi.fn((name, fn) => {
      if (!listeners.has(name)) listeners.set(name, new Set());
      listeners.get(name).add(fn);
    }),
    removeEventListener: vi.fn((name, fn) => {
      listeners.get(name)?.delete(fn);
    }),
    trigger: (name) => {
      for (const fn of [...(listeners.get(name) || [])]) fn();
    },
  };
}

describe("guidedReadingSegments", () => {
  it("supports sentence mode and respects paragraph boundaries in standard/compact modes", () => {
    const sentenceGroups = buildGuidedReadingGroups({
      isImported: false,
      paragraphs: ["One. Two. Three.", "Four. Five."],
      paceMode: "sentence",
    });
    expect(sentenceGroups).toHaveLength(5);

    // Paragraph 1 short sentences stay separate from Paragraph 2 sentences
    const standardGroups = buildGuidedReadingGroups({
      isImported: false,
      paragraphs: ["One. Two.", "Three. Four."],
      paceMode: "standard",
    });
    expect(standardGroups).toHaveLength(2);
    expect(standardGroups[0].text).toBe("One. Two.");
    expect(standardGroups[1].text).toBe("Three. Four.");
    expect(findStartGroupIndex(standardGroups, 1)).toBe(1);
  });

  it("splits long sentences alone, merges short dialogue, and absorbs short orphan tails within a paragraph", () => {
    const longSentence =
      "Although the weather forecast had warned everyone about heavy rain all afternoon, the outdoor market remained surprisingly crowded and lively until sunset.";
    const shortA = "Let us go.";
    const shortB = "Hurry up.";
    const tinyTail = "Now.";

    const groups = buildGuidedReadingGroups({
      isImported: false,
      paragraphs: [`${longSentence} ${shortA} ${shortB} ${tinyTail}`],
      paceMode: "compact",
    });
    expect(groups).toHaveLength(2);
    expect(groups[0].text).toBe(longSentence);
    expect(groups[1].text).toBe(`${shortA} ${shortB} ${tinyTail}`);
  });

  it("treats one timestamped imported paragraph as the minimum unit without mid-paragraph splits", () => {
    const importedParagraphs = [
      {
        start: 0.58,
        end: 25.97,
        text: "clase va a ser un poco controversial. ¿Qué es&nbsp;más importante cuando aprendemos español? ¿Hablar rápido o entender todo?",
      },
      {
        start: 25.97,
        end: 41.05,
        text: "En los apuntes de la clase de hoy te dejo esta rueda de habilidades.",
      },
    ];

    for (const mode of ["sentence", "compact", "standard", "paragraph"]) {
      const groups = buildGuidedReadingGroups({
        isImported: true,
        importedParagraphs,
        paceMode: mode,
      });
      expect(groups).toHaveLength(2);
      expect(groups[0]).toMatchObject({ startParaIdx: 0, endParaIdx: 0, startTime: 0.58, endTime: 25.97 });
      expect(groups[1]).toMatchObject({ startParaIdx: 1, endParaIdx: 1, startTime: 25.97, endTime: 41.05 });
    }
  });

  it("merges short imported paragraphs in standard mode and breaks on silence gaps", () => {
    const importedParagraphs = [
      { start: 0, end: 3, text: "Uno dos tres cuatro cinco seis." },
      { start: 3.1, end: 6, text: "Siete ocho nueve." },
      { start: 7.5, end: 11, text: "Diez once doce." },
      { start: 11.2, end: 14, text: "Trece catorce." },
      { start: 14.1, end: 18, text: "Quince dieciséis." },
    ];
    const groups = buildGuidedReadingGroups({
      isImported: true,
      importedParagraphs,
      paceMode: "standard",
    });
    expect(groups).toHaveLength(2);
    expect(groups[0]).toMatchObject({ startParaIdx: 0, endParaIdx: 1, startTime: 0, endTime: 6 });
    expect(groups[1]).toMatchObject({ startParaIdx: 2, endParaIdx: 4, startTime: 7.5, endTime: 18 });

    const ctx = buildGuidedContextPayload(groups, 1, {
      articleTitle: "Demo",
      targetLang: "es",
      nativeLang: "zh",
      cefrLevel: "A2",
      allParagraphTexts: importedParagraphs.map((p) => p.text),
    });
    expect(ctx.previous_context).toEqual([
      "Uno dos tres cuatro cinco seis.",
      "Siete ocho nueve.",
    ]);
    expect(ctx.next_context).toEqual([]);
  });

  it("migrates legacy sentencesPerGroup setting into paceMode", () => {
    expect(normalizeGuidedSettings({ sentencesPerGroup: 1, pauseSeconds: 5 })).toEqual({
      paceMode: "sentence",
      pauseSeconds: 5,
    });
    expect(normalizeGuidedSettings({ sentencesPerGroup: 2, pauseSeconds: 4 })).toEqual({
      paceMode: "standard",
      pauseSeconds: 4,
    });
    expect(normalizeGuidedSettings({ sentencesPerGroup: 5, pauseSeconds: 6 })).toEqual({
      paceMode: "paragraph",
      pauseSeconds: 6,
    });
  });
});

describe("useGuidedReading", () => {
  beforeEach(() => {
    localStorage.clear();
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("plays TTS group with mic off, pauses X seconds with mic on, and auto-advances when silent", async () => {
    const live = createFakeLiveHarness();
    const speakCalls = [];
    const guided = useGuidedReading({
      getArticleInfo: () => ({
        title: "Story",
        isImported: false,
        paragraphs: ["Sentence one. Sentence two.", "Sentence three."],
        targetLang: "es",
        nativeLang: "zh",
        cefrLevel: "A2",
      }),
      getConfig: async () => ({ api_key: "test-key", model: "gemini-4-live" }),
      speak: (text, lang, opts) => {
        speakCalls.push({ text, lang, opts });
        opts.onStart?.();
        return true;
      },
      stopSpeak: vi.fn(),
      liveFactory: live.factory,
    });

    guided.updateSettings({ paceMode: "standard", pauseSeconds: 3 });

    await guided.start();
    expect(live.instance.connect).toHaveBeenCalledTimes(1);
    expect(guided.phase.value).toBe("playing");
    expect(live.instance.micEnabled.value).toBe(false);
    expect(speakCalls).toHaveLength(1);
    expect(speakCalls[0].text).toBe("Sentence one.");

    speakCalls[0].opts.onEnd();
    expect(speakCalls).toHaveLength(2);
    expect(speakCalls[1].text).toBe("Sentence two.");

    speakCalls[1].opts.onEnd();
    await Promise.resolve();
    await Promise.resolve();

    expect(guided.phase.value).toBe("pausing");
    expect(live.instance.startMic).toHaveBeenCalledTimes(1);
    expect(guided.pauseRemainingSec.value).toBe(3);

    await vi.advanceTimersByTimeAsync(3100);
    await Promise.resolve();

    expect(live.instance.stopMic).toHaveBeenCalled();
    expect(guided.currentGroupIndex.value).toBe(1);
    expect(guided.phase.value).toBe("playing");
    expect(speakCalls[2].text).toBe("Sentence three.");

    await guided.stop();
  });

  it("lets Gemini Live answer during pause and requires explicit continue afterward", async () => {
    const live = createFakeLiveHarness();
    const speakCalls = [];
    const guided = useGuidedReading({
      getArticleInfo: () => ({
        title: "Story",
        isImported: false,
        paragraphs: ["Primera frase.", "Segunda frase."],
        targetLang: "es",
        nativeLang: "zh",
        cefrLevel: "A2",
      }),
      getConfig: async () => ({ api_key: "test-key", model: "gemini-4-live" }),
      speak: (text, lang, opts) => {
        speakCalls.push({ text, lang, opts });
        return true;
      },
      stopSpeak: vi.fn(),
      liveFactory: live.factory,
      inactivityTimeoutMs: 60000,
    });

    guided.updateSettings({ paceMode: "sentence", pauseSeconds: 4 });
    await guided.start();

    speakCalls[0].opts.onEnd();
    await Promise.resolve();
    await Promise.resolve();
    expect(guided.phase.value).toBe("pausing");

    // User speaks during pause
    live.emit({ type: "student_started" });
    live.emit({ type: "student_text", text: "Primera 什么意思", finished: true });
    expect(guided.phase.value).toBe("listening");

    // Even after 10s, countdown was cancelled and should NOT auto-advance
    await vi.advanceTimersByTimeAsync(10000);
    expect(guided.currentGroupIndex.value).toBe(0);

    // Live fetches context and answers
    const ctx = live.callTool("get_reading_context", {});
    expect(ctx.ok).toBe(true);
    expect(ctx.just_played_text).toBe("Primera frase.");

    live.emit({ type: "audio_started" });
    live.setSpeaking(true);
    live.emit({ type: "teacher_text", text: "意思是第一句话。" });
    expect(guided.phase.value).toBe("answering");

    live.emit({ type: "turn_ended", cancelled: false });
    live.setSpeaking(false);
    live.emit({ type: "audio_drained" });
    await Promise.resolve();

    // Must wait for explicit continue
    expect(guided.phase.value).toBe("awaiting_continue");
    expect(guided.currentGroupIndex.value).toBe(0);

    // User says continue
    live.emit({ type: "student_started" });
    live.emit({ type: "student_text", text: "继续", finished: true });
    await Promise.resolve();
    await Promise.resolve();

    expect(live.instance.silence).toHaveBeenCalled();
    expect(guided.currentGroupIndex.value).toBe(1);
    expect(guided.phase.value).toBe("playing");

    await guided.stop();
  });

  it("auto-pauses and closes mic after 60s inactivity in awaiting_continue", async () => {
    const live = createFakeLiveHarness();
    const speakCalls = [];
    const guided = useGuidedReading({
      getArticleInfo: () => ({
        title: "Story",
        isImported: false,
        paragraphs: ["Uno.", "Dos."],
        targetLang: "es",
        nativeLang: "zh",
      }),
      getConfig: async () => ({ api_key: "test-key", model: "gemini-4-live" }),
      speak: (text, lang, opts) => {
        speakCalls.push({ text, lang, opts });
        return true;
      },
      stopSpeak: vi.fn(),
      liveFactory: live.factory,
      inactivityTimeoutMs: 60000,
    });

    guided.updateSettings({ paceMode: "sentence", pauseSeconds: 3 });
    await guided.start();
    speakCalls[0].opts.onEnd();
    await Promise.resolve();
    await Promise.resolve();

    live.emit({ type: "student_started" });
    live.emit({ type: "teacher_text", text: "解释一下" });
    live.emit({ type: "turn_ended", cancelled: false });
    await Promise.resolve();
    await Promise.resolve();
    expect(guided.phase.value).toBe("awaiting_continue");

    await vi.advanceTimersByTimeAsync(60100);
    await Promise.resolve();
    expect(guided.phase.value).toBe("paused");
    expect(live.instance.micEnabled.value).toBe(false);

    await guided.stop();
  });

  it("supports slow replay of imported audio slice and returns to pausing on pure replay", async () => {
    const live = createFakeLiveHarness();
    const audioEl = createFakeAudioEl();
    const guided = useGuidedReading({
      getArticleInfo: () => ({
        title: "Imported",
        isImported: true,
        importedParagraphs: [
          { start: 0, end: 4, text: "Hola." },
          { start: 4, end: 9, text: "Adiós." },
        ],
        paragraphs: ["Hola.", "Adiós."],
        targetLang: "es",
        nativeLang: "zh",
      }),
      getAudioEl: () => audioEl,
      getConfig: async () => ({ api_key: "test-key", model: "gemini-4-live" }),
      liveFactory: live.factory,
    });

    guided.updateSettings({ paceMode: "sentence", pauseSeconds: 3 });
    await guided.start();
    expect(guided.phase.value).toBe("playing");
    expect(audioEl.currentTime).toBe(0);
    expect(audioEl.playbackRate).toBe(1);

    // Finish first slice
    audioEl.currentTime = 4;
    audioEl.trigger("timeupdate");
    await Promise.resolve();
    await Promise.resolve();
    expect(guided.phase.value).toBe("pausing");

    // User asks to replay slowly (pure tool call without teacher speech)
    live.emit({ type: "student_started" });
    live.callTool("replay_segment", { target: "current", speed: "slow" });
    live.emit({ type: "turn_ended", cancelled: false });
    await Promise.resolve();
    await Promise.resolve();

    expect(guided.phase.value).toBe("playing");
    expect(audioEl.playbackRate).toBe(0.75);
    expect(audioEl.currentTime).toBe(0);

    audioEl.currentTime = 4;
    audioEl.trigger("timeupdate");
    await Promise.resolve();
    await Promise.resolve();
    expect(guided.phase.value).toBe("pausing");
    expect(audioEl.playbackRate).toBe(1);

    await guided.stop();
  });

  it("freezes pause countdown on mic_activity and does not cut off Gemini after get_reading_context", async () => {
    const live = createFakeLiveHarness();
    const speakCalls = [];
    const guided = useGuidedReading({
      getArticleInfo: () => ({
        title: "Story",
        isImported: false,
        paragraphs: ["Uno.", "Dos."],
        targetLang: "es",
        nativeLang: "zh",
      }),
      getConfig: async () => ({ api_key: "test-key", model: "gemini-4-live" }),
      speak: (text, lang, opts) => {
        speakCalls.push({ text, lang, opts });
        return true;
      },
      stopSpeak: vi.fn(),
      liveFactory: live.factory,
    });

    guided.updateSettings({ paceMode: "sentence", pauseSeconds: 3 });
    await guided.start();
    speakCalls[0].opts.onEnd();
    await Promise.resolve();
    await Promise.resolve();
    expect(guided.phase.value).toBe("pausing");

    // Local mic detects speech before server sends student_started / student_text
    live.emit({ type: "mic_activity" });
    expect(guided.phase.value).toBe("listening");

    // Advance past 3s pause: must NOT advance to group 1
    live.emit({ type: "student_text", text: "这句话什么意思", finished: true });
    await vi.advanceTimersByTimeAsync(5000);
    expect(guided.currentGroupIndex.value).toBe(0);

    // Server calls get_reading_context and emits an intermediate turn_ended before speaking
    const ctx = live.callTool("get_reading_context", {});
    expect(ctx.ok).toBe(true);
    live.emit({ type: "turn_ended", cancelled: false });
    await Promise.resolve();
    expect(guided.phase.value).toBe("answering");

    // Advance 6s while Gemini streams its spoken answer — must NOT restart pauseTimer or advance
    live.emit({ type: "audio_started" });
    live.setSpeaking(true);
    live.emit({ type: "teacher_text", text: "这句话的意思是..." });
    await vi.advanceTimersByTimeAsync(6000);
    expect(guided.currentGroupIndex.value).toBe(0);
    expect(guided.phase.value).toBe("answering");

    // Reject auto-continue inside the same turn after answering
    const illegalContinue = live.callTool("guided_control", { action: "continue" });
    expect(illegalContinue.ok).toBe(false);

    // Finish answering -> waits for explicit continue
    live.emit({ type: "turn_ended", cancelled: false });
    live.setSpeaking(false);
    live.emit({ type: "audio_drained" });
    await Promise.resolve();
    await Promise.resolve();
    expect(guided.phase.value).toBe("awaiting_continue");
    expect(guided.currentGroupIndex.value).toBe(0);

    await guided.stop();
  });

  it("cancels pauseTimer if teacher audio starts directly while phase is still pausing", async () => {
    const live = createFakeLiveHarness();
    const speakCalls = [];
    const guided = useGuidedReading({
      getArticleInfo: () => ({
        title: "Story",
        isImported: false,
        paragraphs: ["Uno.", "Dos."],
        targetLang: "es",
        nativeLang: "zh",
      }),
      getConfig: async () => ({ api_key: "test-key", model: "gemini-4-live" }),
      speak: (text, lang, opts) => {
        speakCalls.push({ text, lang, opts });
        return true;
      },
      stopSpeak: vi.fn(),
      liveFactory: live.factory,
    });

    guided.updateSettings({ paceMode: "sentence", pauseSeconds: 3 });
    await guided.start();
    speakCalls[0].opts.onEnd();
    await Promise.resolve();
    await Promise.resolve();
    expect(guided.phase.value).toBe("pausing");

    // Gemini starts answering without emitting student_started first
    live.emit({ type: "audio_started" });
    live.setSpeaking(true);
    live.emit({ type: "teacher_text", text: "让我来解释" });
    expect(guided.phase.value).toBe("answering");

    await vi.advanceTimersByTimeAsync(5000);
    expect(guided.currentGroupIndex.value).toBe(0);
    expect(guided.phase.value).toBe("answering");

    live.emit({ type: "turn_ended", cancelled: false });
    live.setSpeaking(false);
    live.emit({ type: "audio_drained" });
    await Promise.resolve();
    await Promise.resolve();
    expect(guided.phase.value).toBe("awaiting_continue");

    await guided.stop();
  });
});
