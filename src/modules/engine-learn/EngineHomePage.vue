<template>
  <div class="engine-home" :class="{ 'tv-content-pane tv-engine-home': isTvLayoutMode }">
    <header class="engine-header">
      <div class="header-left">
        <h1 class="page-title">{{ t("engine.title") }}</h1>
        <span class="lang-pill">
          <EngineIcon name="globe" />
          <span>{{ langLabel }}</span>
        </span>
      </div>
      <div class="header-actions">
        <button
          v-if="isSupportedLang"
          class="more-btn"
          type="button"
          data-testid="btn-open-placement"
          @click="openPlacement"
        >
          {{ dashboard?.placement_completed ? t("engine.retest") : t("engine.placementNav") }}
        </button>
      </div>
    </header>

    <div
      v-if="isSupportedLang && dashboard && !dashboard.placement_completed"
      class="placement-banner"
      data-testid="placement-banner"
    >
      <div class="pb-text">
        <strong>{{ t("engine.placementBannerTitle") }}</strong>
        <span>{{ t("engine.placementBannerSub") }}</span>
      </div>
      <button type="button" class="pb-btn" @click="openPlacement">
        {{ t("engine.startPlacementShort") }}
      </button>
    </div>

    <div v-if="!isSupportedLang" class="unsupported-card">
      <p class="unsupported-text">{{ t("engine.unsupportedLang") }}</p>
      <button class="primary-cta" type="button" @click="openMoreHub">
        {{ t("engine.goFreePractice") }}
      </button>
    </div>

    <div v-else class="dashboard-layout">
      <div class="dash-primary-col">
        <!-- Listening & Speaking CEFR Level Cards -->
        <section class="ability-grid" aria-label="Ability overview">
          <button
            class="ability-card"
            type="button"
            data-testid="ability-card-listen"
            @click="openBreakdown('listen')"
          >
            <div class="ability-top">
              <span class="ability-title">{{ t("engine.listen") }}</span>
              <span class="ability-cefr">{{ listenFmt.cefr }}</span>
            </div>
            <div class="ability-pct">{{ listenFmt.pct }}%</div>
            <div class="ability-bar-track">
              <div class="ability-bar-fill fill-listen" :style="{ width: listenFmt.pct + '%' }" />
            </div>
            <div class="ability-foot">
              <span class="ability-sub">{{ listenRangeText }}</span>
              <span class="ability-more" aria-hidden="true">
                {{ t("engine.detailsCta") }} <EngineIcon name="chevronRight" />
              </span>
            </div>
          </button>

          <button
            class="ability-card"
            type="button"
            data-testid="ability-card-speak"
            @click="openBreakdown('speak')"
          >
            <div class="ability-top">
              <span class="ability-title">{{ t("engine.speak") }}</span>
              <span class="ability-cefr">{{ speakFmt.cefr }}</span>
            </div>
            <div class="ability-pct">{{ speakFmt.pct }}%</div>
            <div class="ability-bar-track">
              <div class="ability-bar-fill fill-speak" :style="{ width: speakFmt.pct + '%' }" />
            </div>
            <div class="ability-foot">
              <span class="ability-sub">{{ speakRangeText }}</span>
              <span class="ability-more" aria-hidden="true">
                {{ t("engine.detailsCta") }} <EngineIcon name="chevronRight" />
              </span>
            </div>
          </button>
        </section>

        <!-- Scene Flags -->
        <section class="scene-row">
          <button
            type="button"
            class="scene-pill"
            :class="{ active: silentMode }"
            data-testid="toggle-silent-mode"
            @click="toggleSilent"
          >
            <EngineIcon :name="silentMode ? 'volumeOff' : 'volume'" />
            <span>{{ t("engine.silentMode") }}</span>
          </button>
          <button
            type="button"
            class="scene-pill"
            :class="{ active: quietMode }"
            data-testid="toggle-quiet-mode"
            @click="toggleQuiet"
          >
            <EngineIcon :name="quietMode ? 'micOff' : 'mic'" />
            <span>{{ t("engine.quietMode") }}</span>
          </button>
        </section>

        <!-- Primary Start Learning Button + Clean Goal Progress -->
        <section class="cta-section">
          <button
            type="button"
            class="start-cta"
            :class="saturationClass"
            data-testid="btn-start-engine-session"
            :disabled="loading"
            @click="startSession"
          >
            <span class="start-cta-text">{{ saturationButtonLabel }}</span>
          </button>
          <div class="goal-progress-row">
            <div class="goal-track" aria-hidden="true">
              <div
                class="goal-fill"
                :class="saturationClass"
                :style="{ width: Math.min(100, saturationPct) + '%' }"
              />
            </div>
            <span class="goal-pct-lbl">{{ t("engine.todayProgressLabel", { pct: saturationPct }) }}</span>
          </div>
          <p class="cta-meta">
            {{ isSaturated ? t("engine.saturatedHint") : t("engine.backlogHint", { count: dueBacklogCount }) }}
          </p>
          <p v-if="errorMsg" class="err-msg">{{ errorMsg }}</p>
        </section>
      </div>

      <!-- Trend + Forecast Card -->
      <section class="forecast-card dash-chart-col">
        <div class="forecast-controls">
          <div class="seg-group" role="tablist">
            <button
              type="button"
              class="seg-btn"
              :class="{ active: activeChannel === 'listen' }"
              @click="activeChannel = 'listen'"
            >
              {{ t("engine.listen") }}
            </button>
            <button
              type="button"
              class="seg-btn"
              :class="{ active: activeChannel === 'speak' }"
              @click="activeChannel = 'speak'"
            >
              {{ t("engine.speak") }}
            </button>
          </div>

          <div class="seg-group" role="tablist">
            <button
              v-for="d in [7, 30, 90]"
              :key="d"
              type="button"
              class="seg-btn"
              :class="{ active: horizonDays === d }"
              @click="changeHorizon(d)"
            >
              {{ d }}{{ t("engine.dayShort") }}
            </button>
          </div>
        </div>

        <div v-if="loading && !dashboard" class="chart-loading">
          {{ t("engine.loading") }}
        </div>
        <TrendForecastChart
          v-else
          :history="dashboard?.history || []"
          :forecast="activeForecast"
          :channel="activeChannel"
          :horizon-days="horizonDays"
        />

        <!-- Interactive Daily Study Minutes Slider -->
        <div class="slider-box">
          <div class="slider-head">
            <label for="daily-mins-slider">{{ t("engine.sliderLabel") }}</label>
            <span class="slider-val">
              {{ customMinutes }} {{ t("engine.minPerDay") }}
              <span v-if="goalSavedHint" class="goal-saved-tag">{{ t("engine.dailyGoalSaved") }}</span>
            </span>
          </div>
          <input
            id="daily-mins-slider"
            v-model.number="customMinutes"
            type="range"
            min="5"
            max="120"
            step="5"
            class="minutes-slider"
            data-testid="daily-minutes-slider"
            @input="onSliderInput"
            @change="onSliderCommit"
          />
          <p v-if="customMinutes >= 60" class="diminishing-hint">
            {{ t("engine.diminishingHint") }}
          </p>
        </div>
      </section>
    </div>

    <!-- Skill Breakdown Modal -->
    <div v-if="breakdownOpen" class="modal-backdrop" @click.self="breakdownOpen = false">
      <div class="modal-card">
        <div class="modal-head">
          <h2>{{ t("engine.breakdownTitle") }}</h2>
          <button type="button" class="close-btn" @click="breakdownOpen = false">✕</button>
        </div>

        <div class="seg-group modal-tabs" role="tablist">
          <button
            type="button"
            class="seg-btn"
            :class="{ active: breakdownTab === 'listen' }"
            @click="breakdownTab = 'listen'"
          >
            {{ t("engine.listen") }} · {{ listenFmt.label }}
          </button>
          <button
            type="button"
            class="seg-btn"
            :class="{ active: breakdownTab === 'speak' }"
            @click="breakdownTab = 'speak'"
          >
            {{ t("engine.speak") }} · {{ speakFmt.label }}
          </button>
        </div>

        <div v-if="breakdown" class="breakdown-body">
          <div class="bd-section">
            <h3>{{ t("engine.cefrCoverage") }}</h3>
            <div v-for="lvl in breakdown.levels" :key="lvl.cefr" class="bd-level-card">
              <div class="bd-level-top">
                <span class="bd-lvl">{{ lvl.cefr }}</span>
                <span class="bd-stat">
                  {{ t("engine.masteredCount", { n: levelMastered(lvl) }) }} ·
                  {{ levelSeen(lvl) }} / {{ lvl.total_items }}
                  <template v-if="levelDue(lvl) > 0">
                    · {{ t("engine.dueCount", { n: levelDue(lvl) }) }}
                  </template>
                </span>
              </div>
              <div class="ability-bar-track bd-dual-track">
                <div
                  class="ability-bar-fill bd-seen-fill"
                  :class="breakdownTab === 'speak' ? 'fill-speak' : 'fill-listen'"
                  :style="{ width: levelPct(lvl) + '%' }"
                />
                <div
                  class="ability-bar-fill bd-mastered-fill"
                  :class="breakdownTab === 'speak' ? 'fill-speak' : 'fill-listen'"
                  :style="{ width: levelMasteredPct(lvl) + '%' }"
                />
              </div>
            </div>
          </div>

          <div class="bd-section">
            <h3>{{ t("engine.subskills") }}</h3>
            <div class="kind-chips">
              <div v-for="k in breakdown.kinds" :key="k.kind" class="kind-chip">
                <span>{{ t(`engine.kind_${k.kind}`) }}</span>
                <strong>{{ k.seen_items }} / {{ k.total_items }}</strong>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useRouter } from "vue-router";
