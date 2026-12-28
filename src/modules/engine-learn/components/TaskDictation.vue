<template>
  <div class="task-card">
    <div class="task-head">
      <span class="task-kind-label">
        <EngineIcon name="edit" />
        <span>{{ t("engine.taskDictation") }}</span>
      </span>
      <div class="mode-switch">
        <button
          type="button"
          class="mode-btn"
          :class="{ active: inputMode === 'tiles' }"
          :disabled="checked"
          @click="inputMode = 'tiles'"
        >
          {{ t("engine.tileMode") }}
        </button>
        <button
          type="button"
          class="mode-btn"
          :class="{ active: inputMode === 'typing' }"
          :disabled="checked"
          @click="inputMode = 'typing'"
        >
          {{ t("engine.typeMode") }}
        </button>
      </div>
    </div>

    <div v-if="!silentMode" class="player-box">
      <button type="button" class="play-main" @click="playSentence(1.0)">
        <EngineIcon name="volume" />
        <span>{{ t("engine.playSentence") }}</span>
      </button>
      <button type="button" class="play-slow" @click="playSentence(0.72)">
        <EngineIcon name="speed" />
        <span>0.72x</span>
      </button>
    </div>

    <div v-if="silentMode" class="silent-hint">
      {{ content.translation_zh }}
    </div>

    <!-- Word tile assembly mode -->
    <div v-if="inputMode === 'tiles'" class="tiles-area">
      <div class="assembled-box">
        <span v-if="pickedTiles.length === 0" class="placeholder">
          {{ t("engine.tapTilesHint") }}
        </span>
        <button
          v-for="(item, idx) in pickedTiles"
          :key="`p-${idx}`"
          type="button"
          class="tile-chip picked"
          :disabled="checked"
          @click="removePickedTile(idx)"
        >
          {{ item.word }}
        </button>
      </div>

      <div class="pool-box">
        <button
          v-for="(item, idx) in poolTiles"
          :key="`pool-${idx}`"
          type="button"
          class="tile-chip"
          :class="{ used: item.used }"
          :disabled="checked || item.used"
          @click="pickTile(idx)"
        >
          {{ item.word }}
        </button>
      </div>
    </div>

    <!-- Direct keyboard typing mode -->
    <div v-else class="typing-area">
      <textarea
        v-model="typedText"
        rows="2"
        class="dictation-input"
        :disabled="checked"
        :placeholder="t('engine.typeSpanishHint')"
      />
      <div class="accent-bar" aria-label="Spanish accents">
        <button
          v-for="ch in SPANISH_ACCENTS"
          :key="ch"
          type="button"
          class="accent-chip"
          :disabled="checked"
          @click="typedText += ch"
        >
          {{ ch }}
        </button>
      </div>
    </div>

    <button
      v-if="!checked"
      type="button"
      class="check-btn"
      :disabled="!canSubmit"
      @click="checkAnswer"
    >
      {{ t("engine.checkAnswer") }}
    </button>

    <div v-if="checked" class="result-panel">
      <div class="result-badge" :class="result.exactMatch ? 'ok' : result.accentOnlyDiff ? 'warn' : 'bad'">
        {{
          result.exactMatch
            ? t("engine.correct")
            : result.accentOnlyDiff
              ? t("engine.accentAlmost")
              : t("engine.incorrect")
        }}
      </div>
      <div class="target-sentence">{{ content.sentence_es }}</div>
      <div class="target-zh">{{ content.translation_zh }}</div>
      <p v-if="content.focus_zh" class="focus-tip">
        <EngineIcon name="bulb" />
        <span>{{ content.focus_zh }}</span>
      </p>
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
import { gradeDictationInput } from "../engineFormat.js";

const props = defineProps({
  content: { type: Object, required: true },
  targetItemIds: { type: Array, default: () => [] },
  silentMode: { type: Boolean, default: false },
});

const emit = defineEmits(["complete"]);
const { t } = useI18n();

const inputMode = ref("tiles");
const typedText = ref("");
const SPANISH_ACCENTS = ["á", "é", "í", "ó", "ú", "ü", "ñ", "¿", "¡"];
const checked = ref(false);
const result = ref({ score: 0, exactMatch: false, accentOnlyDiff: false });

