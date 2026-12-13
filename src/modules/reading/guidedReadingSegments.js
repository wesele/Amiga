import {
  buildArticleReadSegments,
  cleanHtmlText,
} from "@/shared/articleText.js";
import { readLocalJson, writeLocalJson } from "@/shared/localJsonStore.js";

export const GUIDED_SETTINGS_KEY = "reading_guided_settings";
export const PAUSE_SECONDS_OPTIONS = [2, 3, 4, 5, 8, 10];

export const GUIDED_PACE_OPTIONS = Object.freeze([
  "sentence",
  "compact",
  "standard",
  "paragraph",
]);

export const GUIDED_PACE_PROFILES = Object.freeze({
  sentence: {
    id: "sentence",
    targetWords: 0,
    hardMaxWords: 0,
    targetSec: 0,
    hardMaxSec: 0,
    orphanMaxWords: 0,
    silenceGapSec: 0,
  },
  compact: {
    id: "compact",
    targetWords: 18,
    hardMaxWords: 24,
    targetSec: 8,
    hardMaxSec: 11,
    orphanMaxWords: 7,
    silenceGapSec: 0.8,
  },
  standard: {
    id: "standard",
    targetWords: 30,
    hardMaxWords: 40,
    targetSec: 13,
    hardMaxSec: 17,
    orphanMaxWords: 9,
    silenceGapSec: 1.0,
  },
  paragraph: {
    id: "paragraph",
    targetWords: 65,
    hardMaxWords: 85,
    targetSec: 24,
    hardMaxSec: 32,
    orphanMaxWords: 12,
    silenceGapSec: 1.5,
  },
});

export const DEFAULT_GUIDED_SETTINGS = Object.freeze({
  paceMode: "standard",
  pauseSeconds: 4,
});

function clampInt(value, min, max, fallback) {
  const num = Number(value);
  if (!Number.isFinite(num)) return fallback;
  return Math.min(max, Math.max(min, Math.round(num)));
}

export function normalizePaceMode(raw) {
  if (GUIDED_PACE_OPTIONS.includes(raw?.paceMode)) {
    return raw.paceMode;
  }
  // Migrate legacy fixed sentence-count settings cleanly.
  const legacyCount = Number(raw?.sentencesPerGroup);
  if (Number.isFinite(legacyCount)) {
    if (legacyCount <= 1) return "sentence";
    if (legacyCount === 2) return "standard";
    if (legacyCount >= 3) return "paragraph";
  }
  return DEFAULT_GUIDED_SETTINGS.paceMode;
}

export function normalizeGuidedSettings(raw) {
  return {
    paceMode: normalizePaceMode(raw),
    pauseSeconds: clampInt(raw?.pauseSeconds, 1, 30, DEFAULT_GUIDED_SETTINGS.pauseSeconds),
  };
}

export function loadGuidedSettings() {
  return normalizeGuidedSettings(readLocalJson(GUIDED_SETTINGS_KEY, DEFAULT_GUIDED_SETTINGS));
}

export function saveGuidedSettings(settings) {
  const normalized = normalizeGuidedSettings(settings);
  writeLocalJson(GUIDED_SETTINGS_KEY, normalized);
  return normalized;
}

/**
 * Estimate spoken word count for European and CJK/mixed text so
 * sentence length drives pacing instead of raw sentence count.
 */
export function countSpeechWords(text) {
  const clean = cleanHtmlText(text).trim();
  if (!clean) return 0;
  const cjkMatches = clean.match(/[\u4e00-\u9fff\u3040-\u30ff\uac00-\ud7af]/g);
  const cjkCount = cjkMatches ? cjkMatches.length : 0;
  const nonCjk = clean.replace(/[\u4e00-\u9fff\u3040-\u30ff\uac00-\ud7af]+/g, " ").trim();
  const latinWords = nonCjk ? nonCjk.split(/\s+/).filter(Boolean).length : 0;
  // ~2 CJK characters roughly match 1 spoken word of listening load.
  return latinWords + Math.ceil(cjkCount / 2);
}

/**
 * Group an imported transcript (minimum unit = 1 timestamped paragraph) or
 * AI/news article (paragraph boundaries + word-budget pacing) into natural chunks.
 */
