<template>
  <div
    class="achievements-page"
    :class="{ 'tv-content-pane tv-content-pane--fixed tv-achievements': isTvLayoutMode }"
  >
    <header class="page-header">
      <div class="header-main">
        <button
          type="button"
          class="back-btn"
          :tabindex="isTvLayoutMode ? -1 : undefined"
          :aria-label="t('app.back')"
          @click="goBack"
        >
          <svg viewBox="0 0 24 24" width="22" height="22" fill="currentColor" aria-hidden="true">
            <path d="M20 11H7.83l5.59-5.59L12 4l-8 8 8 8 1.41-1.41L7.83 13H20v-2z"/>
          </svg>
        </button>
        <div>
          <h1 class="page-title">{{ t("profile.learningHistory") }}</h1>
          <p class="page-subtitle">{{ t("achievements.subtitle") }}</p>
        </div>
      </div>
      <div class="range-label">{{ rangeLabel }}</div>
    </header>

    <div class="achievements-body">
      <section class="matrix-section" :aria-label="t('achievements.matrixLabel')">
        <!-- Phone: columns = weeks (GitHub-style). TV: each row = one week. -->
        <div class="matrix-layout" :class="{ 'tv-week-rows': isTvLayoutMode }">
          <template v-if="!isTvLayoutMode">
            <div class="weekday-labels" aria-hidden="true">
              <span v-for="label in weekdayLabels" :key="label">{{ label }}</span>
            </div>
            <div class="weeks-grid">
              <div v-for="week in matrix.weeks" :key="week.start" class="week-column">
                <div
                  v-for="day in week.days"
                  :key="day.date"
                  class="day-cell"
                  :class="{ future: day.isFuture }"
                  :aria-label="dayAriaLabel(day)"
                  :title="dayAriaLabel(day)"
                  role="button"
                  tabindex="0"
                  @click="selectDay(day)"
                  @keydown.enter.prevent="selectDay(day)"
                  @keydown.space.prevent="selectDay(day)"
                >
                  <span
                    v-for="track in visibleTracks"
                    :key="track"
                    class="mini-cell"
                    :class="`level-${trackLevel(track, day)}`"
                  />
                </div>
              </div>
            </div>
          </template>
          <template v-else>
            <div class="weekday-header-row" aria-hidden="true">
              <span v-for="label in weekdayLabels" :key="label">{{ label }}</span>
            </div>
            <div class="weeks-rows">
              <div v-for="week in matrix.weeks" :key="week.start" class="week-row">
                <div
                  v-for="day in week.days"
                  :key="day.date"
                  class="day-cell tv-day-cell"
                  :class="{ future: day.isFuture }"
                  :aria-label="dayAriaLabel(day)"
                  :title="dayAriaLabel(day)"
                  role="button"
                  tabindex="0"
                  @click="selectDay(day)"
                  @keydown.enter.prevent="selectDay(day)"
                  @keydown.space.prevent="selectDay(day)"
                >
                  <span
                    v-for="track in visibleTracks"
                    :key="track"
                    class="mini-cell"
                    :class="`level-${trackLevel(track, day)}`"
                  />
                </div>
              </div>
            </div>
          </template>
        </div>
      </section>

      <section class="achievement-groups" :aria-label="t('achievements.badgesLabel')">
        <!-- Makeup check-in card (above badge groups) -->
        <article class="achievement-group makeup-card">
          <div class="group-heading">
            <div>
              <h2>{{ t("achievements.makeup.title") }}</h2>
              <p>{{ t("achievements.makeup.weekReward") }}</p>
            </div>
            <span class="group-progress makeup-token-count" :class="{ 'no-tokens': makeupTokens <= 0 }">
              {{ t("achievements.makeup.tokens", { count: makeupTokens }) }}
            </span>
          </div>
          <div class="makeup-date-row">
            <button
              v-for="d in makeupEligibleDates"
              :key="d.date"
              type="button"
              class="makeup-date-btn"
              :class="{ used: d.alreadyCheckedIn, selected: makeupSelectedDate === d.date }"
              :disabled="d.alreadyCheckedIn || makeupTokens <= 0"
              @click="makeupSelectedDate = makeupSelectedDate === d.date ? null : d.date"
            >
              {{ d.label }}
            </button>
          </div>
          <button
            v-if="makeupSelectedDate"
            type="button"
            class="makeup-confirm-btn"
            :disabled="makeupLoading"
            @click="confirmMakeup"
          >
            {{ makeupLoading ? "…" : t("achievements.makeup.confirm") }}
          </button>
        </article>
        <article v-for="group in achievementGroups" :key="group.key" class="achievement-group">
          <div class="group-heading">
            <div>
              <h2>{{ group.title }}</h2>
              <p>{{ group.description }}</p>
            </div>
            <span class="group-progress">{{ group.progress }}</span>
          </div>
          <div class="badge-grid">
            <div
              v-for="badge in group.badges"
              :key="badge.days"
              class="achievement-badge"
              :class="{ unlocked: badge.unlocked }"
              :tabindex="isTvLayoutMode ? 0 : undefined"
            >
              <span class="badge-icon" aria-hidden="true">{{ badge.unlocked ? "✓" : group.icon }}</span>
              <span class="badge-name">{{ badge.label }}</span>
              <span class="badge-state">
                {{ badge.unlocked ? t("achievements.unlocked") : `${Math.min(group.value, badge.days)}/${badge.days}` }}
              </span>
            </div>
          </div>
        </article>
      </section>
    </div>

    <Teleport to="body">
      <div
        v-if="selectedDay"
        class="modal-overlay day-detail-overlay"
        @click.self="closeDayModal"
        @keydown.esc="closeDayModal"
      >
        <div class="modal-content day-detail-modal" role="dialog" aria-modal="true">
          <header class="modal-header">
            <h3>{{ t("achievements.dayDetailTitle", { date: selectedDay.date }) }}</h3>
          </header>
          <div class="modal-body">
            <ul class="day-detail-list">
              <li class="day-detail-item">
                <span class="track-dot" :class="`level-${trackLevel('appOpen', selectedDay)}`" />
                <span class="track-name">{{ t("achievements.appOpen") }}</span>
                <span class="track-status">{{ appOpenStatusLabel(selectedDay.appOpen) }}</span>
              </li>
              <li class="day-detail-item">
                <span class="track-dot" :class="`level-${trackLevel('reading', selectedDay)}`" />
                <span class="track-name">{{ t("achievements.reading") }}</span>
                <span class="track-status">{{ readingStatusLabel(selectedDay.reading) }}</span>
              </li>
              <li class="day-detail-item">
                <span class="track-dot" :class="`level-${trackLevel('news', selectedDay)}`" />
                <span class="track-name">{{ t("achievements.news") }}</span>
                <span class="track-status">{{ newsStatusLabel(selectedDay.newsCount) }}</span>
              </li>
              <li class="day-detail-item">
                <span class="track-dot" :class="`level-${trackLevel('soulmate', selectedDay)}`" />
                <span class="track-name">{{ t("achievements.soulmate") }}</span>
                <span class="track-status">{{ soulmateStatusLabel(selectedDay.soulmateStatus) }}</span>
              </li>
            </ul>
          </div>
          <footer class="modal-footer">
            <button type="button" class="btn-dialog-close" @click="closeDayModal">
              {{ t("achievements.close") }}
            </button>
          </footer>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from "vue";