import { useI18n } from "@/shared/i18n";
import { useTargetLangStore } from "@/stores/targetLang.js";
import { isTvLayoutMode } from "@/shared/appMode.js";
import {
  leGetDashboard,
  leGetForecast,
  leGetSkillBreakdown,
  leUpdateSettings,
} from "@/shared/api.js";
import EngineIcon from "./components/EngineIcon.vue";
import TrendForecastChart from "./components/TrendForecastChart.vue";
import { formatContinuousCefr, formatSkillAbility } from "./engineFormat.js";
import { eventBus } from "@/shared/eventBus.js";
import { CLOUD_SYNC_UPDATED } from "@/shared/cloudSyncService.js";

const router = useRouter();
const { t } = useI18n();
const targetLangStore = useTargetLangStore();

const dashboard = ref(null);
const customForecast = ref(null);
const breakdown = ref(null);
const breakdownOpen = ref(false);
const breakdownTab = ref("listen");
const loading = ref(true);
const errorMsg = ref("");

const activeChannel = ref("listen");
const horizonDays = ref(30);
const customMinutes = ref(20);
const hasInitializedMinutes = ref(false);
const goalSavedHint = ref(false);
const quietMode = ref(false);
const silentMode = ref(false);

let sliderTimer = null;
let goalSavedTimer = null;
let dashboardReqSeq = 0;
let forecastReqSeq = 0;
let unsubscribeCloudSync = null;