export function buildGuidedReadingGroups({
  isImported = false,
  importedParagraphs = [],
  paragraphs = [],
  paceMode = DEFAULT_GUIDED_SETTINGS.paceMode,
  sentencesPerGroup,
} = {}) {
  const resolvedMode =
    paceMode && GUIDED_PACE_OPTIONS.includes(paceMode)
      ? paceMode
      : normalizePaceMode({ sentencesPerGroup });
  const profile = GUIDED_PACE_PROFILES[resolvedMode] || GUIDED_PACE_PROFILES.standard;

  if (isImported) {
    if (!Array.isArray(importedParagraphs) || importedParagraphs.length === 0) return [];
    const items = [];
    for (let i = 0; i < importedParagraphs.length; i++) {
      const raw = importedParagraphs[i];
      const text = cleanHtmlText(raw?.text || "").replace(/\s+/g, " ").trim();
      if (!text) continue;
      const start = Number(raw?.start ?? 0);
      const nextStart = i + 1 < importedParagraphs.length ? Number(importedParagraphs[i + 1]?.start) : NaN;
      const fallbackEnd = Number.isFinite(nextStart) && nextStart > start ? nextStart : start + 5;
      const rawEnd = Number(raw?.end);
      const end = Number.isFinite(rawEnd) && rawEnd > start ? rawEnd : fallbackEnd;
      items.push({
        pidx: i,
        start,
        end,
        text,
        words: countSpeechWords(text),
      });
    }
    if (!items.length) return [];

    // Minimum unit for imported audio is one timestamped paragraph.
    if (profile.id === "sentence") {
      return items.map((item, idx) => ({
        index: idx,
        type: "imported",
        startParaIdx: item.pidx,
        endParaIdx: item.pidx,
        startTime: item.start,
        endTime: item.end,
        text: item.text,
        items: [item],
      }));
    }

    const groups = [];
    let current = [];
    let currentWords = 0;

    const flush = () => {
      if (!current.length) return;
      groups.push({
        index: groups.length,
        type: "imported",
        startParaIdx: current[0].pidx,
        endParaIdx: current[current.length - 1].pidx,
        startTime: current[0].start,
        endTime: current[current.length - 1].end,
        text: current.map((item) => item.text).join(" "),
        items: current,
      });
      current = [];
      currentWords = 0;
    };

    for (let i = 0; i < items.length; i++) {
      const item = items[i];
      if (!current.length) {
        current.push(item);
        currentWords = item.words;
        continue;
      }

      const prev = current[current.length - 1];
      const gapSec = Math.max(0, item.start - prev.end);
      const currentDuration = prev.end - current[0].start;
      const nextDuration = item.end - current[0].start;
      const nextWords = currentWords + item.words;

      const hasNaturalPause =
        gapSec >= profile.silenceGapSec && (currentWords >= 6 || currentDuration >= 3);
      const isLastItem = i === items.length - 1;
      const isTinyOrphanTail =
        isLastItem &&
        item.words <= profile.orphanMaxWords &&
        nextWords <= profile.hardMaxWords &&
        nextDuration <= profile.hardMaxSec;

      if (
        !isTinyOrphanTail &&
        (hasNaturalPause || nextWords > profile.targetWords || nextDuration > profile.targetSec)
      ) {
        flush();
        current.push(item);
        currentWords = item.words;
      } else {
        current.push(item);
        currentWords = nextWords;
      }
    }
    flush();
    return groups;
  }

  const segments = buildArticleReadSegments({ title: "", paragraphs });
  if (!segments.length) return [];

  if (profile.id === "sentence") {
    return segments.map((seg, idx) => ({
      index: idx,
      type: "tts",
      startParaIdx: seg.paragraphIndex,
      endParaIdx: seg.paragraphIndex,
      items: [
        {
          paragraphIndex: seg.paragraphIndex,
          sentenceIndex: seg.sentenceIndex,
          text: seg.text,
        },
      ],
      text: seg.text,
    }));
  }

  // Group strictly within each paragraph first so paragraph boundaries always create a natural pause.
  const segmentsByPara = new Map();
  for (const seg of segments) {
    const list = segmentsByPara.get(seg.paragraphIndex) || [];
    list.push({
      paragraphIndex: seg.paragraphIndex,
      sentenceIndex: seg.sentenceIndex,
      text: seg.text,
      words: countSpeechWords(seg.text),
    });
    segmentsByPara.set(seg.paragraphIndex, list);
  }

  const groups = [];
  for (const paraSegs of segmentsByPara.values()) {
    let current = [];
    let currentWords = 0;

    const flush = () => {
      if (!current.length) return;
      groups.push({
        index: groups.length,
        type: "tts",
        startParaIdx: current[0].paragraphIndex,
        endParaIdx: current[current.length - 1].paragraphIndex,
        items: current.map(({ paragraphIndex, sentenceIndex, text }) => ({
          paragraphIndex,
          sentenceIndex,
          text,
        })),
        text: current.map((item) => item.text).join(" "),
      });
      current = [];
      currentWords = 0;
    };

    for (let i = 0; i < paraSegs.length; i++) {
      const seg = paraSegs[i];
      if (!current.length) {
        current.push(seg);
        currentWords = seg.words;
        continue;
      }

      const nextWords = currentWords + seg.words;
      const isLastInPara = i === paraSegs.length - 1;
      const isShortOrphanTail =
        isLastInPara &&
        seg.words <= profile.orphanMaxWords &&
        nextWords <= profile.hardMaxWords;

      if (!isShortOrphanTail && nextWords > profile.targetWords) {
        flush();
        current.push(seg);
        currentWords = seg.words;
      } else {
        current.push(seg);
        currentWords = nextWords;
      }
    }
    flush();
  }
  return groups;
}

