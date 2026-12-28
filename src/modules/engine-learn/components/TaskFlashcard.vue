<template>
  <div class="task-card">
    <div class="card-counter">
      {{ t("engine.cardProgress", { cur: cardIdx + 1, total: cards.length }) }}
    </div>

    <div v-if="currentCard" class="flash-body">
      <div class="prompt-area">
        <template v-if="mode === 'listen_to_meaning'">
          <div v-if="silentMode || revealed" class="word-es" data-testid="flashcard-word-es">
            {{ currentCard.word_es }}
          </div>
          <p v-else class="recall-tip" data-testid="flashcard-listen-first-hint">
            {{ t("engine.listenFirstWordHint") }}
          </p>
          <div v-if="!silentMode" class="audio-row">
            <button type="button" class="audio-btn" @click="playWord(1.0)">
              <EngineIcon name="volume" />
              <span>{{ t("engine.playAudio") }}</span>
            </button>
            <button type="button" class="audio-btn secondary" @click="playWord(0.75)">
              <EngineIcon name="speed" />
              <span>0.75x</span>
            </button>
          </div>
        </template>
        <template v-else>
          <div class="meaning-prompt">{{ currentCard.translation_zh }}</div>
          <p class="recall-tip">{{ t("engine.recallSpanishTip") }}</p>
        </template>
      </div>

      <!-- Mode A: 4-option recognition when options_zh exist and not yet answered -->
      <div v-if="mode === 'listen_to_meaning' && hasOptions && !revealed" class="options-grid">
        <button
          v-for="(opt, idx) in currentCard.options_zh"
          :key="idx"
          type="button"
          class="opt-btn"
          :class="{ selected: pickedIdx === idx }"
          @click="chooseOption(idx)"
        >
          {{ opt }}
        </button>
      </div>

      <!-- Mode B: Flip to reveal for meaning_to_speak or fallback -->
      <div v-else-if="!revealed" class="reveal-wrap">
        <button type="button" class="reveal-btn" @click="revealCard">
          {{ t("engine.showAnswer") }}
        </button>
      </div>

      <!-- Feedback + FSRS grade selection -->
      <div v-if="revealed" class="answer-panel">
        <div v-if="pickedCorrect !== null" class="feedback-badge" :class="pickedCorrect ? 'ok' : 'bad'">
          {{ pickedCorrect ? t("engine.correct") : t("engine.incorrect") }}
        </div>

        <div class="answer-main">
          <div class="ans-word">{{ currentCard.word_es }}</div>
          <div class="ans-zh">{{ currentCard.translation_zh }}</div>
          <div v-if="!silentMode && mode !== 'listen_to_meaning'" class="audio-row">
            <button type="button" class="audio-btn" @click="playWord(1.0)">
              <EngineIcon name="volume" />
              <span>{{ t("engine.playAudio") }}</span>
            </button>
          </div>
          <div v-if="currentCard.example_es" class="example-box">
            <div class="ex-es">{{ currentCard.example_es }}</div>
            <div class="ex-zh">{{ currentCard.example_zh }}</div>
          </div>
        </div>

        <div class="grade-row">
          <button type="button" class="grade-btn g1" @click="submitCardGrade(1)">
            {{ t("engine.gradeAgain") }}
          </button>
          <button
            type="button"
            class="grade-btn g2"
            :disabled="pickedCorrect === false"
            @click="submitCardGrade(2)"
          >
            {{ t("engine.gradeHard") }}
          </button>
          <button
            type="button"
            class="grade-btn g3"
            :disabled="pickedCorrect === false"
            @click="submitCardGrade(3)"
          >
            {{ t("engine.gradeGood") }}
          </button>
          <button
            type="button"
            class="grade-btn g4"
            :disabled="pickedCorrect === false"
            @click="submitCardGrade(4)"
          >
            {{ t("engine.gradeEasy") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "@/shared/i18n";
import { speakText, stopSpeech } from "@/shared/speechTts.js";
import EngineIcon from "./EngineIcon.vue";

const props = defineProps({
  content: { type: Object, required: true },
  silentMode: { type: Boolean, default: false },
});

const emit = defineEmits(["complete"]);
const { t } = useI18n();

const cardIdx = ref(0);
const revealed = ref(false);
const pickedIdx = ref(null);
const pickedCorrect = ref(null);
const outcomes = ref([]);

const mode = computed(() => props.content?.mode || "listen_to_meaning");
const cards = computed(() => props.content?.cards || []);
const currentCard = computed(() => cards.value[cardIdx.value] || null);
const hasOptions = computed(
  () => Array.isArray(currentCard.value?.options_zh) && currentCard.value.options_zh.length >= 2,
);

function playWord(rate = 1.0) {
  if (props.silentMode || !currentCard.value?.word_es) return;
  speakText(currentCard.value.word_es, "es", { rate });
}

function chooseOption(idx) {
  if (revealed.value) return;
  pickedIdx.value = idx;
  pickedCorrect.value = idx === currentCard.value.answer_idx;
  revealed.value = true;
}

function revealCard() {
  revealed.value = true;
  if (!props.silentMode && mode.value !== "listen_to_meaning") {
    playWord(1.0);
  }
}

function submitCardGrade(grade) {
  const effectiveGrade = pickedCorrect.value === false ? 1 : grade;
  const scoreMap = { 1: 0.2, 2: 0.6, 3: 0.85, 4: 1.0 };
  outcomes.value.push({
    item_id: currentCard.value.item_id,
    grade: effectiveGrade,
    score: scoreMap[effectiveGrade] ?? 0.8,
  });

  if (cardIdx.value + 1 < cards.value.length) {
    cardIdx.value += 1;
    revealed.value = false;
    pickedIdx.value = null;
    pickedCorrect.value = null;
  } else {
    const avg =
      outcomes.value.reduce((acc, o) => acc + (o.score ?? 0.8), 0) /
      Math.max(1, outcomes.value.length);
    emit("complete", {
      score: Number(avg.toFixed(2)),
      itemOutcomes: outcomes.value,
    });
  }
}

watch(
  () => currentCard.value?.item_id,
  () => {
    if (!props.silentMode && mode.value === "listen_to_meaning") {
      playWord(1.0);
    }
  },
);

onMounted(() => {
  if (!props.silentMode && mode.value === "listen_to_meaning") {
    playWord(1.0);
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

.card-counter {
  font-size: 12px;
  font-weight: 700;
  color: var(--text-light);
}

.prompt-area {
  text-align: center;
  padding: 10px 0 14px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
}

.word-es {
  font-size: 30px;
  font-weight: 800;
  color: var(--text);
}

.meaning-prompt {
  font-size: 24px;
  font-weight: 800;
  color: var(--text);
}

.recall-tip {
  margin: 0;
  font-size: 13px;
  color: var(--text-light);
}

.audio-row {
  display: flex;
  gap: 8px;
  justify-content: center;
}

.audio-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  border: 1px solid var(--blue);
  background: var(--blue-bg);
  color: #0b6fa4;
  border-radius: 999px;
  padding: 6px 14px;
  font-size: 13px;
  font-weight: 700;
  cursor: pointer;
}

.audio-btn.secondary {
  border-color: var(--border);
  background: var(--surface-variant);
  color: var(--text);
}

.options-grid {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.opt-btn {
  border: 1.5px solid var(--border);
  background: var(--surface);
  border-radius: 12px;
  padding: 12px 14px;
  text-align: left;
  font-size: 15px;
  font-weight: 600;
  color: var(--text);
  cursor: pointer;
  transition: border-color var(--transition), background var(--transition);
}

.opt-btn:hover {
  border-color: var(--blue);
}

.reveal-wrap {
  display: flex;
  justify-content: center;
}

.reveal-btn {
  width: 100%;
  border: none;
  background: var(--blue);
  color: #fff;
  border-radius: 12px;
  padding: 13px;
  font-size: 15px;
  font-weight: 700;
  cursor: pointer;
}

.answer-panel {
  border-top: 1px solid var(--border);
  padding-top: 12px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.feedback-badge {
  align-self: flex-start;
  font-size: 12px;
  font-weight: 800;
  padding: 4px 10px;
  border-radius: 999px;
}

.feedback-badge.ok {
  background: var(--green-bg);
  color: #2f7d00;
}

.feedback-badge.bad {
  background: var(--red-bg);
  color: #b91c1c;
}

.answer-main {
  text-align: center;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.ans-word {
  font-size: 22px;
  font-weight: 800;
}

.ans-zh {
  font-size: 16px;
  color: var(--text-light);
  font-weight: 600;
}

.example-box {
  background: var(--surface-variant);
  border-radius: 10px;
  padding: 10px 12px;
  margin-top: 4px;
  text-align: left;
}

.ex-es {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
}

.ex-zh {
  font-size: 12.5px;
  color: var(--text-light);
  margin-top: 2px;
}

.grade-row {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 6px;
}

.grade-btn {
  border: none;
  border-radius: 10px;
  padding: 10px 4px;
  font-size: 12.5px;
  font-weight: 700;
  cursor: pointer;
}

.grade-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.g1 {
  background: var(--red-bg);
  color: #b91c1c;
}

.g2 {
  background: var(--orange-bg);
  color: #8a4b00;
}

.g3 {
  background: var(--green-bg);
  color: #2f7d00;
}

.g4 {
  background: var(--blue-bg);
  color: #0b6fa4;
}
</style>