const targetLang = computed(() => targetLangStore.targetLang || "es");
const isSupportedLang = computed(() => targetLang.value === "es");
const langLabel = computed(() => (targetLang.value === "es" ? "Español" : targetLang.value));

const listenFmt = computed(() => formatSkillAbility(dashboard.value?.abilities?.listen));
const speakFmt = computed(() => formatSkillAbility(dashboard.value?.abilities?.speak));

const listenRangeText = computed(() => {
  const l = dashboard.value?.abilities?.listen;
  if (!l) return t("engine.calibrating");
  return `${t("engine.intervalPrefix")}${formatContinuousCefr(l.confidence_low).label} – ${formatContinuousCefr(l.confidence_high).label}`;
});

const speakRangeText = computed(() => {
  const s = dashboard.value?.abilities?.speak;
  if (!s) return t("engine.calibrating");
  return `${t("engine.intervalPrefix")}${formatContinuousCefr(s.confidence_low).label} – ${formatContinuousCefr(s.confidence_high).label}`;
});

const activeForecast = computed(() => customForecast.value || dashboard.value?.forecast || null);

const saturationPct = computed(() => dashboard.value?.saturation?.percentage ?? 0);
const dueBacklogCount = computed(() => dashboard.value?.saturation?.due_backlog_count ?? 0);
const isSaturated = computed(() => dashboard.value?.saturation?.level === "saturated");

const saturationClass = computed(() => {
  const lvl = dashboard.value?.saturation?.level;
  if (lvl === "saturated") return "cta-saturated";
  if (lvl === "optimal") return "cta-optimal";
  return "cta-low";
});

const saturationButtonLabel = computed(() => {
  if (dashboard.value?.saturation?.button_label) {
    return dashboard.value.saturation.button_label;
  }
  return t("engine.startLearnDefault");
});

