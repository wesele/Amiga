<template>
  <div class="settings-page" :class="{ 'tv-content-pane': isTvLayoutMode }">
    <PageHeader :title="t('reading.guidedSettingsTitle')" />

    <section class="settings-section">
      <h3 class="section-header">{{ t("reading.guidedPaceLabel") }}</h3>
      <p class="section-desc">{{ t("reading.guidedPaceDesc") }}</p>
      <div class="settings-card guided-settings-card">
        <div class="guided-setting-chips">
          <button
            v-for="mode in paceOptions"
            :key="mode"
            type="button"
            class="guided-setting-chip"
            :class="{ active: settings.paceMode === mode }"
            @click="update({ paceMode: mode })"
          >
            {{ t(`reading.guidedPace_${mode}`) }}
          </button>
        </div>
        <p class="guided-pace-hint">{{ t(`reading.guidedPaceDesc_${settings.paceMode}`) }}</p>
      </div>
    </section>

    <section class="settings-section">
      <h3 class="section-header">{{ t("reading.guidedPauseSecLabel") }}</h3>
      <p class="section-desc">{{ t("reading.guidedPauseSecDesc") }}</p>
      <div class="settings-card guided-settings-card">
        <div class="guided-setting-chips">
          <button
            v-for="sec in pauseOptions"
            :key="sec"
            type="button"
            class="guided-setting-chip"
            :class="{ active: settings.pauseSeconds === sec }"
            @click="update({ pauseSeconds: sec })"
          >
            {{ t("reading.guidedSecondsUnit", { n: sec }) }}
          </button>
        </div>
      </div>
    </section>
  </div>
</template>

<script setup>
import { ref } from "vue";
import PageHeader from "@/shared/components/PageHeader.vue";
import { useI18n } from "@/shared/i18n";
import { isTvLayoutMode } from "@/shared/appMode.js";
import {
  GUIDED_PACE_OPTIONS,
  PAUSE_SECONDS_OPTIONS,
  loadGuidedSettings,
  saveGuidedSettings,
} from "@/modules/reading/guidedReadingSegments.js";

const { t } = useI18n();
const paceOptions = GUIDED_PACE_OPTIONS;
const pauseOptions = PAUSE_SECONDS_OPTIONS;
const settings = ref(loadGuidedSettings());

function update(patch) {
  settings.value = saveGuidedSettings({ ...settings.value, ...patch });
}
</script>

<style scoped>
.settings-page {
  min-height: 100%;
  background: var(--bg);
  padding-bottom: 24px;
}

.settings-section {
  margin: 14px 0;
}

.section-header {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-light);
  padding: 0 20px;
  margin-bottom: 4px;
}

.section-desc {
  font-size: 12px;
  color: var(--text-lighter);
  padding: 0 20px 8px;
  margin: 0;
}

.settings-card {
  margin: 0 16px;
  border-radius: var(--radius-md);
  overflow: hidden;
  background: var(--surface);
}

.guided-settings-card {
  padding: 14px 16px;
}

.guided-setting-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.guided-setting-chip {
  padding: 7px 14px;
  border-radius: 999px;
  border: 1.5px solid var(--border);
  background: var(--bg);
  color: var(--text);
  font-family: inherit;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: all var(--transition);
}

.guided-setting-chip.active {
  border-color: var(--green);
  background: var(--green-bg);
  color: #047857;
}

.guided-pace-hint {
  margin: 10px 0 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-light);
}
</style>
