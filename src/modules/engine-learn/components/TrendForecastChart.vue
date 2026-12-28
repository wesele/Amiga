<template>
  <div class="trend-chart-wrap">
    <svg
      class="trend-svg"
      :viewBox="`0 0 ${W} ${H}`"
      role="img"
      :aria-label="t('engine.chartAria')"
    >
      <!-- Horizontal CEFR gridlines -->
      <g v-for="tick in yTicks" :key="tick.val">
        <line
          :x1="PAD_L"
          :y1="yPos(tick.val)"
          :x2="W - PAD_R"
          :y2="yPos(tick.val)"
          class="grid-line"
        />
        <text :x="PAD_L - 8" :y="yPos(tick.val) + 4" class="axis-label axis-y">
          {{ tick.label }}
        </text>
      </g>

      <!-- Today divider -->
      <line
        :x1="todayX"
        :y1="PAD_T"
        :x2="todayX"
        :y2="H - PAD_B"
        class="today-line"
      />
      <text :x="todayX" :y="PAD_T - 7" class="today-tag">{{ t("engine.today") }}</text>

      <!-- Confidence band (p10..p90) for recommended trajectory -->
      <polygon
        v-if="recBandPoints"
        :points="recBandPoints"
        class="rec-band"
      />

      <!-- Past history curve (only when >= 2 days of real snapshots exist) -->
      <polyline
        v-if="historyPoints"
        :points="historyPoints"
        class="line-history"
      />

      <!-- Future: No study -->
      <polyline
        v-if="noStudyPoints"
        :points="noStudyPoints"
        class="line-no-study"
      />

      <!-- Future: Recommended -->
      <polyline
        v-if="recPoints"
        :points="recPoints"
        class="line-recommended"
      />

      <!-- Future: Custom minutes (only distinct when != recommended) -->
      <polyline
        v-if="showCustomLine && customPoints"
        :points="customPoints"
        class="line-custom"
      />

      <!-- Today dot -->
      <circle
        v-if="todayVal !== null"
        :cx="todayX"
        :cy="yPos(todayVal)"
        r="5"
        class="today-dot"
      />

      <!-- X axis end labels -->
      <text v-if="hasMultiDayHistory" :x="PAD_L" :y="H - 5" class="axis-label axis-x-start">
        -{{ historySpanDays }}{{ t("engine.dayShort") }}
      </text>
      <text :x="W - PAD_R" :y="H - 5" class="axis-label axis-x-end">
        +{{ horizonDays }}{{ t("engine.dayShort") }}
      </text>
    </svg>

    <div class="chart-legend">
      <span class="legend-item">
        <i class="swatch swatch-rec" />
        {{ t("engine.legendRec", { min: forecast?.recommended_minutes ?? 20 }) }}
        <strong v-if="recEndLabel">{{ recEndLabel }}</strong>
      </span>
      <span v-if="showCustomLine" class="legend-item">
        <i class="swatch swatch-custom" />
        {{ t("engine.legendCustom", { min: forecast?.custom_minutes ?? 20 }) }}
        <strong v-if="customEndLabel">{{ customEndLabel }}</strong>
      </span>
      <span class="legend-item">
        <i class="swatch swatch-stop" />
        {{ t("engine.legendStop") }}
        <strong v-if="noStudyEndLabel">{{ noStudyEndLabel }}</strong>
      </span>
      <span v-if="recBandPoints" class="legend-item">
        <i class="swatch swatch-band" />
        {{ t("engine.confidenceBandLegend") }}
      </span>
    </div>
  </div>
</template>

<script setup>
import { computed } from "vue";
import { useI18n } from "@/shared/i18n";
import { formatContinuousCefr } from "../engineFormat.js";

const props = defineProps({
  history: { type: Array, default: () => [] },
  forecast: { type: Object, default: null },
  channel: { type: String, default: "listen" },
  horizonDays: { type: Number, default: 30 },
});

const { t } = useI18n();

const W = 560;
const H = 200;
const PAD_L = 38;
const PAD_R = 14;
const PAD_T = 22;
const PAD_B = 24;