import { useI18n } from "@/shared/i18n";
import { getCurrentUser } from "@/shared/api.js";
import {
  getAchievementDays,
  getAchievementProgress,
  getMakeupCheckinStatus,
  recordAppOpen,
  useMakeupCheckin,
} from "@/shared/api.js";
import {
  appOpenLevel,
  createAchievementMatrix,
  newsLevel,
  readingLevel,
  soulmateLevel,
  speakingLevel,
} from "./achievementMatrix.js";
import { isTvLayoutMode, isTvMode } from "@/shared/appMode.js";
import { achievementTracksForMode } from "@/shared/tvPolicy.js";
import { useParentBack } from "@/shared/useParentBack.js";

const { t, locale } = useI18n();
const { goBack } = useParentBack();
const visibleTracks = achievementTracksForMode(isTvMode);

function trackLevel(track, day) {
  if (track === "appOpen") return appOpenLevel(day.appOpen);
  if (track === "reading") return readingLevel(day.reading);
  if (track === "news") return newsLevel(day.newsCount);
  if (track === "soulmate") return soulmateLevel(day.soulmateStatus);
  if (track === "speaking") return speakingLevel(day.speakingCount);
  return "empty";
}
const records = ref([]);
const progress = ref({
  check_in_current: 0,
  check_in_best: 0,
  full_learning_current: 0,
  full_learning_best: 0,
  learning_total: 0,
});
const today = new Date();
const emptyMatrix = createAchievementMatrix([], today);
const matrix = computed(() => createAchievementMatrix(records.value, today));
const weekdayLabels = computed(() => [
  t("weekday.mon"), t("weekday.tue"), t("weekday.wed"), t("weekday.thu"),
  t("weekday.fri"), t("weekday.sat"), t("weekday.sun"),
]);
const rangeLabel = computed(() => {
  const start = new Date(`${matrix.value.startDate}T00:00:00`);
  const end = new Date(`${matrix.value.endDate}T00:00:00`);
  const options = { month: "short", day: "numeric" };
  return `${start.toLocaleDateString(locale.value, options)} – ${end.toLocaleDateString(locale.value, options)}`;
});
const selectedDay = ref(null);