function levelSeen(lvl) {
  return breakdownTab.value === "speak" ? lvl.speak_seen : lvl.listen_seen;
}

function levelMastered(lvl) {
  return breakdownTab.value === "speak" ? (lvl.speak_mastered ?? 0) : (lvl.listen_mastered ?? 0);
}

function levelDue(lvl) {
  return breakdownTab.value === "speak" ? lvl.speak_due : lvl.listen_due;
}

function levelPct(lvl) {
  if (!lvl.total_items) return 0;
  return Math.min(100, Math.round((levelSeen(lvl) / lvl.total_items) * 100));
}

function levelMasteredPct(lvl) {
  if (!lvl.total_items) return 0;
  return Math.min(100, Math.round((levelMastered(lvl) / lvl.total_items) * 100));
}

async function loadDashboard({ fromCloudSync = false } = {}) {
  if (!isSupportedLang.value) {
    loading.value = false;
    return;
  }
  const reqId = ++dashboardReqSeq;
  // Invalidate any pending slider forecast so older custom responses cannot overwrite this horizon
  forecastReqSeq += 1;
  if (!fromCloudSync) loading.value = true;
  errorMsg.value = "";
  try {
    const res = await leGetDashboard(
      targetLang.value,
      horizonDays.value,
      horizonDays.value,
      !fromCloudSync && hasInitializedMinutes.value ? customMinutes.value : null,
    );
    if (reqId !== dashboardReqSeq) return;
    dashboard.value = res;
    customForecast.value = res?.forecast || null;
    if (typeof res?.quiet_mode === "boolean") quietMode.value = res.quiet_mode;
    if (typeof res?.silent_mode === "boolean") silentMode.value = res.silent_mode;
    if ((!hasInitializedMinutes.value || fromCloudSync) && typeof res?.daily_goal_minutes === "number") {
      customMinutes.value = res.daily_goal_minutes;
      hasInitializedMinutes.value = true;
    }
  } catch (e) {
    if (reqId !== dashboardReqSeq) return;
    errorMsg.value = String(e || t("engine.loadFailed"));
  } finally {
    if (reqId === dashboardReqSeq) loading.value = false;
  }
}

async function refreshForecast() {
  if (!isSupportedLang.value) return;
  const reqId = ++forecastReqSeq;
  const reqHorizon = horizonDays.value;
  try {
    const fc = await leGetForecast(
      targetLang.value,
      reqHorizon,
      customMinutes.value,
    );
    if (reqId !== forecastReqSeq || reqHorizon !== horizonDays.value) return;
    customForecast.value = fc;
  } catch (_) {}
}

function changeHorizon(days) {
  horizonDays.value = days;
  loadDashboard();
}

function onSliderInput() {
  hasInitializedMinutes.value = true;
  if (sliderTimer) clearTimeout(sliderTimer);
  sliderTimer = setTimeout(() => {
    refreshForecast();
  }, 150);
}

async function onSliderCommit() {
  hasInitializedMinutes.value = true;
  try {
    await leUpdateSettings(targetLang.value, {
      dailyGoalMinutes: customMinutes.value,
    });
    goalSavedHint.value = true;
    if (goalSavedTimer) clearTimeout(goalSavedTimer);
    goalSavedTimer = setTimeout(() => {
      goalSavedHint.value = false;
    }, 1800);
    await loadDashboard();
  } catch (_) {}
}

async function toggleSilent() {
  silentMode.value = !silentMode.value;
  try {
    await leUpdateSettings(targetLang.value, {
      silentMode: silentMode.value,
      quietMode: quietMode.value,
    });
    await refreshForecast();
  } catch (_) {}
}

async function toggleQuiet() {
  quietMode.value = !quietMode.value;
  try {
    await leUpdateSettings(targetLang.value, {
      quietMode: quietMode.value,
      silentMode: silentMode.value,
    });
    await refreshForecast();
  } catch (_) {}
}

async function openBreakdown(ch) {
  activeChannel.value = ch;
  breakdownTab.value = ch;
  breakdownOpen.value = true;
  try {
    breakdown.value = await leGetSkillBreakdown(targetLang.value);
  } catch (_) {}
}

function startSession() {
  router.push({ name: "engine-session" });
}

function openMoreHub() {
  router.replace({ name: "learn-hub" });
}