const channelForecast = computed(() => {
  if (!props.forecast) return null;
  return props.channel === "speak" ? props.forecast.speak : props.forecast.listen;
});

function clipFuture(arr) {
  if (!Array.isArray(arr)) return [];
  return arr.filter((p) => p.day_offset >= 0 && p.day_offset <= props.horizonDays);
}

const clippedNoStudy = computed(() => clipFuture(channelForecast.value?.no_study));
const clippedRec = computed(() => clipFuture(channelForecast.value?.recommended));
const clippedCustom = computed(() => clipFuture(channelForecast.value?.custom));

const hasMultiDayHistory = computed(() => (props.history?.length || 0) >= 2);
const historySpanDays = computed(() =>
  Math.min(props.horizonDays, Math.max(1, (props.history?.length || 1) - 1)),
);

const allVals = computed(() => {
  const vals = [];
  for (const h of props.history || []) {
    vals.push(props.channel === "speak" ? h.speak_level_val : h.listen_level_val);
  }
  for (const p of [...clippedNoStudy.value, ...clippedRec.value, ...clippedCustom.value]) {
    vals.push(p.mean, p.p10, p.p90);
  }
  return vals.filter((v) => Number.isFinite(v));
});

const yRange = computed(() => {
  if (allVals.value.length === 0) return { min: 0, max: 1.5 };
  const rawMin = Math.min(...allVals.value);
  const rawMax = Math.max(...allVals.value);
  const span = Math.max(0.45, rawMax - rawMin);
  const pad = Math.max(0.14, span * 0.22);
  const min = Math.max(0, Math.floor((rawMin - pad) * 4) / 4);
  const max = Math.min(6, Math.max(min + 0.6, Math.ceil((rawMax + pad) * 4) / 4));
  return { min, max };
});

const yTicks = computed(() => {
  const { min, max } = yRange.value;
  const ticks = [];
  // Step by 0.5 CEFR levels (e.g. A1, A1+, A2, A2+...) when zoomed in
  const step = max - min <= 1.6 ? 0.5 : 1.0;
  const start = Math.ceil(min / step) * step;
  for (let v = start; v <= max + 0.01; v += step) {
    const rounded = Math.round(v * 2) / 2;
    const base = formatContinuousCefr(Math.min(5.99, Math.floor(rounded))).cefr;
    const isHalf = Math.abs(rounded - Math.floor(rounded) - 0.5) < 0.05;
    ticks.push({ val: rounded, label: isHalf ? `${base}+` : base });
  }
  if (ticks.length < 2) {
    ticks.push({ val: min, label: formatContinuousCefr(min).cefr });
    ticks.push({ val: max, label: formatContinuousCefr(max).cefr });
  }
  return ticks;
});

const plotW = W - PAD_L - PAD_R;
const plotH = H - PAD_T - PAD_B;
// Allocate more space to the future forecast when history has < 2 days
const todayX = computed(() =>
  PAD_L + plotW * (hasMultiDayHistory.value ? 0.36 : 0.12),
);

function yPos(val) {
  const { min, max } = yRange.value;
  const ratio = (val - min) / Math.max(0.1, max - min);
  return PAD_T + plotH * (1 - Math.max(0, Math.min(1, ratio)));
}

function xPast(dayOffset) {
  const span = Math.max(1, historySpanDays.value);
  const frac = 1 + dayOffset / span;
  return PAD_L + Math.max(0, Math.min(1, frac)) * (todayX.value - PAD_L);
}

function xFuture(dayOffset) {
  const frac = dayOffset / Math.max(1, props.horizonDays);
  return todayX.value + Math.max(0, Math.min(1, frac)) * (W - PAD_R - todayX.value);
}

const todayVal = computed(() => {
  if (clippedRec.value.length) return clippedRec.value[0].mean;
  const h = props.history;
  if (h?.length) {
    const last = h[h.length - 1];
    return props.channel === "speak" ? last.speak_level_val : last.listen_level_val;
  }
  return null;
});

