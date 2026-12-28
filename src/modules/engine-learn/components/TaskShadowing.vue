<template>
  <div class="task-card">
    <div class="task-kind-label">
      <EngineIcon name="speech" />
      <span>{{ t("engine.taskShadowing") }}</span>
    </div>

    <div v-if="silentMode || scored || showTargetText" class="target-box" data-testid="shadow-target-text">
      <div class="target-es">{{ content.sentence_es }}</div>
      <div class="target-zh">{{ content.translation_zh }}</div>
      <div v-if="content.phonetic_focus_zh" class="phonetic-tip">
        <EngineIcon name="target" />
        <span>{{ content.phonetic_focus_zh }}</span>
      </div>
    </div>

    <div v-if="!silentMode" class="audio-row">
      <button type="button" class="audio-btn" @click="playModel(1.0)">
        <EngineIcon name="volume" />
        <span>{{ t("engine.playModel") }}</span>
      </button>
      <button type="button" class="audio-btn secondary" @click="playModel(0.75)">
        <EngineIcon name="speed" />
        <span>0.75x</span>
      </button>
      <button
        v-if="!scored"
        type="button"
        class="audio-btn secondary"
        data-testid="btn-toggle-shadow-text"
        @click="showTargetText = !showTargetText"
      >
        <span>{{ showTargetText ? t("engine.hideTargetText") : t("engine.showTargetText") }}</span>
      </button>
    </div>

    <div v-if="!scored" class="record-box">
      <button
        v-if="!textFallback"
        type="button"
        class="rec-btn"
        :class="{ recording: rec.isRecording.value }"
        :disabled="evaluating"
        @click="toggleRecord"
      >
        <EngineIcon :name="rec.isRecording.value ? 'stop' : 'mic'" />
        <span>
          {{
            evaluating
              ? t("engine.evaluatingSpeech")
              : rec.isRecording.value
                ? `${t("engine.stopAndScore")} (${recTimerLabel})`
                : t("engine.startShadowingRec")
          }}
        </span>
      </button>

      <div v-if="textFallback" class="fallback-box">
        <input
          v-model="fallbackText"
          type="text"
          class="fallback-input"
          :placeholder="t('engine.typeShadowingHint')"
        />
        <button
          type="button"
          class="rec-btn"
          :disabled="evaluating || !fallbackText.trim()"
          @click="submitTextFallback"
        >
          {{ evaluating ? t("engine.evaluatingText") : t("engine.checkAnswer") }}
        </button>
      </div>

      <button
        type="button"
        class="text-toggle"
        @click="textFallback = !textFallback"
      >
        {{ textFallback ? t("engine.useMicInstead") : t("engine.cantSpeakNow") }}
      </button>

      <p v-if="rec.error.value || evalError" class="err-msg">
        {{ rec.error.value || evalError }}
      </p>
    </div>

    <div v-if="scored" class="score-panel">
      <div class="score-head">
        <span class="total-badge" :class="scoreBadgeClass">{{ scored.total_score }} / 100</span>
        <span v-if="scored.is_text_fallback" class="sub-scores">
          {{ t("engine.textEvalNote") }}
        </span>
        <span v-else class="sub-scores">
          {{ t("engine.pronunciation") }} {{ scored.pronunciation_score }} ·
          {{ t("engine.fluency") }} {{ scored.fluency_score }} ·
          {{ t("engine.relevance") }} {{ scored.relevance_score }}
        </span>
      </div>
      <div class="transcript-box">
        <span class="tx-lbl">{{ scored.is_text_fallback ? t("engine.userReplyText") : t("engine.heardText") }}</span>
        <span>{{ scored.transcript }}</span>
      </div>
      <p class="feedback-text">{{ scored.feedback_zh }}</p>
      <button type="button" class="next-btn" @click="finish">
        {{ t("engine.continue") }}
      </button>
    </div>
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useI18n } from "@/shared/i18n";
import { leScoreSpeech } from "@/shared/api.js";
import { speakText, stopSpeech } from "@/shared/speechTts.js";
import EngineIcon from "./EngineIcon.vue";
import { useAudioRecorder } from "../useAudioRecorder.js";
import { scoreEngineSpeechAudio } from "../geminiLiveSpeechEval.js";

const props = defineProps({
  content: { type: Object, required: true },
  targetItemIds: { type: Array, default: () => [] },
  cefrLevel: { type: String, default: "A1" },
  silentMode: { type: Boolean, default: false },
});

const emit = defineEmits(["complete"]);
const { t } = useI18n();
const rec = useAudioRecorder();

const evaluating = ref(false);
const evalError = ref("");
const scored = ref(null);
const showTargetText = ref(false);
const textFallback = ref(false);
const fallbackText = ref("");
const recSeconds = ref(0);
let recTimer = null;
let evalAbort = null;

const recTimerLabel = computed(() => {
  const s = recSeconds.value;
  return `00:${String(s).padStart(2, "0")}`;
});

const scoreBadgeClass = computed(() => {
  const v = scored.value?.total_score ?? 0;
  if (v >= 80) return "ok";
  if (v >= 60) return "warn";
  return "bad";
});

function startRecClock() {
  recSeconds.value = 0;
  if (recTimer) clearInterval(recTimer);
  recTimer = setInterval(() => {
    recSeconds.value += 1;
  }, 1000);
}

function stopRecClock() {
  if (recTimer) {
    clearInterval(recTimer);
    recTimer = null;
  }
}