function makeShuffledPool() {
  const raw = Array.isArray(props.content?.word_tiles) && props.content.word_tiles.length > 0
    ? props.content.word_tiles
    : String(props.content?.sentence_es || "")
        .replace(/[¿?¡!.,;:]/g, "")
        .split(/\s+/)
        .filter(Boolean);
  const items = raw.map((word, idx) => ({ word, idx, used: false }));
  return items.sort((a, b) => {
    const ka = (a.word.charCodeAt(0) * 31 + a.idx * 17) % 97;
    const kb = (b.word.charCodeAt(0) * 31 + b.idx * 17) % 97;
    return ka - kb;
  });
}

const poolTiles = ref(makeShuffledPool());
const pickedTiles = ref([]);

const currentInput = computed(() =>
  inputMode.value === "tiles"
    ? pickedTiles.value.map((x) => x.word).join(" ")
    : typedText.value,
);

const canSubmit = computed(() => currentInput.value.trim().length > 0);

function playSentence(rate = 1.0) {
  if (props.silentMode || !props.content?.sentence_es) return;
  speakText(props.content.sentence_es, "es", { rate });
}

function pickTile(poolIdx) {
  const item = poolTiles.value[poolIdx];
  if (!item || item.used) return;
  item.used = true;
  pickedTiles.value.push({ word: item.word, poolIdx });
}

function removePickedTile(pickedIdx) {
  const removed = pickedTiles.value.splice(pickedIdx, 1)[0];
  if (removed && poolTiles.value[removed.poolIdx]) {
    poolTiles.value[removed.poolIdx].used = false;
  }
}

function checkAnswer() {
  result.value = gradeDictationInput(currentInput.value, props.content?.sentence_es || "");
  checked.value = true;
}

function finish() {
  const score = result.value.score;
  const grade = score >= 0.9 ? 4 : score >= 0.75 ? 3 : score >= 0.5 ? 2 : 1;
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
    playSentence(1.0);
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

.task-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
}

.task-kind-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  font-weight: 700;
  color: var(--text-light);
}

.mode-switch {
  display: inline-flex;
  background: var(--surface-variant);
  border-radius: 8px;
  padding: 2px;
}

.mode-btn {
  border: none;
  background: transparent;
  padding: 4px 10px;
  border-radius: 6px;
  font-size: 12px;
  font-weight: 700;
  color: var(--text-light);
  cursor: pointer;
}

.mode-btn.active {
  background: var(--surface);
  color: var(--text);
}

.mode-btn:disabled {
  opacity: 0.55;
  cursor: default;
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

.silent-hint {
  background: var(--surface-variant);
  padding: 10px 12px;
  border-radius: 10px;
  font-size: 14px;
  font-weight: 600;
}

.assembled-box {
  min-height: 54px;
  border: 1.5px dashed var(--outline-variant);
  border-radius: 12px;
  padding: 8px;
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  align-items: center;
}

.placeholder {
  font-size: 13px;
  color: var(--text-light);
}

.pool-box {
  margin-top: 10px;
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.tile-chip {
  border: 1px solid var(--border);
  background: var(--surface);
  border-radius: 10px;
  padding: 7px 11px;
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
  cursor: pointer;
}

.tile-chip.picked {
  background: var(--blue-bg);
  border-color: var(--blue);
  color: #0b6fa4;
}

.tile-chip.used {
  background: var(--surface-variant);
  border-style: dashed;
  border-color: var(--border);
  color: transparent;
  user-select: none;
  cursor: default;
}

.tile-chip:disabled:not(.used) {
  opacity: 0.65;
  cursor: default;
}

.dictation-input {
  width: 100%;
  box-sizing: border-box;
  border: 1.5px solid var(--border);
  border-radius: 12px;
  padding: 10px 12px;
  font-size: 15px;
  font-family: inherit;
  resize: none;
}

.check-btn,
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

.check-btn:disabled {
  opacity: 0.5;
  cursor: default;
}

.result-panel {
  border-top: 1px solid var(--border);
  padding-top: 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.result-badge {
  font-size: 13px;
  font-weight: 800;
}

.result-badge.ok {
  color: #2f7d00;
}

.result-badge.warn {
  color: var(--orange-hover);
}

.result-badge.bad {
  color: #b91c1c;
}

.target-sentence {
  font-size: 16px;
  font-weight: 700;
}

.target-zh {
  font-size: 13.5px;
  color: var(--text-light);
}

.focus-tip {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  margin: 2px 0 6px;
  font-size: 12.5px;
  color: var(--text-light);
}

.accent-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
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
</style>
