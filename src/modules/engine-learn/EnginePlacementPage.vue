<template>
  <div class="placement-page" :class="{ 'tv-content-pane': isTvLayoutMode }">
    <header class="place-head">
      <button type="button" class="back-btn" @click="requestExit">
        <EngineIcon name="arrowLeft" />
        <span>{{ t("engine.exit") }}</span>
      </button>
      <div class="head-center">
        <h1 class="place-title">{{ t("engine.placementTitle") }}</h1>
        <div v-if="stage === 'testing'" class="place-prog-track">
          <div class="place-prog-fill" :style="{ width: placementProgressPct + '%' }" />
        </div>
      </div>
      <span v-if="stage === 'testing'" class="step-pill">
        {{ stepNum }} / {{ totalSteps }}
      </span>
      <span v-else class="head-spacer" aria-hidden="true" />
    </header>

    <!-- Stage 1: Self-assessment prior -->
    <section v-if="stage === 'prior'" class="prior-card">
      <p class="prior-desc">{{ t("engine.placementDesc") }}</p>

      <div class="prior-grid">
        <button
          v-for="opt in priorOptions"
          :key="opt.cefr"
          type="button"
          class="prior-opt"
          :class="{ selected: selectedPrior === opt.cefr }"
          :data-testid="`prior-${opt.cefr}`"
          @click="selectedPrior = opt.cefr"
        >
          <span class="prior-cefr">{{ opt.cefr }}</span>
          <span class="prior-lbl">{{ t(opt.labelKey) }}</span>
        </button>
      </div>

      <label class="quiet-check" :class="{ checked: quietPlacement }">
        <input v-model="quietPlacement" type="checkbox" />
        <span>{{ t("engine.quietPlacementOpt") }}</span>
      </label>

      <div class="bottom-cta-area">
        <button
          type="button"
          class="primary-btn"
          data-testid="btn-start-placement"
          :disabled="loading"
          @click="startPlacement"
        >
          {{ loading ? t("engine.loading") : t("engine.startPlacementBtn") }}
        </button>
      </div>
      <p v-if="errorMsg" class="err-msg">{{ errorMsg }}</p>
    </section>

    <!-- Stage 2: Adaptive placement test -->
    <section v-else-if="stage === 'testing' && currentTask" class="test-wrap">
      <div v-if="currentTask.task_type === 'listening_comp'" class="task-card">
        <div class="task-kind">
          <EngineIcon name="headphones" />
          <span>{{ t("engine.taskListening") }} ({{ currentTask.cefr_level }})</span>
        </div>
        <div class="audio-row">
          <button type="button" class="audio-btn" @click="playListening(1.0)">
            <EngineIcon name="volume" />
            <span>{{ t("engine.playListening") }}</span>
          </button>
          <button type="button" class="audio-btn secondary" @click="playListening(0.75)">
            <EngineIcon name="speed" />
            <span>0.75x</span>
          </button>
        </div>
        <div class="q-text">{{ currentTask.content.question_zh }}</div>
        <div class="opts-col">
          <button
            v-for="(opt, idx) in currentTask.content.options_zh"
            :key="idx"
            type="button"
            class="opt-btn"
            :disabled="submitting"
            @click="submitListening(idx)"
          >
            {{ ["A", "B", "C", "D"][idx] }}. {{ opt }}
          </button>
        </div>
      </div>

      <div v-else-if="currentTask.task_type === 'dictation'" class="task-card">
        <div class="task-kind">
          <EngineIcon name="edit" />
          <span>{{ t("engine.taskDictation") }} ({{ currentTask.cefr_level }})</span>
        </div>
        <div class="audio-row">
          <button type="button" class="audio-btn" @click="playDictation(1.0)">
            <EngineIcon name="volume" />
            <span>{{ t("engine.playSentence") }}</span>
          </button>
          <button type="button" class="audio-btn secondary" @click="playDictation(0.72)">
            <EngineIcon name="speed" />
            <span>0.72x</span>
          </button>
        </div>
        <textarea
          v-model="dictInput"
          rows="2"
          class="text-input"
          :placeholder="t('engine.typeSpanishHint')"
        />
        <div class="accent-bar" aria-label="Spanish accents">
          <button
            v-for="ch in SPANISH_ACCENTS"
            :key="ch"
            type="button"
            class="accent-chip"
            :disabled="submitting"
            @click="appendDictAccent(ch)"
          >
            {{ ch }}
          </button>
        </div>
        <button
          type="button"
          class="primary-btn"
          :disabled="submitting || !dictInput.trim()"
          @click="submitDictation"
        >
          {{ submitting ? t("engine.loading") : t("engine.continue") }}
        </button>
      </div>

      <div v-else class="task-card">
        <div class="task-kind">
          <EngineIcon :name="isShadowingTask ? 'speech' : 'chat'" />
          <span>
            {{ isShadowingTask ? t("engine.taskShadowing") : t("engine.taskSituationalQa") }}
            ({{ currentTask.cefr_level }})
          </span>
        </div>

        <div v-if="!isShadowingTask && currentTask.content.scene_zh" class="scene-box">
          <div class="scene-lbl">{{ t("engine.sceneLabel") }}</div>
          <p class="scene-text">{{ currentTask.content.scene_zh }}</p>
        </div>

        <p class="audio-cue" data-testid="placement-blind-audio-cue">
          {{ isShadowingTask ? t("engine.listenToShadowHint") : t("engine.listenToPromptHint") }}
        </p>

        <div class="audio-row">
          <button type="button" class="audio-btn" @click="playSpeakPrompt(1.0)">
            <EngineIcon name="volume" />
            <span>{{ isShadowingTask ? t("engine.playModel") : t("engine.playQuestion") }}</span>
          </button>
          <button
            type="button"
            class="audio-btn secondary"
            @click="playSpeakPrompt(0.75)"
          >
            <EngineIcon name="speed" />
            <span>0.75x</span>
          </button>
        </div>

        <button
          v-if="!textFallback"
          type="button"
          class="rec-btn"
          :class="{ recording: rec.isRecording.value }"
          :disabled="submitting"
          @click="toggleSpeakRecord"
        >
          <EngineIcon :name="rec.isRecording.value ? 'stop' : 'mic'" />
          <span>
            {{
              submitting
                ? t("engine.evaluatingSpeech")
                : rec.isRecording.value
                  ? t("engine.stopAndScore")
                  : isShadowingTask
                    ? t("engine.startShadowingRec")
                    : t("engine.startQaRec")
            }}
          </span>
        </button>

        <div v-else class="fallback-col">
          <textarea
            v-model="textReply"
            rows="2"
            class="text-input"
            :placeholder="isShadowingTask ? t('engine.typeShadowingHint') : t('engine.typeReplyHint')"
          />
          <button
            type="button"
            class="primary-btn"
            :disabled="submitting || !textReply.trim()"
            @click="submitSpeakText"
          >
            {{ submitting ? t("engine.evaluatingText") : t("engine.continue") }}
          </button>
        </div>

        <button type="button" class="text-toggle" @click="textFallback = !textFallback">
          {{ textFallback ? t("engine.useMicInstead") : t("engine.cantSpeakNow") }}
        </button>
      </div>

      <p v-if="lastVoiceNote" class="last-voice-pill" data-testid="placement-last-voice">
        {{ lastVoiceNote }}
      </p>

      <p v-if="rec.error.value || errorMsg" class="err-msg">
        {{ rec.error.value || errorMsg }}
      </p>
    </section>

    <!-- Stage 3: Result -->
    <section v-else-if="stage === 'done'" class="result-card" data-testid="placement-result">
      <div class="res-icon-wrap">
        <EngineIcon name="target" />
      </div>
      <h2>{{ t("engine.placementDoneTitle") }}</h2>
      <div v-if="finalAbilities" class="res-abilities">
        <div class="res-box">
          <span>{{ t("engine.listen") }}</span>
          <strong>{{ formatSkillAbility(finalAbilities.listen).label }}</strong>
        </div>
        <div class="res-box">
          <span>{{ t("engine.speak") }}</span>
          <strong>{{ formatSkillAbility(finalAbilities.speak).label }}</strong>
          <small v-if="quietPlacement" class="res-note">{{ t("engine.quietSpeakUntested") }}</small>
        </div>
      </div>
      <div class="res-actions">
        <button type="button" class="primary-btn" @click="goSession">
          {{ t("engine.startFirstSession") }}
        </button>
        <button type="button" class="secondary-btn" @click="goHome">
          {{ t("engine.backHome") }}
        </button>
      </div>
    </section>

    <!-- Confirm Exit Modal during active placement -->
    <div v-if="confirmExitOpen" class="modal-backdrop" @click.self="confirmExitOpen = false">
      <div class="confirm-card">
        <h3>{{ t("engine.exitConfirmTitle") }}</h3>
        <p>{{ t("engine.exitConfirmSub", { done: Math.max(0, stepNum - 1), total: totalSteps }) }}</p>
        <div class="confirm-actions">
          <button type="button" class="secondary-btn" @click="confirmExitOpen = false">
            {{ t("engine.continuePracticeBtn") }}
          </button>
          <button type="button" class="danger-btn" @click="goHome">
            {{ t("engine.confirmExitBtn") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useRouter } from "vue-router";
import { useI18n } from "@/shared/i18n";
import { useTargetLangStore } from "@/stores/targetLang.js";
import { isTvLayoutMode } from "@/shared/appMode.js";
import { getMultimodalConfig, leGetDashboard, lePlacementStart, lePlacementSubmit } from "@/shared/api.js";
import { speakText, stopSpeech } from "@/shared/speechTts.js";
import EngineIcon from "./components/EngineIcon.vue";
import { formatSkillAbility, gradeDictationInput } from "./engineFormat.js";
import { useAudioRecorder } from "./useAudioRecorder.js";
import {
  isGeminiLiveSpeechEvalConfigured,
  scoreEngineSpeechAudio,
} from "./geminiLiveSpeechEval.js";

const router = useRouter();
const { t } = useI18n();
const targetLangStore = useTargetLangStore();
const rec = useAudioRecorder();

const stage = ref("prior"); // "prior" | "testing" | "done"
const selectedPrior = ref("A1");
const quietPlacement = ref(false);
const loading = ref(false);
const submitting = ref(false);
const errorMsg = ref("");
const confirmExitOpen = ref(false);

const sessionId = ref("");
const stepNum = ref(1);
const totalSteps = ref(10);
const currentTask = ref(null);
const finalAbilities = ref(null);

const dictInput = ref("");
const textFallback = ref(false);
const textReply = ref("");
const lastVoiceNote = ref("");
const SPANISH_ACCENTS = ["á", "é", "í", "ó", "ú", "ü", "ñ", "¿", "¡"];
let evalAbort = null;

const priorOptions = [
  { cefr: "A1", labelKey: "engine.priorA1" },
  { cefr: "A2", labelKey: "engine.priorA2" },
  { cefr: "B1", labelKey: "engine.priorB1" },
  { cefr: "B2", labelKey: "engine.priorB2" },
];

const targetLang = computed(() => targetLangStore.targetLang || "es");
const isShadowingTask = computed(() => currentTask.value?.task_type === "shadowing");
const placementProgressPct = computed(() =>
  Math.min(100, Math.round(((stepNum.value - 1) / Math.max(1, totalSteps.value)) * 100)),
);

function autoPlayCurrentTask(task) {
  if (!task) return;
  if (task.task_type === "listening_comp" && task.content?.audio_script_es) {
    speakText(task.content.audio_script_es, "es");
  } else if (task.task_type === "dictation" && task.content?.sentence_es) {
    speakText(task.content.sentence_es, "es");
  } else if (task.content?.ai_prompt_es || task.content?.sentence_es) {
    speakText(task.content.ai_prompt_es || task.content.sentence_es, "es");
  }
}

function applyStepResponse(res) {
  if (res.finished) {
    finalAbilities.value = res.abilities;
    stage.value = "done";
    currentTask.value = null;
  } else {
    stepNum.value = res.step_number;
    totalSteps.value = res.total_steps;
    currentTask.value = res.task;
    dictInput.value = "";
    textReply.value = "";
    autoPlayCurrentTask(res.task);
  }
}

async function startPlacement() {
  loading.value = true;
  errorMsg.value = "";
  lastVoiceNote.value = "";
  try {
    const res = await lePlacementStart(
      targetLang.value,
      selectedPrior.value,
      quietPlacement.value,
    );
    sessionId.value = res.session_id;
    stage.value = "testing";
    applyStepResponse(res);
  } catch (e) {
    errorMsg.value = String(e || t("engine.loadFailed"));
  } finally {
    loading.value = false;
  }
}

async function submitStep(payload) {
  submitting.value = true;
  errorMsg.value = "";
  stopSpeech();
  try {
    const res = await lePlacementSubmit({
      targetLang: targetLang.value,
      sessionId: sessionId.value,
      taskId: currentTask.value.task_id,
      taskType: currentTask.value.task_type,
      channel: currentTask.value.channel,
      difficultyB: currentTask.value.difficulty_b,
      quietMode: quietPlacement.value,
      ...payload,
    });
    applyStepResponse(res);
  } catch (e) {
    errorMsg.value = String(e || t("engine.submitFailed"));
  } finally {
    submitting.value = false;
  }
}

function submitListening(idx) {
  lastVoiceNote.value = "";
  const correct = idx === currentTask.value.content?.answer_idx;
  submitStep({ score: correct ? 1.0 : 0.0 });
}

function appendDictAccent(ch) {
  dictInput.value += ch;
}

function submitDictation() {
  lastVoiceNote.value = "";
  const g = gradeDictationInput(dictInput.value, currentTask.value.content?.sentence_es || "");
  submitStep({ score: g.score });
}

async function toggleSpeakRecord() {
  errorMsg.value = "";
  if (!rec.isRecording.value) {
    stopSpeech();
    await rec.startRecording();
    return;
  }
  submitting.value = true;
  if (evalAbort) evalAbort.abort();
  evalAbort = new AbortController();
  try {
    const { base64, format, blob, pcm16Chunks, peak } = await rec.stopRecording();
    const targetTextEs =
      currentTask.value.content?.ai_prompt_es || currentTask.value.content?.sentence_es || "";
    const promptZh =
      currentTask.value.content?.scene_zh || currentTask.value.content?.translation_zh || "";
    const cefrLevel = currentTask.value.cefr_level;

    const mmConfig = await getMultimodalConfig().catch(() => null);
    if (isGeminiLiveSpeechEvalConfigured(mmConfig)) {
      const scored = await scoreEngineSpeechAudio({
        taskType: currentTask.value.task_type,
        targetTextEs,
        promptZh,
        cefrLevel,
        audioBase64: base64,
        audioFormat: format,
        audioBlob: blob,
        pcm16Chunks,
        peak,
        mmConfig,
        signal: evalAbort.signal,
      });
      if (scored?.transcript) {
        lastVoiceNote.value = t("engine.placementLastVoice", {
          text: scored.transcript,
          score: scored.total_score ?? Math.round((scored.normalized_score ?? 0) * 100),
        });
      }
      await submitStep({
        score: scored.normalized_score,
        targetTextEs,
        promptZh,
        cefrLevel,
      });
    } else {
      await submitStep({
        audioBase64: base64,
        audioFormat: format,
        targetTextEs,
        promptZh,
        cefrLevel,
      });
    }
  } catch (e) {
    if (evalAbort?.signal?.aborted) return;
    errorMsg.value = e?.message || String(e || t("engine.speechEvalFail"));
  } finally {
    submitting.value = false;
  }
}

async function submitSpeakText() {
  await submitStep({
    transcriptFallback: textReply.value,
    targetTextEs: currentTask.value.content?.ai_prompt_es || currentTask.value.content?.sentence_es || "",
    promptZh: currentTask.value.content?.scene_zh || currentTask.value.content?.translation_zh || "",
    cefrLevel: currentTask.value.cefr_level,
  });
}

function playListening(rate = 1.0) {
  speakText(currentTask.value?.content?.audio_script_es || "", "es", { rate });
}

function playDictation(rate = 1.0) {
  speakText(currentTask.value?.content?.sentence_es || "", "es", { rate });
}

function playSpeakPrompt(rate = 1.0) {
  speakText(
    currentTask.value?.content?.ai_prompt_es || currentTask.value?.content?.sentence_es || "",
    "es",
    { rate },
  );
}

function requestExit() {
  if (stage.value === "testing") {
    confirmExitOpen.value = true;
    return;
  }
  goHome();
}

function goHome() {
  router.replace({ name: "learn" });
}

function goSession() {
  router.replace({ name: "engine-session" });
}

onMounted(async () => {
  try {
    const dash = await leGetDashboard(targetLang.value, 7, 7, null);
    if (dash?.quiet_mode) quietPlacement.value = true;
  } catch (_) {}
});

onBeforeUnmount(() => {
  if (evalAbort) {
    evalAbort.abort();
    evalAbort = null;
  }
  stopSpeech();
  rec.cleanup();
});
</script>

<style scoped>
.placement-page {
  padding: 14px 16px 28px;
  max-width: 640px;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.place-head {
  display: grid;
  grid-template-columns: auto 1fr auto;
  align-items: center;
  gap: 10px;
}

.back-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border: 1px solid var(--border);
  background: var(--surface);
  color: var(--text);
  border-radius: 10px;
  padding: 6px 10px;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}

.head-center {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
}

.place-title {
  margin: 0;
  font-size: 17px;
  font-weight: 800;
  text-align: center;
}

.place-prog-track {
  width: 100%;
  max-width: 180px;
  height: 5px;
  background: var(--surface-variant);
  border-radius: 999px;
  overflow: hidden;
}

.place-prog-fill {
  height: 100%;
  background: var(--blue);
  transition: width 0.25s ease;
}

.step-pill {
  font-size: 12px;
  font-weight: 800;
  padding: 4px 10px;
  border-radius: 999px;
  background: var(--blue-bg);
  color: #0b6fa4;
}

.head-spacer {
  width: 62px;
}

.prior-card,
.task-card,
.result-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  box-shadow: var(--elevation-1);
}

