<template>
  <div class="task-card">
    <div class="task-kind-label">
      <EngineIcon name="headphones" />
      <span>{{ t("engine.taskListening") }}</span>
    </div>

    <div v-if="!silentMode" class="player-box">
      <button type="button" class="play-main" @click="togglePlay">
        <EngineIcon :name="speaking ? 'stop' : 'volume'" />
        <span>{{ speaking ? t("engine.stopAudio") : t("engine.playListening") }}</span>
      </button>
      <button type="button" class="play-slow" @click="playScript(0.75)">
        <EngineIcon name="speed" />
        <span>0.75x</span>
      </button>
    </div>

    <div v-if="silentMode || answered" class="script-box">
      <div class="script-title">{{ t("engine.transcript") }}</div>
      <p class="script-text">{{ content.audio_script_es }}</p>
    </div>

    <div class="question-text">{{ content.question_zh }}</div>

    <div class="options-list">
      <button
        v-for="(opt, idx) in content.options_zh"
        :key="idx"
        type="button"
        class="opt-item"
        :class="optionClass(idx)"
        :disabled="answered"
        @click="choose(idx)"
      >
        <span class="opt-letter">{{ ["A", "B", "C", "D"][idx] }}</span>
        <span>{{ opt }}</span>
      </button>
    </div>

    <div v-if="answered" class="explain-box">
      <div class="explain-status" :class="isCorrect ? 'ok' : 'bad'">
        {{ isCorrect ? t("engine.correct") : t("engine.incorrect") }}
      </div>
      <p v-if="content.explanation_zh" class="explain-text">{{ content.explanation_zh }}</p>
      <button type="button" class="next-btn" @click="finish">
        {{ t("engine.continue") }}
      </button>
    </div>
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useI18n } from "@/shared/i18n";
import { speakText, stopSpeech } from "@/shared/speechTts.js";
import EngineIcon from "./EngineIcon.vue";

const props = defineProps({
  content: { type: Object, required: true },
  targetItemIds: { type: Array, default: () => [] },
  silentMode: { type: Boolean, default: false },
});

const emit = defineEmits(["complete"]);
const { t } = useI18n();

const selectedIdx = ref(null);
const answered = ref(false);
const speaking = ref(false);

const isCorrect = computed(() => selectedIdx.value === props.content?.answer_idx);

function playScript(rate = 1.0) {
  if (props.silentMode || !props.content?.audio_script_es) return;
  speaking.value = true;
  speakText(props.content.audio_script_es, "es", {
    rate,
    onEnd: () => {
      speaking.value = false;
    },
    onError: () => {
      speaking.value = false;
    },
  });
}

function togglePlay() {
  if (speaking.value) {
    stopSpeech();
    speaking.value = false;
    return;
  }
  playScript(1.0);
}

function choose(idx) {
  if (answered.value) return;
  selectedIdx.value = idx;
  answered.value = true;
}

function optionClass(idx) {
  if (!answered.value) return {};
  if (idx === props.content.answer_idx) return { correct: true };
  if (idx === selectedIdx.value) return { wrong: true };
  return { muted: true };
}

function finish() {
  const score = isCorrect.value ? 1.0 : 0.0;
  const grade = isCorrect.value ? 3 : 1;
  emit("complete", {
    score,
    itemOutcomes: props.targetItemIds.map((id) => ({
      item_id: id,
      grade,
      score,
    })),
  });
}

onMounted(() => {
  if (!props.silentMode) {
    playScript(1.0);
  }
});

onBeforeUnmount(() => {
  stopSpeech();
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

.player-box {
  display: flex;
  gap: 8px;
}

.play-main {
  flex: 1;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border: none;
  background: var(--blue);
  color: #fff;
  border-radius: 12px;
  padding: 12px;
  font-size: 15px;
  font-weight: 700;
  cursor: pointer;
}

.play-slow {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border: 1px solid var(--border);
  background: var(--surface-variant);
  color: var(--text);
  border-radius: 12px;
  padding: 0 14px;
  font-size: 13px;
  font-weight: 700;
  cursor: pointer;
}

.script-box {
  background: var(--surface-variant);
  border-radius: 10px;
  padding: 10px 12px;
}

.script-title {
  font-size: 11.5px;
  font-weight: 700;
  color: var(--text-light);
  margin-bottom: 4px;
}

.script-text {
  margin: 0;
  font-size: 14px;
  line-height: 1.5;
  white-space: pre-line;
}

.question-text {
  font-size: 16px;
  font-weight: 700;
  color: var(--text);
}

.options-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.opt-item {
  display: flex;
  align-items: center;
  gap: 10px;
  border: 1.5px solid var(--border);
  background: var(--surface);
  border-radius: 12px;
  padding: 11px 12px;
  text-align: left;
  font-size: 14.5px;
  color: var(--text);
  cursor: pointer;
}

.opt-item.correct {
  border-color: var(--green);
  background: var(--green-bg);
}

.opt-item.wrong {
  border-color: var(--red);
  background: var(--red-bg);
}

.opt-item.muted {
  opacity: 0.6;
}

.opt-letter {
  width: 24px;
  height: 24px;
  border-radius: 6px;
  background: var(--surface-variant);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-weight: 800;
  font-size: 12px;
  flex-shrink: 0;
}

.explain-box {
  border-top: 1px solid var(--border);
  padding-top: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.explain-status {
  font-size: 13px;
  font-weight: 800;
}

.explain-status.ok {
  color: #2f7d00;
}

.explain-status.bad {
  color: #b91c1c;
}

.explain-text {
  margin: 0;
  font-size: 13.5px;
  color: var(--text-light);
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