const historyPoints = computed(() => {
  const h = props.history || [];
  if (h.length < 2) return "";
  const len = h.length;
  return h
    .map((item, idx) => {
      const offset = -(len - 1 - idx);
      const val = props.channel === "speak" ? item.speak_level_val : item.listen_level_val;
      return `${xPast(offset).toFixed(1)},${yPos(val).toFixed(1)}`;
    })
    .join(" ");
});

function curveToPolyline(arr) {
  if (!arr || arr.length === 0) return "";
  return arr
    .map((p) => `${xFuture(p.day_offset).toFixed(1)},${yPos(p.mean).toFixed(1)}`)
    .join(" ");
}

const noStudyPoints = computed(() => curveToPolyline(clippedNoStudy.value));
const recPoints = computed(() => curveToPolyline(clippedRec.value));
const customPoints = computed(() => curveToPolyline(clippedCustom.value));

const recBandPoints = computed(() => {
  const arr = clippedRec.value;
  if (!arr || arr.length < 2) return "";
  const upper = arr.map((p) => `${xFuture(p.day_offset).toFixed(1)},${yPos(p.p90).toFixed(1)}`);
  const lower = [...arr]
    .reverse()
    .map((p) => `${xFuture(p.day_offset).toFixed(1)},${yPos(p.p10).toFixed(1)}`);
  return [...upper, ...lower].join(" ");
});

const showCustomLine = computed(() => {
  if (!props.forecast) return false;
  return props.forecast.custom_minutes !== props.forecast.recommended_minutes;
});

function endLabel(arr) {
  if (!arr || arr.length === 0) return "";
  return formatContinuousCefr(arr[arr.length - 1].mean).label;
}

const recEndLabel = computed(() => endLabel(clippedRec.value));
const customEndLabel = computed(() => endLabel(clippedCustom.value));
const noStudyEndLabel = computed(() => endLabel(clippedNoStudy.value));
</script>

<style scoped>
.trend-chart-wrap {
  width: 100%;
}

.trend-svg {
  width: 100%;
  height: auto;
  display: block;
  overflow: visible;
}

.grid-line {
  stroke: var(--border);
  stroke-width: 1;
  stroke-dasharray: 2 3;
}

.today-line {
  stroke: var(--outline);
  stroke-width: 1.2;
  stroke-dasharray: 4 3;
}

.today-tag {
  font-size: 11.5px;
  fill: var(--text-light);
  text-anchor: middle;
  font-weight: 700;
}

.axis-label {
  font-size: 11.5px;
  fill: var(--text-light);
  font-weight: 600;
}

.axis-y {
  text-anchor: end;
}

.axis-x-start {
  text-anchor: start;
}

.axis-x-end {
  text-anchor: end;
}

.rec-band {
  fill: rgba(88, 204, 2, 0.14);
}

.line-history {
  fill: none;
  stroke: #374151;
  stroke-width: 2.4;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.line-recommended {
  fill: none;
  stroke: var(--green);
  stroke-width: 2.6;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.line-custom {
  fill: none;
  stroke: var(--blue);
  stroke-width: 2.4;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.line-no-study {
  fill: none;
  stroke: var(--red);
  stroke-width: 2;
  stroke-dasharray: 5 4;
  stroke-linecap: round;
}

.today-dot {
  fill: var(--white);
  stroke: var(--green);
  stroke-width: 2.5;
}

.chart-legend {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 14px;
  margin-top: 8px;
  font-size: 12px;
  color: var(--text-light);
}

.legend-item {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.legend-item strong {
  color: var(--text);
  font-weight: 700;
}

.swatch {
  display: inline-block;
  width: 12px;
  height: 3px;
  border-radius: 2px;
}

.swatch-rec {
  background: var(--green);
}

.swatch-custom {
  background: var(--blue);
}

.swatch-stop {
  background: var(--red);
}

.swatch-band {
  height: 8px;
  background: rgba(88, 204, 2, 0.25);
  border-radius: 2px;
}
</style>