function selectDay(day) {
  selectedDay.value = day;
}

function closeDayModal() {
  selectedDay.value = null;
}

function appOpenStatusLabel(count) {
  if (count >= 2) return t("achievements.statusAppOpenMultiple", { count });
  if (count >= 1) return t("achievements.statusOpened");
  return t("achievements.statusNone");
}

function readingStatusLabel(count) {
  if (count >= 2) return t("achievements.readingCountDetail", { count });
  if (count >= 1) return t("achievements.statusReadOne");
  return t("achievements.statusNone");
}

function newsStatusLabel(count) {
  if (count >= 1) return t("achievements.newsCountDetail", { count });
  return t("achievements.statusNone");
}

function soulmateStatusLabel(status) {
  if (status >= 2) return t("achievements.statusSoulmateChat");
  if (status >= 1) return t("achievements.statusSoulmateLetter");
  return t("achievements.statusNone");
}

function speakingStatusLabel(count) {
  if (count > 0) return t("achievements.speakingCountDetail", { count });
  return t("achievements.statusNone");
}

const achievementGroups = computed(() => [
  createGroup("checkIn", "◆", progress.value.check_in_best, [7, 30, 90, 365],
    t("achievements.streakProgress", {
      current: progress.value.check_in_current,
      best: progress.value.check_in_best,
    })),
  createGroup("fullLearning", "★", progress.value.full_learning_best, [3, 7, 30, 90],
    t("achievements.streakProgress", {
      current: progress.value.full_learning_current,
      best: progress.value.full_learning_best,
    })),
  createGroup("totalLearning", "●", progress.value.learning_total, [7, 30, 90, 365],
    t("achievements.totalProgress", { total: progress.value.learning_total })),
]);

function createGroup(key, icon, value, thresholds, progressText) {
  return {
    key,
    icon,
    value,
    title: t(`achievements.groups.${key}.title`),
    description: t(`achievements.groups.${key}.description`),
    progress: progressText,
    badges: thresholds.map((days, index) => ({
      days,
      label: t(`achievements.groups.${key}.milestones.${index}`),
      unlocked: value >= days,
    })),
  };
}

function dayAriaLabel(day) {
  return t("achievements.daySummary", {
    date: day.date,
    appOpen: appOpenStatusLabel(day.appOpen),
    reading: readingStatusLabel(day.reading),
    news: newsStatusLabel(day.newsCount),
    soulmate: soulmateStatusLabel(day.soulmateStatus),
  });
}

// --- Makeup check-in ---
const makeupTokens = ref(0);
const makeupCheckedInDates = ref(new Set());
const makeupSelectedDate = ref(null);
const makeupLoading = ref(false);

const makeupEligibleDates = computed(() => {
  const result = [];
  const now = new Date();
  for (let i = 1; i <= 3; i++) {
    const d = new Date(now);
    d.setDate(d.getDate() - i);
    const dateStr = d.toISOString().slice(0, 10);
    const label = d.toLocaleDateString(locale.value, { month: "short", day: "numeric" });
    result.push({ date: dateStr, label, alreadyCheckedIn: makeupCheckedInDates.value.has(dateStr) });
  }
  return result;
});

async function confirmMakeup() {
  if (!makeupSelectedDate.value || makeupLoading.value) return;
  makeupLoading.value = true;
  try {
    const result = await useMakeupCheckin(makeupSelectedDate.value);
    makeupTokens.value = result.tokens;
    makeupCheckedInDates.value = new Set([...makeupCheckedInDates.value, makeupSelectedDate.value]);
    makeupSelectedDate.value = null;
    // Refresh matrix
    const user = await getCurrentUser();
    if (user?.id) {
      const days = await getAchievementDays(user.id, emptyMatrix.startDate, emptyMatrix.endDate);
      records.value = days;
    }
  } catch (err) {
    console.error("Makeup check-in failed:", err);
  } finally {
    makeupLoading.value = false;
  }
}