function openPlacement() {
  router.push({ name: "engine-placement" });
}

onMounted(() => {
  loadDashboard();
  unsubscribeCloudSync = eventBus.on(CLOUD_SYNC_UPDATED, () => {
    loadDashboard({ fromCloudSync: true });
  });
});

onUnmounted(() => {
  unsubscribeCloudSync?.();
  if (sliderTimer) clearTimeout(sliderTimer);
  if (goalSavedTimer) clearTimeout(goalSavedTimer);
});
</script>

<style scoped>
.engine-home {
  padding: 14px 16px 24px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  width: 100%;
  max-width: 1020px;
  margin: 0 auto;
  box-sizing: border-box;
  overflow-x: hidden;
}

.tv-engine-home {
  max-width: 1080px;
  padding: 20px 28px;
}

.dashboard-layout {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
}

.dash-primary-col,
.dash-chart-col {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
}

@media (min-width: 720px) {
  .dashboard-layout {
    display: grid;
    grid-template-columns: 5fr 7fr;
    align-items: start;
    gap: 16px;
  }
}

.engine-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.header-left {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  flex-wrap: wrap;
}

.header-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.placement-banner {
  background: var(--orange-bg);
  border: 1px solid var(--orange);
  border-radius: var(--radius-md);
  padding: 10px 12px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.pb-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 12.5px;
  color: #6b3b00;
}

.pb-btn {
  border: none;
  background: var(--orange);
  color: #fff;
  border-radius: 10px;
  padding: 7px 12px;
  font-size: 12.5px;
  font-weight: 700;
  white-space: nowrap;
  cursor: pointer;
}

.page-title {
  margin: 0;
  font-size: 22px;
  font-weight: 800;
  color: var(--text);
}

.lang-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 12px;
  font-weight: 700;
  padding: 4px 10px;
  border-radius: 999px;
  background: var(--blue-bg);
  color: #0b6fa4;
}

.more-btn {
  border: 1px solid var(--border);
  background: var(--surface);
  color: var(--text);
  border-radius: 999px;
  padding: 6px 12px;
  font-size: 13px;
  font-weight: 600;
  white-space: nowrap;
  cursor: pointer;
}

.ability-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.ability-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 12px 13px;
  text-align: left;
  box-shadow: var(--elevation-1);
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
  width: 100%;
  box-sizing: border-box;
  transition: border-color var(--transition);
}

.ability-card:hover {
  border-color: var(--blue);
}

.ability-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.ability-title {
  font-size: 13px;
  font-weight: 700;
  color: var(--text-light);
}

.ability-cefr {
  font-size: 12.5px;
  font-weight: 800;
  padding: 2px 8px;
  border-radius: 8px;
  background: var(--green-bg);
  color: #2f7d00;
}

.ability-pct {
  font-size: 27px;
  font-weight: 800;
  line-height: 1.1;
  color: var(--text);
}

.ability-bar-track {
  height: 7px;
  background: var(--surface-variant);
  border-radius: 999px;
  overflow: hidden;
}

.ability-bar-fill {
  height: 100%;
  border-radius: 999px;
  transition: width 0.3s ease;
}

.fill-listen {
  background: var(--green);
}

.fill-speak {
  background: var(--blue);
}

.ability-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
  min-width: 0;
}

.ability-sub {
  min-width: 0;
  flex: 1;
  font-size: 11px;
  color: var(--text-light);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.ability-more {
  display: inline-flex;
  align-items: center;
  gap: 1px;
  font-size: 11px;
  font-weight: 700;
  color: #0b6fa4;
  flex-shrink: 0;
}

.forecast-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 12px 14px;
  box-shadow: var(--elevation-1);
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.forecast-controls {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px 8px;
}

.seg-group {
  display: inline-flex;
  background: var(--surface-variant);
  padding: 3px;
  border-radius: 10px;
  gap: 2px;
}

.seg-btn {
  border: none;
  background: transparent;
  padding: 4px 10px;
  border-radius: 8px;
  font-size: 12px;
  font-weight: 700;
  color: var(--text-light);
  white-space: nowrap;
  cursor: pointer;
}

.seg-btn.active {
  background: var(--surface);
  color: var(--text);
  box-shadow: var(--elevation-1);
}

.chart-loading {
  height: 180px;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-light);
  font-size: 13px;
}