.prior-desc {
  margin: 0;
  font-size: 14px;
  line-height: 1.5;
  color: var(--text-light);
}

.prior-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}

.prior-opt {
  border: 1.5px solid var(--border);
  background: var(--surface);
  border-radius: 12px;
  padding: 12px;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 4px;
  cursor: pointer;
}

.prior-opt.selected {
  border-color: var(--green);
  background: var(--green-bg);
}

.prior-cefr {
  font-size: 16px;
  font-weight: 800;
}

.prior-lbl {
  font-size: 12.5px;
  color: var(--text-light);
  text-align: left;
}

.quiet-check {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--text-light);
  padding: 8px 10px;
  border-radius: 10px;
  background: var(--surface-variant);
  cursor: pointer;
}

.quiet-check.checked {
  background: var(--purple-bg);
  color: var(--purple);
  font-weight: 600;
}

.task-kind {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  font-weight: 700;
  color: var(--text-light);
}

.scene-box {
  background: var(--orange-bg);
  border-radius: 10px;
  padding: 9px 11px;
}

.scene-lbl {
  font-size: 11px;
  font-weight: 800;
  color: #8a4b00;
}

.scene-text {
  margin: 2px 0 0;
  font-size: 13px;
  color: #5a3200;
}

.audio-row {
  display: flex;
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
  padding: 10px;
  font-weight: 700;
  cursor: pointer;
}