onMounted(async () => {
  try {
    await recordAppOpen();
    const user = await getCurrentUser();
    if (user?.id) {
      const [days, achievementProgress, makeupStatus] = await Promise.all([
        getAchievementDays(user.id, emptyMatrix.startDate, emptyMatrix.endDate),
        getAchievementProgress(user.id),
        getMakeupCheckinStatus(),
      ]);
      records.value = days;
      progress.value = achievementProgress;
      makeupTokens.value = makeupStatus?.tokens ?? 0;
      makeupCheckedInDates.value = new Set(days.filter((d) => d.app_open > 0).map((d) => d.date));
    }
  } catch (error) {
    console.error("Failed to load achievement activity:", error);
  }
});
</script>

<style scoped>
.achievements-page {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: hidden;
  background: var(--bg);
}

.achievements-body {
  display: flex;
  flex: 1 1 auto;
  min-height: 0;
  flex-direction: column;
  overflow: hidden;
}

.page-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 16px 10px;
  background: var(--white);
}

.header-main {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.back-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  margin-left: -6px;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--text);
  cursor: pointer;
  flex-shrink: 0;
  transition: background 0.15s;
}

.back-btn:hover {
  background: var(--surface-variant);
}

.page-title {
  margin: 0;
  color: var(--text);
  font-size: 22px;
  font-weight: 800;
}

.page-subtitle {
  margin: 2px 0 0;
  color: var(--text-lighter);
  font-size: 12px;
}

.range-label {
  flex-shrink: 0;
  margin-top: 4px;
  color: var(--text-light);
  font-size: 12px;
  font-weight: 700;
}

.matrix-section {
  flex-shrink: 0;
  /* Cap at 40% viewport height so achievement cards get adequate space. */
  max-height: 40vh;
  margin-top: 6px;
  padding: 10px 14px;
  background: var(--white);
  border-top: 1px solid var(--border);
  border-bottom: 1px solid var(--border);
  overflow: hidden;
}

.achievement-groups {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  min-height: 0;
  gap: 10px;
  padding: 12px 14px 20px;
  overflow-y: auto;
  /* Let cards breathe naturally; no fixed row heights squashing content. */
}

.achievement-group {
  display: flex;
  flex-shrink: 0;
  flex-direction: column;
  padding: 9px 10px;
  border: 1px solid var(--border);
  border-radius: 12px;
  background: var(--white);
}

.makeup-card {
  flex-shrink: 0;
}

.makeup-token-count {
  color: var(--primary, var(--blue));
}

.makeup-token-count.no-tokens {
  color: var(--text-lighter);
}

.makeup-date-row {
  display: flex;
  gap: 6px;
  margin-bottom: 8px;
}

.makeup-date-btn {
  flex: 1;
  padding: 6px 4px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--surface-variant);
  color: var(--text);
  font-size: 11px;
  font-weight: 700;
  cursor: pointer;
  transition: background 0.12s, border-color 0.12s;
}

.makeup-date-btn:hover:not(:disabled) {
  background: #e8f7ff;
  border-color: var(--blue);
}

.makeup-date-btn.selected {
  background: var(--blue);
  border-color: var(--blue);
  color: #fff;
}

.makeup-date-btn.used,
.makeup-date-btn:disabled {
  opacity: 0.45;
  cursor: default;
}

.makeup-confirm-btn {
  width: 100%;
  padding: 7px 0;
  border: none;
  border-radius: 20px;
  background: var(--green);
  color: #fff;
  font-size: 13px;
  font-weight: 800;
  cursor: pointer;
  transition: background 0.15s;
}

.makeup-confirm-btn:hover:not(:disabled) {
  background: #49a600;
}

.makeup-confirm-btn:disabled {
  opacity: 0.6;
  cursor: default;
}

.group-heading {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 7px;
}

.group-heading h2 {
  margin: 0;
  color: var(--text);
  font-size: 14px;
  font-weight: 800;
}

.group-heading p {
  margin: 1px 0 0;
  color: var(--text-lighter);
  font-size: 10px;
}

.group-progress {
  flex-shrink: 0;
  color: var(--text-light);
  font-size: 10px;
  font-weight: 700;
}

.badge-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 6px;
}

.achievement-badge {
  display: flex;
  min-width: 0;
  min-height: 0;
  align-items: center;
  justify-content: center;
  flex-direction: column;
  padding: 5px 3px 4px;
  border: 1px solid var(--border);
  border-radius: 9px;
  background: var(--surface-variant);
  color: var(--text-lighter);
  text-align: center;
}