export function findStartGroupIndex(groups, bookmarkedParaIdx) {
  if (!Array.isArray(groups) || !groups.length) return 0;
  if (typeof bookmarkedParaIdx !== "number" || bookmarkedParaIdx < 0) return 0;
  const idx = groups.findIndex((group) => group.endParaIdx >= bookmarkedParaIdx);
  return idx >= 0 ? idx : 0;
}

/**
 * Extract only the just-played segment plus a small +-2 paragraph window
 * so long imported transcripts never bloat Live context.
 */
export function buildGuidedContextPayload(
  groups,
  groupIndex,
  { articleTitle = "", targetLang = "", nativeLang = "", cefrLevel = "", allParagraphTexts = [] } = {},
) {
  const group = Array.isArray(groups) ? groups[groupIndex] : null;
  if (!group) return { ok: false, reason: "No active guided reading segment" };

  const paras = Array.isArray(allParagraphTexts) ? allParagraphTexts : [];
  const prevStart = Math.max(0, group.startParaIdx - 2);
  const previousContext = paras
    .slice(prevStart, group.startParaIdx)
    .map((text) => cleanHtmlText(text).trim())
    .filter(Boolean);
  const nextContext = paras
    .slice(group.endParaIdx + 1, group.endParaIdx + 3)
    .map((text) => cleanHtmlText(text).trim())
    .filter(Boolean);

  return {
    ok: true,
    article_title: cleanHtmlText(articleTitle).trim(),
    target_language: targetLang,
    native_language: nativeLang || "zh",
    cefr_level: cefrLevel || "",
    segment_index: groupIndex + 1,
    total_segments: groups.length,
    just_played_text: group.text,
    previous_context: previousContext,
    next_context: nextContext,
  };
}

export const guidedReadingTools = [
  {
    name: "get_reading_context",
    description:
      "Fetch the exact sentences just played and +-2 surrounding paragraphs. Call this BEFORE answering whenever the learner says they didn't understand or asks about any word, phrase, or sentence.",
    parameters: {
      type: "OBJECT",
      properties: {},
    },
  },
  {
    name: "replay_segment",
    description:
      "Replay the current or previous segment at normal or slow speed. Use when the learner asks to listen again or hear it slower.",
    behavior: "NON_BLOCKING",
    parameters: {
      type: "OBJECT",
      properties: {
        target: { type: "STRING", enum: ["current", "previous"] },
        speed: { type: "STRING", enum: ["normal", "slow"] },
      },
      required: ["target", "speed"],
    },
  },
  {
    name: "guided_control",
    description:
      "Execute an explicit learner command to continue to the next segment, pause, or exit guided reading.",
    behavior: "NON_BLOCKING",
    parameters: {
      type: "OBJECT",
      properties: {
        action: { type: "STRING", enum: ["continue", "pause", "exit"] },
      },
      required: ["action"],
    },
  },
];

export function buildGuidedReadingInstruction({
  articleTitle = "",
  targetLang = "",
  nativeLang = "zh",
  cefrLevel = "",
} = {}) {
  const explainLang = nativeLang === "en" ? "English" : nativeLang === "es" ? "Spanish" : "Chinese";
  return [
    "You are an interactive reading-guide tutor inside the Amiga language app.",
    `Article title: "${cleanHtmlText(articleTitle).trim() || "Reading"}". Target language: ${targetLang || "target"}. Learner CEFR level: ${cefrLevel || "A2-B1"}.`,
    "How this mode works:",
    "- The app plays a short segment of the article, then pauses briefly with the microphone open.",
    "- NEVER speak on connection or volunteer greetings. Stay completely silent until the learner speaks.",
    `- When the learner says they did not understand or asks what a word/phrase/sentence means, ALWAYS call get_reading_context first, then explain concisely and clearly in ${explainLang} (focusing on core meaning and tricky vocabulary/grammar).`,
    "- After finishing an explanation, stop speaking and wait for either follow-up questions or an explicit continue instruction from the learner.",
    "- NEVER call guided_control(action='continue') on your own after answering a question. ONLY call guided_control(action='continue') when the learner explicitly says 'continue', '继续', '往下', 'next', etc.",
    "- If the learner asks to replay (e.g., '再放一遍', '慢点再放一遍', 'replay', 'play the previous one'), call replay_segment with target ('current' or 'previous') and speed ('normal' or 'slow'). If they ONLY asked for a replay without asking for an explanation, keep your verbal reply silent or ultra-brief so the replay starts immediately.",
    "- If the learner explicitly asks to continue ('继续', '往下放', 'continue'), pause ('暂停'), or exit ('退出导读'), call guided_control.",
  ].join("\n");
}