.slider-box {
  border-top: 1px solid var(--border);
  padding-top: 10px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.slider-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 12.5px;
  color: var(--text-light);
}

.slider-val {
  font-weight: 800;
  color: var(--blue);
}

.minutes-slider {
  width: 100%;
  accent-color: var(--blue);
}

.diminishing-hint {
  margin: 2px 0 0;
  font-size: 11.5px;
  color: var(--orange-hover);
  font-weight: 600;
}

.scene-row {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.scene-pill {
  min-width: 0;
  width: 100%;
  box-sizing: border-box;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  border: 1px solid var(--border);
  background: var(--surface);
  color: var(--text-light);
  border-radius: 12px;
  padding: 9px 8px;
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
  overflow: hidden;
  cursor: pointer;
}

@media (max-width: 350px) {
  .scene-pill {
    font-size: 11px;
    padding: 8px 6px;
  }
}

.scene-pill.active {
  border-color: var(--purple);
  background: var(--purple-bg);
  color: var(--purple);
}

.cta-section {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 7px;
}

.start-cta {
  width: 100%;
  height: 52px;
  border: none;
  border-radius: var(--radius-md);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 16px;
  font-weight: 800;
  box-shadow: var(--elevation-2);
  transition: transform 0.1s ease, filter 0.15s ease;
}

.start-cta:active {
  transform: scale(0.99);
}

.start-cta.cta-low {
  background: var(--green);
  color: #fff;
}

.start-cta.cta-optimal {
  background: var(--blue);
  color: #fff;
}

.start-cta.cta-saturated {
  background: var(--green-bg);
  color: #1f6b2c;
  border: 1.5px solid #86efac;
  box-shadow: var(--elevation-1);
}

.goal-progress-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
}

.goal-track {
  flex: 1;
  height: 6px;
  background: var(--surface-variant);
  border-radius: 999px;
  overflow: hidden;
}

.goal-fill {
  height: 100%;
  border-radius: 999px;
  transition: width 0.3s ease;
}

.goal-fill.cta-low {
  background: var(--green);
}

.goal-fill.cta-optimal,
.goal-fill.cta-saturated {
  background: var(--blue);
}

.goal-pct-lbl {
  font-size: 11.5px;
  font-weight: 700;
  color: var(--text-light);
  white-space: nowrap;
}

.cta-meta {
  margin: 0;
  font-size: 12px;
  color: var(--text-light);
  text-align: center;
}

.err-msg {
  margin: 0;
  font-size: 12px;
  color: var(--red);
}

.unsupported-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 20px;
  text-align: center;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.primary-cta {
  background: var(--green);
  color: #fff;
  border: none;
  border-radius: 12px;
  padding: 12px 18px;
  font-weight: 700;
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

.modal-card {
  background: var(--surface);
  border-radius: var(--radius-md);
  width: 100%;
  max-width: 440px;
  padding: 16px;
  box-shadow: var(--elevation-3);
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.modal-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
}

.modal-head h2 {
  margin: 0;
  font-size: 17px;
}

.close-btn {
  border: none;
  background: transparent;
  font-size: 18px;
  cursor: pointer;
  color: var(--text-light);
}

.modal-tabs {
  width: 100%;
}

.modal-tabs .seg-btn {
  flex: 1;
}

.breakdown-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.bd-section h3 {
  margin: 0 0 8px;
  font-size: 13px;
  color: var(--text-light);
}

.goal-saved-tag {
  margin-left: 6px;
  font-size: 11px;
  font-weight: 700;
  color: #2f7d00;
}

.bd-dual-track {
  position: relative;
}

.bd-seen-fill {
  position: absolute;
  inset: 0 auto 0 0;
  opacity: 0.35;
}

.bd-mastered-fill {
  position: relative;
  z-index: 1;
}

.bd-level-card {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 7px 0;
  border-bottom: 1px solid var(--border);
}

.bd-level-card:last-child {
  border-bottom: none;
}

.bd-level-top {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 13px;
}

.bd-lvl {
  font-weight: 800;
}

.bd-stat {
  font-size: 12.5px;
  color: var(--text-light);
}

.kind-chips {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}

.kind-chip {
  background: var(--surface-variant);
  border-radius: 10px;
  padding: 8px 10px;
  display: flex;
  justify-content: space-between;
  font-size: 13px;
}
</style>