function playModel(rate = 1.0) {
  if (props.silentMode || !props.content?.sentence_es) return;
  speakText(props.content.sentence_es, "es", { rate });
}

async function toggleRecord() {
  evalError.value = "";
  if (!rec.isRecording.value) {
    stopSpeech();
    const ok = await rec.startRecording();
    if (ok) startRecClock();
    return;
  }
  stopRecClock();
  evaluating.value = true;
  if (evalAbort) evalAbort.abort();
  evalAbort = new AbortController();
  try {
    const { base64, format, blob, pcm16Chunks, peak } = await rec.stopRecording();
    scored.value = await scoreEngineSpeechAudio({
      taskType: "shadowing",
      targetTextEs: props.content.sentence_es || "",
      promptZh: props.content.translation_zh || "",
      cefrLevel: props.cefrLevel,
      audioBase64: base64,
      audioFormat: format,
      audioBlob: blob,
      pcm16Chunks,
      peak,
      signal: evalAbort.signal,
    });
  } catch (e) {
    if (evalAbort?.signal?.aborted) return;
    evalError.value = e?.message || String(e || t("engine.speechEvalFail"));
  } finally {
    evaluating.value = false;
  }
}

async function submitTextFallback() {
  evalError.value = "";
  evaluating.value = true;
  try {
    scored.value = await leScoreSpeech({
      taskType: "shadowing",
      targetTextEs: props.content.sentence_es || "",
      promptZh: props.content.translation_zh || "",
      cefrLevel: props.cefrLevel,
      audioBase64: null,
      audioFormat: null,
      transcriptFallback: fallbackText.value,
    });
  } catch (e) {
    evalError.value = String(e || t("engine.speechEvalFail"));
  } finally {
    evaluating.value = false;
  }
}

function finish() {
  const norm = scored.value?.normalized_score ?? 0.75;
  const grade = norm >= 0.88 ? 4 : norm >= 0.7 ? 3 : norm >= 0.5 ? 2 : 1;
  emit("complete", {
    score: norm,
    itemOutcomes: props.targetItemIds.map((id) => ({
      item_id: id,
      grade,
      score: norm,
    })),
  });
}

onMounted(() => {
  if (!props.silentMode) {
    playModel(1.0);
  }
});

onBeforeUnmount(() => {
  if (evalAbort) {
    evalAbort.abort();
    evalAbort = null;
  }
  stopRecClock();
  stopSpeech();
  rec.cleanup();
});
</script>

<style scoped>
.task-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 14px;
  box-shadow: var(--elevation-1);
}

.task-kind-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  font-weight: 700;
  color: var(--text-light);
}

.target-box {
  background: var(--surface-variant);
  border-radius: 12px;
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.target-es {
  font-size: 18px;
  font-weight: 800;
  color: var(--text);
}

.target-zh {
  font-size: 14px;
  color: var(--text-light);
}

.phonetic-tip {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  font-size: 12.5px;
  color: #0b6fa4;
  font-weight: 600;
}

.audio-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.audio-btn {
  flex: 1;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  border: 1px solid var(--blue);
  background: var(--blue-bg);
  color: #0b6fa4;
  border-radius: 10px;
  padding: 9px 12px;
  font-size: 13.5px;
  font-weight: 700;
  cursor: pointer;
}

.audio-btn.secondary {
  flex: 0 0 auto;
  border-color: var(--border);
  background: var(--surface-variant);
  color: var(--text);
}

.record-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.rec-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border: none;
  background: var(--green);
  color: #fff;
  border-radius: 12px;
  padding: 14px;
  font-size: 15px;
  font-weight: 800;
  cursor: pointer;
}

.rec-btn.recording {
  background: var(--red);
  animation: pulse-rec 1.4s infinite;
}

@keyframes pulse-rec {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.85; }
}

.rec-btn:disabled {
  opacity: 0.6;
  cursor: default;
}

.fallback-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.fallback-input {
  border: 1.5px solid var(--border);
  border-radius: 10px;
  padding: 10px 12px;
  font-size: 14px;
}

.text-toggle {
  border: none;
  background: transparent;
  color: var(--text-light);
  font-size: 12px;
  text-decoration: underline;
  cursor: pointer;
}

.err-msg {
  margin: 0;
  font-size: 12.5px;
  color: var(--red);
}

.score-panel {
  border-top: 1px solid var(--border);
  padding-top: 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.score-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
}

.total-badge {
  padding: 4px 10px;
  border-radius: 999px;
  font-weight: 800;
  font-size: 14px;
}

.total-badge.ok {
  background: var(--green-bg);
  color: #2f7d00;
}

.total-badge.warn {
  background: var(--orange-bg);
  color: #8a4b00;
}

.total-badge.bad {
  background: var(--red-bg);
  color: #b91c1c;
}

.sub-scores {
  font-size: 12.5px;
  color: var(--text-light);
  font-weight: 600;
}

.transcript-box {
  background: var(--surface-variant);
  border-radius: 10px;
  padding: 10px;
  font-size: 13.5px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.tx-lbl {
  font-size: 11px;
  font-weight: 700;
  color: var(--text-light);
}

.feedback-text {
  margin: 0;
  font-size: 13.5px;
  color: var(--text);
}

.next-btn {
  border: none;
  background: var(--green);
  color: #fff;
  border-radius: 12px;
  padding: 12px;
  font-size: 15px;
  font-weight: 700;
  cursor: pointer;
}
</style>
