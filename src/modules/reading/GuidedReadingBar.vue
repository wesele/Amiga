<template>
  <section
    v-if="active"
    class="guided-bar"
    :class="[`is-${phase}`, { 'is-tv': isTvLayoutMode }]"
    aria-live="polite"
  >
    <div v-if="settingsOpen" class="guided-settings-panel">
      <div class="guided-setting-row">
        <span class="guided-setting-label">{{ t("reading.guidedPaceLabel") }}</span>
        <div class="guided-chips">
          <button
            v-for="mode in paceOptions"
            :key="mode"
            type="button"
            class="guided-chip"
            :class="{ active: settings.paceMode === mode }"
            @click="$emit('update-settings', { paceMode: mode })"
          >
            {{ t(`reading.guidedPace_${mode}`) }}
          </button>
        </div>
      </div>
      <div class="guided-setting-row">
        <span class="guided-setting-label">{{ t("reading.guidedPauseSecLabel") }}</span>
        <div class="guided-chips">
          <button
            v-for="sec in pauseOptions"
            :key="sec"
            type="button"
            class="guided-chip"
            :class="{ active: settings.pauseSeconds === sec }"
            @click="$emit('update-settings', { pauseSeconds: sec })"
          >
            {{ t("reading.guidedSecondsUnit", { n: sec }) }}
          </button>
        </div>
      </div>
    </div>

    <div class="guided-status-row">
      <span class="guided-dot" :class="{ 'is-pulsing': isPulsing }" aria-hidden="true" />
      <div class="guided-status-text-wrap">
        <div class="guided-status-main">
          <span class="guided-status-label">{{ statusLabel }}</span>
          <span v-if="phase === 'pausing'" class="guided-countdown-pill">
            {{ pauseRemainingSec }}s
          </span>
        </div>
        <div v-if="subStatusText" class="guided-status-sub">
          {{ subStatusText }}
        </div>
      </div>
      <span v-if="totalGroups > 0" class="guided-progress-pill">
        {{ currentGroupIndex + 1 }}/{{ totalGroups }}
      </span>
    </div>

    <div class="guided-actions-row">
      <button
        type="button"
        class="guided-action-btn"
        :disabled="phase === 'connecting'"
        @click="$emit('replay')"
      >
        {{ t("reading.guidedReplay") }}
      </button>
      <button
        v-if="phase === 'error'"
        type="button"
        class="guided-action-btn is-primary"
        @click="$emit('retry')"
      >
        {{ t("reading.guidedRetry") }}
      </button>
      <button
        v-else-if="phase !== 'completed'"
        type="button"
        class="guided-action-btn is-primary"
        :disabled="phase === 'connecting' || phase === 'playing'"
        @click="$emit('continue')"
      >
        {{ t("reading.guidedContinue") }}
      </button>
      <button
        type="button"
        class="guided-action-btn"
        :class="{ 'is-active': settingsOpen }"
        @click="$emit('toggle-settings')"
      >
        {{ t("reading.guidedSettings") }}
      </button>
      <button
        type="button"
        class="guided-action-btn is-danger"
        @click="$emit('exit')"
      >
        {{ t("reading.guidedExit") }}
      </button>
    </div>
  </section>
</template>

<script setup>
import { computed } from "vue";
import { useI18n } from "@/shared/i18n";
import { isTvLayoutMode } from "@/shared/appMode.js";
import {
  GUIDED_PACE_OPTIONS,
  PAUSE_SECONDS_OPTIONS,
} from "./guidedReadingSegments.js";

const props = defineProps({
  active: Boolean,
  phase: { type: String, default: "idle" },
  settings: { type: Object, required: true },
  settingsOpen: Boolean,
  currentGroupIndex: { type: Number, default: 0 },
  totalGroups: { type: Number, default: 0 },
  pauseRemainingSec: { type: Number, default: 0 },
  errorMessage: { type: String, default: "" },
  statusNotice: { type: String, default: "" },
  micError: { type: String, default: "" },
  lastTeacherCaption: { type: String, default: "" },
});

defineEmits(["replay", "continue", "retry", "exit", "toggle-settings", "update-settings"]);

const { t } = useI18n();
const paceOptions = GUIDED_PACE_OPTIONS;
const pauseOptions = PAUSE_SECONDS_OPTIONS;

const isPulsing = computed(() =>
  ["connecting", "playing", "pausing", "listening", "answering", "awaiting_continue"].includes(
    props.phase,
  ),
);

