<template>
  <div class="session-page" :class="{ 'tv-content-pane': isTvLayoutMode }">
    <header class="session-header">
      <button type="button" class="exit-btn" data-testid="btn-exit-session" @click="exitSession">
        <EngineIcon name="arrowLeft" />
        <span>{{ t("engine.exit") }}</span>
      </button>

      <div class="progress-wrap">
        <div class="progress-segments" aria-hidden="true">
          <span
            v-for="idx in ROUND_TARGET"
            :key="idx"
            class="prog-seg"
            :class="{
              done: idx <= completedCount,
              active: !roundDone && idx === completedCount + 1,
            }"
          />
        </div>
        <span class="progress-label">
          {{
            roundDone
              ? `${ROUND_TARGET}/${ROUND_TARGET}`
              : t("engine.taskStep", { cur: Math.min(ROUND_TARGET, completedCount + 1), total: ROUND_TARGET })
          }}
        </span>
      </div>

      <button
        v-if="!roundDone && currentTask"
        type="button"
        class="skip-btn"
        data-testid="btn-skip-task"
        :disabled="loadingTask || submitting"
        @click="skipCurrentTask"
      >
        {{ t("engine.skip") }}
      </button>
    </header>

    <!-- Round Complete Summary -->
    <section v-if="roundDone" class="summary-card" data-testid="session-summary">
      <div class="summary-icon-wrap">
        <EngineIcon name="trophy" />
      </div>
      <h2 class="summary-title">{{ t("engine.roundDoneTitle") }}</h2>
      <div class="summary-stats">
        <div class="stat-item">
          <span class="stat-num">{{ completedCount }}</span>
          <span class="stat-lbl">{{ t("engine.tasksDone") }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-num">{{ avgAccuracyPct }}%</span>
          <span class="stat-lbl">{{ t("engine.accuracy") }}</span>
        </div>
        <div class="stat-item">
          <span class="stat-num">{{ saturationDeltaText }}</span>
          <span class="stat-lbl">{{ t("engine.saturationLabel") }}</span>
        </div>
      </div>

      <div v-if="latestAbilities" class="delta-box">
        <div>
          {{ t("engine.listen") }}: <strong>{{ listenDeltaText }}</strong>
        </div>
        <div>
          {{ t("engine.speak") }}: <strong>{{ speakDeltaText }}</strong>
        </div>
      </div>

      <div class="summary-actions">
        <button type="button" class="btn-primary" @click="startAnotherRound">
          {{ t("engine.continueRound") }}
        </button>
        <button type="button" class="btn-secondary" @click="goHome">
          {{ t("engine.backHome") }}
        </button>
      </div>
    </section>

    <!-- Active Micro-task -->
    <template v-else>
      <div v-if="loadingTask" class="loading-box">
        {{ t("engine.preparingTask") }}
      </div>

      <div v-else-if="errorMsg" class="error-box">
        <p>{{ errorMsg }}</p>
        <button type="button" class="btn-primary" @click="loadNextTask">
          {{ t("engine.retry") }}
        </button>
      </div>

      <template v-else-if="currentTask">
        <div class="reason-banner" data-testid="task-reason-banner">
          <div class="reason-top">
            <span class="tag-why">{{ t("engine.whyThisTask") }}</span>
            <span v-if="scheduled.is_probe" class="tag-probe">{{ t("engine.probeTag") }}</span>
            <span v-if="currentTask.generated_by_llm" class="tag-ai">{{ t("engine.aiGeneratedTag") }}</span>
          </div>
          <p class="reason-text">{{ scheduled.reason_text }}</p>
        </div>

        <TaskFlashcard
          v-if="scheduled.task_type === 'flashcard'"
          :key="scheduled.task_id + '-' + taskSeq"
          :content="currentTask.content"
          :silent-mode="silentMode"
          @complete="onTaskComplete"
        />

        <TaskListening
          v-else-if="scheduled.task_type === 'listening_comp'"
          :key="scheduled.task_id + '-' + taskSeq"
          :content="currentTask.content"
          :target-item-ids="scheduled.target_item_ids"
          :silent-mode="silentMode"
          @complete="onTaskComplete"
        />

        <TaskDictation
          v-else-if="scheduled.task_type === 'dictation'"
          :key="scheduled.task_id + '-' + taskSeq"
          :content="currentTask.content"
          :target-item-ids="scheduled.target_item_ids"
          :silent-mode="silentMode"
          @complete="onTaskComplete"
        />

        <TaskShadowing
          v-else-if="scheduled.task_type === 'shadowing'"
          :key="scheduled.task_id + '-' + taskSeq"
          :content="currentTask.content"
          :target-item-ids="scheduled.target_item_ids"
          :cefr-level="scheduled.cefr_level"
          :silent-mode="silentMode"
          @complete="onTaskComplete"
        />

        <TaskSituationalQa
          v-else-if="scheduled.task_type === 'situational_qa'"
          :key="scheduled.task_id + '-' + taskSeq"
          :content="currentTask.content"
          :target-item-ids="scheduled.target_item_ids"
          :cefr-level="scheduled.cefr_level"
          :silent-mode="silentMode"
          @complete="onTaskComplete"
        />
      </template>
    </template>

    <!-- Early Exit Confirmation Modal -->
    <div v-if="confirmExitOpen" class="modal-backdrop" @click.self="confirmExitOpen = false">
      <div class="confirm-card">
        <h3>{{ t("engine.exitConfirmTitle") }}</h3>
        <p>{{ t("engine.exitConfirmSub", { done: completedCount, total: ROUND_TARGET }) }}</p>
        <div class="confirm-actions">
          <button type="button" class="btn-secondary" @click="confirmExitOpen = false">
            {{ t("engine.continuePracticeBtn") }}
          </button>
          <button type="button" class="btn-danger" @click="goHome">
            {{ t("engine.confirmExitBtn") }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from "vue";
import { useRouter } from "vue-router";
import { useI18n } from "@/shared/i18n";
import { useTargetLangStore } from "@/stores/targetLang.js";
import { isTvLayoutMode } from "@/shared/appMode.js";
import { leGetDashboard, leNextTask, leSkipTask, leSubmitTask } from "@/shared/api.js";
import EngineIcon from "./components/EngineIcon.vue";
import TaskFlashcard from "./components/TaskFlashcard.vue";
import TaskListening from "./components/TaskListening.vue";
import TaskDictation from "./components/TaskDictation.vue";
import TaskShadowing from "./components/TaskShadowing.vue";
import TaskSituationalQa from "./components/TaskSituationalQa.vue";
import { formatSkillAbility } from "./engineFormat.js";

const ROUND_TARGET = 5;

const router = useRouter();
const { t } = useI18n();
const targetLangStore = useTargetLangStore();

const sessionId = `sess-${Date.now()}`;
const currentTask = ref(null);
const loadingTask = ref(true);
const submitting = ref(false);
const errorMsg = ref("");
const roundDone = ref(false);
const confirmExitOpen = ref(false);

const recentTaskTypes = ref([]);
const completedCount = ref(0);
const scores = ref([]);
const taskSeq = ref(0);
const taskStartMs = ref(Date.now());

const silentMode = ref(false);
const initialSaturationPct = ref(0);
const finalSaturationPct = ref(0);
const initialAbilities = ref(null);
const latestAbilities = ref(null);

const targetLang = computed(() => targetLangStore.targetLang || "es");
const scheduled = computed(() => currentTask.value?.scheduled || {});

const avgAccuracyPct = computed(() => {
  if (scores.value.length === 0) return 0;
  const avg = scores.value.reduce((a, b) => a + b, 0) / scores.value.length;
  return Math.round(avg * 100);
});

const saturationDeltaText = computed(() => {
  return `${initialSaturationPct.value}% → ${finalSaturationPct.value}%`;
});

function formatAbilityDelta(initSkill, curSkill) {
  const curFmt = formatSkillAbility(curSkill);
  if (!initSkill) return curFmt.label;
  const initFmt = formatSkillAbility(initSkill);
  if (initFmt.label === curFmt.label) return curFmt.label;
  return `${initFmt.label} → ${curFmt.label}`;
}

const listenDeltaText = computed(() =>
  formatAbilityDelta(initialAbilities.value?.listen, latestAbilities.value?.listen),
);
const speakDeltaText = computed(() =>
  formatAbilityDelta(initialAbilities.value?.speak, latestAbilities.value?.speak),
);

async function loadNextTask() {
  loadingTask.value = true;
  errorMsg.value = "";
  try {
    const res = await leNextTask(
      targetLang.value,
      recentTaskTypes.value.slice(-5),
      null,
    );
    if (!res) {
      roundDone.value = true;
      return;
    }
    currentTask.value = res;
    taskSeq.value += 1;
    taskStartMs.value = Date.now();
  } catch (e) {
    errorMsg.value = String(e || t("engine.loadFailed"));
  } finally {
    loadingTask.value = false;
  }
}

async function onTaskComplete({ score, itemOutcomes }) {
  if (submitting.value) return;
  submitting.value = true;
  const elapsedSec = Math.max(
    10,
    Math.min(300, Math.round((Date.now() - taskStartMs.value) / 1000)),
  );
  try {
    latestAbilities.value = await leSubmitTask(targetLang.value, {
      session_id: sessionId,
      task_id: scheduled.value.task_id,
      task_type: scheduled.value.task_type,
      channel: scheduled.value.channel,
      difficulty_b: scheduled.value.difficulty_b,
      duration_sec: elapsedSec,
      score,
      is_probe: Boolean(scheduled.value.is_probe),
      item_outcomes: itemOutcomes || [],
    });
    recentTaskTypes.value.push(scheduled.value.task_type);
    scores.value.push(score);
    completedCount.value += 1;

    if (completedCount.value >= ROUND_TARGET) {
      const dash = await leGetDashboard(targetLang.value, 7, 7, null);
      finalSaturationPct.value = dash?.saturation?.percentage ?? initialSaturationPct.value;
      roundDone.value = true;
    } else {
      await loadNextTask();
    }
  } catch (e) {
    errorMsg.value = String(e || t("engine.submitFailed"));
  } finally {
    submitting.value = false;
  }
}

async function skipCurrentTask() {
  if (!currentTask.value) return;
  try {
    await leSkipTask(
      targetLang.value,
      scheduled.value.task_type,
      scheduled.value.task_id,
    );
    recentTaskTypes.value.push(scheduled.value.task_type);
  } catch (_) {}
  await loadNextTask();
}

function exitSession() {
  if (completedCount.value > 0 && !roundDone.value) {
    confirmExitOpen.value = true;
  } else {
    goHome();
  }
}

function startAnotherRound() {
  completedCount.value = 0;
  scores.value = [];
  roundDone.value = false;
  initialSaturationPct.value = finalSaturationPct.value;
  initialAbilities.value = latestAbilities.value;
  loadNextTask();
}

function goHome() {
  router.replace({ name: "learn" });
}

onMounted(async () => {
  try {
    const dash = await leGetDashboard(targetLang.value, 7, 7, null);
    silentMode.value = Boolean(dash?.silent_mode);
    initialSaturationPct.value = dash?.saturation?.percentage ?? 0;
    finalSaturationPct.value = initialSaturationPct.value;
    initialAbilities.value = dash?.abilities || null;
    latestAbilities.value = dash?.abilities || null;
  } catch (_) {}
  await loadNextTask();
});
</script>

<style scoped>
.session-page {
  padding: 14px 16px 28px;
  max-width: 680px;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.session-header {
  display: flex;
  align-items: center;
  gap: 10px;
}

.exit-btn,
.skip-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border: 1px solid var(--border);
  background: var(--surface);
  color: var(--text);
  border-radius: 10px;
  padding: 6px 10px;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}

.progress-wrap {
  flex: 1;
  display: flex;
  align-items: center;
  gap: 8px;
}

.progress-segments {
  flex: 1;
  display: grid;
  grid-template-columns: repeat(5, 1fr);
  gap: 4px;
}

.prog-seg {
  height: 7px;
  border-radius: 999px;
  background: var(--surface-variant);
  transition: background 0.2s ease;
}

.prog-seg.done {
  background: var(--green);
}

.prog-seg.active {
  background: var(--blue-bg);
  border: 1px solid var(--blue);
}

.progress-label {
  font-size: 12px;
  font-weight: 700;
  color: var(--text-light);
  white-space: nowrap;
}

.reason-banner {
  background: var(--blue-bg);
  border-radius: 10px;
  padding: 7px 11px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.reason-top {
  display: flex;
  gap: 6px;
  align-items: center;
}

.tag-why {
  font-size: 11px;
  font-weight: 800;
  color: #0b6fa4;
}

.tag-probe {
  font-size: 10.5px;
  font-weight: 700;
  padding: 1px 6px;
  border-radius: 6px;
  background: var(--purple-bg);
  color: var(--purple);
}

.tag-ai {
  font-size: 10.5px;
  font-weight: 700;
  padding: 1px 6px;
  border-radius: 6px;
  background: var(--green-bg);
  color: #2f7d00;
}

.reason-text {
  margin: 0;
  font-size: 12.5px;
  color: #104e70;
  font-weight: 600;
  line-height: 1.35;
}

.loading-box,
.error-box,
.summary-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 24px 16px;
  text-align: center;
  box-shadow: var(--elevation-1);
}

.summary-icon-wrap {
  width: 56px;
  height: 56px;
  border-radius: 16px;
  background: var(--green-bg);
  color: #2f7d00;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 28px;
}

.summary-title {
  margin: 10px 0 14px;
  font-size: 20px;
}

.summary-stats {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
  margin-bottom: 14px;
}

.stat-item {
  background: var(--surface-variant);
  border-radius: 10px;
  padding: 10px 6px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.stat-num {
  font-size: 17px;
  font-weight: 800;
}

.stat-lbl {
  font-size: 11.5px;
  color: var(--text-light);
}

.delta-box {
  display: flex;
  justify-content: space-around;
  padding: 10px;
  background: var(--green-bg);
  border-radius: 10px;
  margin-bottom: 16px;
  font-size: 13.5px;
}

.summary-actions {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.btn-primary {
  border: none;
  background: var(--green);
  color: #fff;
  border-radius: 12px;
  padding: 12px;
  font-size: 15px;
  font-weight: 700;
  cursor: pointer;
}

.btn-secondary {
  border: 1px solid var(--border);
  background: var(--surface);
  color: var(--text);
  border-radius: 12px;
  padding: 11px;
  font-size: 14px;
  font-weight: 600;
  cursor: pointer;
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

.btn-danger {
  border: none;
  background: var(--red);
  color: #fff;
  border-radius: 12px;
  padding: 11px;
  font-size: 14px;
  font-weight: 700;
  cursor: pointer;
}
</style>