.audio-btn.secondary {
  flex: 0 0 auto;
  border-color: var(--border);
  background: var(--surface-variant);
  color: var(--text);
}

.q-text,
.speak-prompt {
  font-size: 16px;
  font-weight: 700;
}

.speak-zh {
  font-size: 13.5px;
  color: var(--text-light);
  background: var(--surface-variant);
  border-radius: 10px;
  padding: 8px 10px;
}

.opts-col,
.fallback-col,
.res-actions {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.opt-btn {
  border: 1.5px solid var(--border);
  background: var(--surface);
  border-radius: 12px;
  padding: 12px;
  text-align: left;
  font-size: 14.5px;
  cursor: pointer;
}

.text-input {
  width: 100%;
  box-sizing: border-box;
  border: 1.5px solid var(--border);
  border-radius: 10px;
  padding: 10px;
  font-family: inherit;
  font-size: 14px;
}

.rec-btn,
.primary-btn {
  width: 100%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border: none;
  background: var(--green);
  color: #fff;
  border-radius: 12px;
  padding: 13px;
  font-size: 15px;
  font-weight: 700;
  cursor: pointer;
}

.rec-btn.recording {
  background: var(--red);
}

.rec-btn:disabled,
.primary-btn:disabled {
  opacity: 0.55;
  cursor: default;
}

.secondary-btn {
  border: 1px solid var(--border);
  background: var(--surface);
  color: var(--text);
  border-radius: 12px;
  padding: 11px;
  font-weight: 600;
  cursor: pointer;
}

.text-toggle {
  border: none;
  background: transparent;
  color: var(--text-light);
  font-size: 12px;
  text-decoration: underline;
  cursor: pointer;
}

.result-card {
  text-align: center;
}

.res-icon-wrap {
  width: 56px;
  height: 56px;
  border-radius: 16px;
  background: var(--green-bg);
  color: #2f7d00;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 28px;
  margin: 0 auto;
}

.res-abilities {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}

.res-box {
  background: var(--green-bg);
  border-radius: 12px;
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.err-msg {
  margin: 0;
  font-size: 12.5px;
  color: var(--red);
}

.audio-cue {
  margin: 0;
  font-size: 13px;
  color: var(--text-light);
  line-height: 1.45;
}

.accent-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.accent-chip {
  min-width: 32px;
  height: 30px;
  border: 1px solid var(--border);
  background: var(--surface-variant);
  color: var(--text);
  border-radius: 8px;
  font-size: 14px;
  font-weight: 700;
  cursor: pointer;
}

.accent-chip:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.last-voice-pill {
  margin: 0;
  padding: 8px 12px;
  border-radius: 10px;
  background: var(--blue-bg);
  color: #0b6fa4;
  font-size: 12.5px;
  font-weight: 600;
}

.res-note {
  font-size: 11px;
  color: var(--text-light);
  line-height: 1.35;
}

.modal-backdrop {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.45);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 60;
  padding: 16px;
}

.confirm-card {
  background: var(--surface);
  border-radius: var(--radius-md);
  width: 100%;
  max-width: 360px;
  padding: 18px;
  box-shadow: var(--elevation-3);
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.confirm-card h3 {
  margin: 0;
  font-size: 16px;
}

.confirm-card p {
  margin: 0;
  font-size: 13.5px;
  color: var(--text-light);
}

.confirm-actions {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
  margin-top: 4px;
}

.danger-btn {
  border: none;
  background: var(--red);
  color: #fff;
  border-radius: 12px;
  padding: 11px;
  font-weight: 700;
  cursor: pointer;
}
</style>