.achievement-badge.unlocked {
  border-color: #b7e88d;
  background: #f1fae9;
  color: #3c8500;
}

.badge-icon {
  display: grid;
  width: 21px;
  height: 21px;
  place-items: center;
  margin-bottom: 3px;
  border-radius: 50%;
  background: #d9dee5;
  color: #8c96a3;
  font-size: 12px;
  font-weight: 900;
}

.unlocked .badge-icon {
  background: var(--green);
  color: white;
}

.badge-name {
  min-height: 24px;
  font-size: 10px;
  font-weight: 800;
  line-height: 1.35;
}

.badge-state {
  margin-top: 1px;
  font-size: 9px;
  font-weight: 700;
}

.matrix-layout {
  display: grid;
  grid-template-columns: 32px minmax(0, 1fr);
  gap: clamp(3px, 1vw, 8px);
  width: 100%;
}

.weekday-labels,
.week-column {
  display: grid;
  grid-template-rows: repeat(7, minmax(0, 1fr));
  gap: clamp(1px, 0.45vw, 3px);
}

.weekday-labels span {
  display: flex;
  align-items: center;
  color: var(--text-lighter);
  font-size: 9px;
  font-weight: 600;
}

.weeks-grid {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  gap: clamp(2px, 0.55vw, 4px);
  width: 100%;
}

.day-cell {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  grid-template-rows: repeat(2, 1fr);
  gap: clamp(1px, 0.25vw, 3px);
  width: 100%;
  /* 1.45 / 1.3 keeps the matrix cells 1.3x taller than the compact layout. */
  aspect-ratio: 1.12 / 1;
  padding: clamp(1px, 0.35vw, 3px);
  box-sizing: border-box;
  border-radius: 4px;
  background: var(--surface-variant);
  cursor: pointer;
  transition: transform 0.12s ease, box-shadow 0.12s ease;
}

.day-cell:hover {
  transform: scale(1.06);
}

.day-cell:focus-visible {
  outline: 2px solid var(--blue);
  outline-offset: 1px;
}

.day-cell.future {
  opacity: 0.38;
}

.mini-cell {
  display: block;
  border-radius: 2px;
}