const statusLabel = computed(() => {
  switch (props.phase) {
    case "connecting":
      return t("reading.guidedConnecting");
    case "playing":
      return t("reading.guidedPlaying", {
        current: props.currentGroupIndex + 1,
        total: props.totalGroups,
      });
    case "pausing":
      return t("reading.guidedPausing");
    case "listening":
      return t("reading.guidedListening");
    case "answering":
      return t("reading.guidedAnswering");
    case "awaiting_continue":
      return t("reading.guidedAwaitingContinue");
    case "paused":
      return t("reading.guidedPaused");
    case "completed":
      return t("reading.guidedCompleted");
    case "error":
      return props.errorMessage || "Gemini Live error";
    default:
      return "";
  }
});

const subStatusText = computed(() => {
  if (props.phase === "error") return "";
  if (props.micError) return props.micError;
  if (props.statusNotice) return props.statusNotice;
  if (
    props.lastTeacherCaption &&
    ["answering", "awaiting_continue"].includes(props.phase)
  ) {
    return props.lastTeacherCaption;
  }
  return "";
});
</script>

<style scoped>
.guided-bar {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 14px;
  background: var(--surface-variant, #f5f7fa);
  border-top: 1px solid var(--border);
  box-shadow: 0 -4px 14px rgba(15, 23, 42, 0.06);
}

.guided-settings-panel {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 8px 10px;
  border-radius: var(--radius-md, 10px);
  background: var(--surface, #fff);
  border: 1px solid var(--border);
}

.guided-setting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}

.guided-setting-label {
  font-size: 12px;
  font-weight: 700;
  color: var(--text-light);
}

.guided-chips {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}

.guided-chip {
  padding: 4px 9px;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}

.guided-chip.active {
  border-color: var(--green, #10b981);
  background: rgba(16, 185, 129, 0.14);
  color: #047857;
}

.guided-status-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.guided-dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  flex-shrink: 0;
  background: #94a3b8;
}

.guided-bar.is-playing .guided-dot {
  background: #10b981;
}

.guided-bar.is-pausing .guided-dot,
.guided-bar.is-listening .guided-dot,
.guided-bar.is-awaiting_continue .guided-dot {
  background: #0ea5e9;
}

.guided-bar.is-answering .guided-dot {
  background: #7c3aed;
}

.guided-bar.is-error .guided-dot {
  background: #ef4444;
}

.guided-dot.is-pulsing {
  animation: guidedPulse 1.4s ease-in-out infinite;
}

@keyframes guidedPulse {
  0%,
  100% {
    transform: scale(1);
    opacity: 1;
  }
  50% {
    transform: scale(1.3);
    opacity: 0.6;
  }
}

.guided-status-text-wrap {
  flex: 1;
  min-width: 0;
}

.guided-status-main {
  display: flex;
  align-items: center;
  gap: 8px;
}

.guided-status-label {
  font-size: 13px;
  font-weight: 700;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.guided-countdown-pill {
  flex-shrink: 0;
  padding: 1px 7px;
  border-radius: 999px;
  background: rgba(14, 165, 233, 0.16);
  color: #0284c7;
  font-size: 12px;
  font-weight: 800;
  font-variant-numeric: tabular-nums;
}

.guided-status-sub {
  margin-top: 2px;
  font-size: 12px;
  color: var(--text-light);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.guided-progress-pill {
  flex-shrink: 0;
  font-size: 11px;
  font-weight: 700;
  color: var(--text-light);
  background: var(--surface, #fff);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 2px 8px;
  font-variant-numeric: tabular-nums;
}

.guided-actions-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.guided-action-btn {
  flex: 1;
  padding: 7px 10px;
  border-radius: var(--radius-md, 10px);
  border: 1px solid var(--border);
  background: var(--surface, #fff);
  color: var(--text);
  font-family: inherit;
  font-size: 12px;
  font-weight: 700;
  cursor: pointer;
  white-space: nowrap;
}

.guided-action-btn:disabled {
  opacity: 0.45;
  cursor: default;
}

.guided-action-btn.is-primary {
  border-color: var(--green, #10b981);
  background: var(--green, #10b981);
  color: #fff;
}

.guided-action-btn.is-active {
  border-color: var(--blue, #1cb0f6);
  color: var(--blue, #1cb0f6);
}

.guided-action-btn.is-danger {
  color: #dc2626;
  border-color: rgba(220, 38, 38, 0.3);
}
</style>