.level-empty { background: #d9dee5; }
.level-active { background: var(--blue); }
.level-complete { background: var(--green); }

@media (min-width: 620px) {
  .matrix-section {
    padding-right: 20px;
    padding-left: 20px;
  }

  .achievement-groups {
    padding-right: 20px;
    padding-left: 20px;
  }

}

@media (max-height: 760px) {
  .group-heading p {
    display: none;
  }

  .group-heading {
    align-items: center;
    margin-bottom: 4px;
  }

  .badge-icon {
    width: 18px;
    height: 18px;
    margin-bottom: 2px;
  }
}

/* TV shell chrome comes from global .tv-content-pane; keep split layout here. */
.tv-achievements .page-header {
  flex: 0 0 auto;
  padding: 10px 18px 8px;
  border-bottom: 1px solid var(--border);
  background: var(--white);
}

.tv-achievements .page-title {
  font-size: 24px;
}

.tv-achievements .page-subtitle {
  font-size: 13px;
}

.tv-achievements .range-label {
  font-size: 13px;
  margin-top: 4px;
}

.tv-achievements .achievements-body {
  /* height:0 + flex:1 forces body into remaining viewport under the header */
  display: grid;
  grid-template-columns: 1fr 1fr;
  grid-template-rows: minmax(0, 1fr);
  flex: 1 1 0;
  height: 0;
  min-height: 0;
  align-items: stretch;
  overflow: hidden;
  background: var(--white);
}

.tv-achievements .matrix-section {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: minmax(0, 1fr);
  width: auto;
  max-width: 100%;
  min-width: 0;
  min-height: 0;
  margin-top: 0;
  padding: 14px 12px 14px 16px;
  border-top: none;
  border-bottom: none;
  border-right: 1px solid var(--border);
  overflow: hidden;
  background: var(--white);
}

/* TV matrix: each horizontal row = one week (Mon→Sun), 12 rows total. */
.tv-achievements .matrix-layout.tv-week-rows {
  display: flex;
  flex-direction: column;
  box-sizing: border-box;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  gap: 6px;
}

.tv-achievements .weekday-header-row {
  flex: 0 0 auto;
  display: grid;
  grid-template-columns: repeat(7, minmax(0, 1fr));
  gap: 4px;
  min-width: 0;
}

.tv-achievements .weekday-header-row span {
  display: flex;
  align-items: center;
  justify-content: center;
  min-width: 0;
  color: var(--text-lighter);
  font-size: 12px;
  font-weight: 700;
  line-height: 1;
}

.tv-achievements .weeks-rows {
  flex: 1 1 0;
  min-height: 0;
  min-width: 0;
  display: grid;
  grid-template-rows: repeat(12, minmax(0, 1fr));
  gap: 4px;
}

.tv-achievements .week-row {
  display: grid;
  grid-template-columns: repeat(7, minmax(0, 1fr));
  gap: 4px;
  min-height: 0;
  min-width: 0;
}

.tv-achievements .day-cell,
.tv-achievements .day-cell.tv-day-cell {
  /* No aspect-ratio: 12 week-rows must fit the left pane height. */
  aspect-ratio: auto;
  box-sizing: border-box;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  padding: 2px;
  border-radius: 4px;
  gap: 1px;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  grid-template-rows: repeat(2, minmax(0, 1fr));
  overflow: hidden;
}

.tv-achievements .mini-cell {
  border-radius: 2px;
  min-height: 0;
  min-width: 0;
}

.tv-achievements .achievement-groups {
  /* Override phone flex-scroll: TV right pane is fixed height, split evenly. */
  display: grid;
  grid-template-rows: auto repeat(3, minmax(0, 1fr));
  width: auto;
  max-width: 100%;
  min-width: 0;
  min-height: 0;
  gap: 8px;
  padding: 12px 14px 12px 10px;
  overflow: hidden;
  background: var(--white);
}

.tv-achievements .achievement-group {
  min-height: 0;
  flex-shrink: unset;
  padding: 8px 10px;
  border-radius: 14px;
}

.tv-achievements .group-heading {
  margin-bottom: 6px;
}

.tv-achievements .group-heading h2 {
  font-size: 14px;
}

.tv-achievements .group-heading p {
  display: block;
  font-size: 11px;
  line-height: 1.25;
}

.tv-achievements .group-progress {
  font-size: 11px;
}

.tv-achievements .badge-grid {
  flex: 1;
  min-height: 0;
  gap: 6px;
}

.tv-achievements .achievement-badge {
  padding: 6px 4px 5px;
  border-radius: 10px;
  transition: transform 0.15s ease, box-shadow 0.15s ease;
}

.achievement-badge:focus-visible {
  outline: 3px solid var(--blue);
  outline-offset: 2px;
  box-shadow: 0 0 0 4px rgba(28, 176, 246, 0.25);
}

.tv-achievements .badge-icon {
  width: 22px;
  height: 22px;
  margin-bottom: 3px;
  font-size: 12px;
}

.tv-achievements .badge-name {
  min-height: 20px;
  font-size: 11px;
}

.tv-achievements .badge-state {
  font-size: 10px;
}

.day-detail-overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.45);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
  padding: 20px;
}

.day-detail-modal {
  background: var(--white);
  border-radius: 18px;
  width: 100%;
  max-width: 320px;
  box-shadow: 0 12px 30px rgba(0, 0, 0, 0.18);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  border: 1px solid var(--border);
}

.day-detail-modal .modal-header {
  padding: 16px 20px 10px;
  background: var(--white);
  border-bottom: 1px solid var(--border);
}

.day-detail-modal .modal-header h3 {
  margin: 0;
  color: var(--text);
  font-size: 16px;
  font-weight: 800;
}

.day-detail-modal .modal-body {
  padding: 16px 20px;
}

.day-detail-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.day-detail-item {
  display: flex;
  align-items: center;
  gap: 10px;
}

.track-dot {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  flex-shrink: 0;
}

.track-name {
  flex: 1;
  color: var(--text);
  font-size: 13px;
  font-weight: 700;
}

.track-status {
  color: var(--text-light);
  font-size: 12px;
  font-weight: 600;
}

.day-detail-modal .modal-footer {
  padding: 10px 20px 16px;
  display: flex;
  justify-content: flex-end;
}

.btn-dialog-close {
  padding: 8px 20px;
  border: none;
  border-radius: 20px;
  background: var(--surface-variant);
  color: var(--text);
  font-size: 13px;
  font-weight: 700;
  cursor: pointer;
  transition: background 0.15s ease;
}

.btn-dialog-close:hover {
  background: var(--border);
}
</style>
