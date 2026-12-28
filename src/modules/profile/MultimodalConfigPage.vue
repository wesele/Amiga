<template>
  <div class="llm-config-page" :class="{ 'tv-content-pane': isTvLayoutMode }">
    <PageHeader :title="t('llm.multimodalTitle')" />

    <div class="config-body">
      <p class="intro">{{ t('llm.multimodalDesc') }}</p>

      <!-- Source toggle (Segmented Control) -->
      <div class="settings-card source-selector-card">
        <div class="field-group">
          <label class="field-label">{{ t('llm.source') }}</label>
          <div class="segmented-control" role="radiogroup" :aria-label="t('llm.source')">
            <label
              class="source-option"
              :class="{ selected: mode === 'builtin' }"
              tabindex="0"
              role="radio"
              :aria-checked="mode === 'builtin'"
              @keydown.enter.prevent="mode = 'builtin'; saveConfig()"
              @keydown.space.prevent="mode = 'builtin'; saveConfig()"
              @click="mode = 'builtin'; saveConfig()"
            >
              <input type="radio" name="mm-source" value="builtin" v-model="mode" @change="saveConfig" class="source-radio" tabindex="-1" />
              <span class="source-title">{{ t('llm.builtin') }}</span>
            </label>
            <label
              class="source-option"
              :class="{ selected: mode === 'custom' }"
              tabindex="0"
              role="radio"
              :aria-checked="mode === 'custom'"
              @keydown.enter.prevent="mode = 'custom'; saveConfig()"
              @keydown.space.prevent="mode = 'custom'; saveConfig()"
              @click="mode = 'custom'; saveConfig()"
            >
              <input type="radio" name="mm-source" value="custom" v-model="mode" @change="saveConfig" class="source-radio" tabindex="-1" />
              <span class="source-title">{{ t('llm.custom') }}</span>
            </label>
          </div>
        </div>
      </div>

      <template v-if="mode === 'builtin'">
        <div class="notice-card">
          <div class="notice-icon">!</div>
          <div class="notice-text">{{ t('llm.multimodalBuiltinNotice') }}</div>
        </div>
      </template>

      <template v-else>
        <div class="settings-card custom-fields-card">
          <div class="field-group">
            <div class="key-pool-header">
              <label class="field-label key-pool-title">{{ t('llm.keyPoolLabel') }}</label>
              <button type="button" class="btn-add-key" @click="addKeyEntry">
                + {{ t('llm.addKey') }}
              </button>
            </div>
            <p class="key-pool-hint">{{ t('llm.keyPoolHint') }}</p>

            <div class="key-pool-list">
              <div
                v-for="(entry, idx) in keyEntries"
                :key="entry.id"
                class="key-entry-card"
              >
                <div class="key-entry-top">
                  <input
                    v-model="entry.label"
                    @change="saveConfig"
                    type="text"
                    class="field-input key-label-input"
                    :placeholder="t('llm.projectLabelPlaceholder')"
                  />
                  <label class="tpm-limit-box">
                    <span class="tpm-limit-label">{{ t('llm.tpmLimitLabel') }}</span>
                    <input
                      v-model.number="entry.tpm_limit"
                      @change="onTpmLimitChange(entry)"
                      type="number"
                      min="1000"
                      step="1000"
                      class="field-input tpm-limit-input"
                    />
                  </label>
                  <button
                    v-if="keyEntries.length > 1"
                    type="button"
                    class="btn-remove-key"
                    @click="removeKeyEntry(idx)"
                  >
                    {{ t('llm.removeKey') }}
                  </button>
                </div>

                <div class="api-key-wrapper">
                  <input
                    :type="entry.showKey ? 'text' : 'password'"
                    v-model="entry.api_key"
                    @change="onApiParamsChange"
                    class="field-input"
                    placeholder="AIza..."
                  />
                  <button class="toggle-key-btn" @click="entry.showKey = !entry.showKey" type="button">
                    <svg v-if="!entry.showKey" viewBox="0 0 24 24" width="20" height="20" fill="currentColor">
                      <path d="M12 6.5c2.76 0 5 2.24 5 5 0 .51-.1 1-.24 1.46l3.06 3.06c1.39-1.23 2.49-2.77 3.18-4.53C21.27 7.11 17 4 12 4c-1.27 0-2.49.2-3.64.57l2.17 2.17c.47-.14.96-.24 1.47-.24zM2.71 3.16a.996.996 0 000 1.41l1.97 1.97A11.892 11.892 0 001 11.5C2.73 15.89 7 19 12 19c1.52 0 2.97-.3 4.31-.82l2.72 2.72a.996.996 0 101.41-1.41L4.13 3.16c-.39-.39-1.03-.39-1.42 0zM12 16.5c-2.76 0-5-2.24-5-5 0-.77.18-1.5.49-2.15l1.67 1.67C9 11.33 9 11.66 9 12c0 1.66 1.34 3 3 3 .34 0 .67 0 .98-.15l1.67 1.67c-.65.31-1.38.48-2.15.48z"/>
                    </svg>
                    <svg v-else viewBox="0 0 24 24" width="20" height="20" fill="currentColor">
                      <path d="M12 4.5C7 4.5 2.73 7.61 1 12c1.73 4.39 6 7.5 11 7.5s9.27-3.11 11-7.5c-1.73-4.39-6-7.5-11-7.5zM12 17c-2.76 0-5-2.24-5-5s2.24-5 5-5 5 2.24 5 5-2.24 5-5 5zm0-8c-1.66 0-3 1.34-3 3s1.34 3 3 3 3-1.34 3-3-1.34-3-3-3z"/>
                    </svg>
                  </button>
                </div>

                <div v-if="entry.api_key.trim()" class="key-tpm-meter">
                  <div class="key-tpm-meta">
                    <span>{{ formatTpmLabel(entry) }}</span>
                    <span v-if="keyStatus(entry).coolingDown" class="tpm-badge warn">
                      {{ t('llm.tpmCooldownBadge', { seconds: Math.max(1, Math.ceil(keyStatus(entry).cooldownRemainingMs / 1000)) }) }}
                    </span>
                    <span v-else-if="keyStatus(entry).overThreshold" class="tpm-badge warn">
                      {{ t('llm.tpmThresholdWarn') }}
                    </span>
                  </div>
                  <div class="key-tpm-bar-track">
                    <div
                      class="key-tpm-bar-fill"
                      :class="{ warn: keyStatus(entry).overThreshold || keyStatus(entry).coolingDown }"
                      :style="{ width: Math.min(100, Math.round(keyStatus(entry).ratio * 100)) + '%' }"
                    />
                  </div>
                </div>
              </div>
            </div>
          </div>
          <div class="field-group">
            <label class="field-label">{{ t('llm.baseUrl') }}</label>
            <input v-model="baseUrl" @change="onApiParamsChange" type="text" class="field-input" placeholder="https://generativelanguage.googleapis.com" />
          </div>
          <div class="field-group">
            <label class="field-label">{{ t('llm.model') }}</label>
            <div class="model-input-wrapper">
              <input v-model="modelName" @change="saveConfig" list="multimodal-model-options" type="text" class="field-input" :placeholder="GEMINI_4_LIVE_MODEL" />
              <button class="fetch-models-btn" @click="loadModels" type="button" :disabled="fetchingModels">
                <span v-if="fetchingModels" class="btn-spinner" />
                <svg v-else viewBox="0 0 24 24" width="18" height="18" fill="currentColor">
                  <path d="M19 8l-4 4h3c0 3.31-2.69 6-6 6-1.01 0-1.97-.25-2.8-.7l-1.46 1.46C8.97 19.54 10.43 20 12 20c4.42 0 8-3.58 8-8h3l-4-4zM6 12c0-3.31 2.69-6 6-6 1.01 0 1.97.25 2.8.7l1.46-1.46C15.03 4.46 13.57 4 12 4c-4.42 0-8 3.58-8 8H1l4 4 4-4H6z"/>
                </svg>
              </button>
            </div>
            <datalist id="multimodal-model-options">
              <option v-for="m in modelList" :key="m" :value="m" />
            </datalist>
          </div>
        </div>
      </template>

      <!-- Global Reading Default Voice Card -->
      <div class="settings-card voice-selector-card">
        <div class="field-group">
          <div class="voice-header">
            <div>
              <label class="field-label voice-label">{{ t('llm.readingVoiceLabel') }}</label>
              <p class="voice-desc">{{ t('llm.readingVoiceDesc') }}</p>
            </div>
            <button
              type="button"
              class="btn-voice-test"
              :class="{ active: voiceTesting || voicePlaying }"
              @click="toggleVoiceTest"
            >
              <span v-if="voiceTesting && !voicePlaying" class="test-spinner" />
              <span v-else class="voice-icon">{{ voicePlaying ? '⏹' : '🔊' }}</span>
              <span>
                {{
                  voicePlaying
                    ? t('llm.stopVoiceTest')
                    : voiceTesting
                    ? t('llm.testingVoice')
                    : t('llm.testVoice')
                }}
              </span>
            </button>
          </div>

          <div class="voice-options-grid" role="radiogroup" :aria-label="t('llm.readingVoiceLabel')">
            <button
              v-for="voice in voiceOptions"
              :key="voice.id"
              type="button"
              role="radio"
              :aria-checked="selectedVoice === voice.id"
              class="voice-chip"
              :class="{ selected: selectedVoice === voice.id, 'is-hidden-voice': voice.hidden }"
              @click="selectVoice(voice.id)"
            >
              <span class="voice-chip-name">{{ voice.name }}</span>
              <span v-if="voice.hidden" class="voice-hidden-badge">{{ t('llm.hiddenVoiceTag') }}</span>
            </button>
          </div>
        </div>
      </div>

      <!-- Action buttons -->
      <div class="action-buttons">
        <button class="btn-test" :disabled="testing" @click="testConnection">
          <span v-if="testing" class="test-spinner" />
          <span>{{ testing ? t('llm.testing') : t('llm.test') }}</span>
        </button>
      </div>

      <div v-if="testResult" class="test-result" :class="testResult">
        {{ testResult === 'ok' ? t('llm.testOk') : t('llm.testFail') }}
      </div>
      <div v-if="error" class="error-banner">{{ error }}</div>

      <transition name="fade">
        <div v-if="saved" class="save-toast">{{ savedMessage }}</div>
      </transition>
    </div>

    <!-- Metrics Alert Modal -->
    <ConfirmDialog
      :show="showMetricsModal"
      :title="t('llm.testMetrics')"
      :message="metricsMessage"
      alert-only
      @confirm="showMetricsModal = false"
    />
  </div>
</template>

<script setup>
import { ref, onMounted, onBeforeUnmount } from "vue";
import PageHeader from "@/shared/components/PageHeader.vue";
import ConfirmDialog from "@/shared/components/ConfirmDialog.vue";
import {
  getCurrentUser,
  getMultimodalConfig,
  getSetting,
  saveMultimodalConfig,
  testMultimodalConnection,
  saveSetting,
  fetchModels,
} from "@/shared/api.js";
import { GEMINI_4_LIVE_MODEL, testGeminiLiveConnection } from "@/modules/speaking/useGeminiLiveSession.js";
import {
  DEFAULT_GEMINI_LIVE_TPM_LIMIT,
  GEMINI_LIVE_API_KEYS_SETTING,
  getGeminiLiveKeyStatus,
  normalizeGeminiLiveKeys,
  subscribeGeminiLiveTpm,
} from "@/shared/geminiLiveKeyPool.js";
import {
  GEMINI_LIVE_TTS_VOICE,
  GEMINI_LIVE_VOICE_OPTIONS,
  loadGeminiLiveVoiceSetting,
  previewGeminiLiveVoice,
  saveGeminiLiveVoiceSetting,
  stopSpeech,
} from "@/shared/speechTts.js";
import { useI18n } from "@/shared/i18n";
import { isTvLayoutMode } from "@/shared/appMode.js";

const { t } = useI18n();
const mode = ref("builtin");
const baseUrl = ref("https://generativelanguage.googleapis.com");
const modelName = ref(GEMINI_4_LIVE_MODEL);
const builtin = ref({ baseUrl: "", apiKey: "", model: "" });
const keyEntries = ref([createBlankKeyEntry(1)]);
const tpmTick = ref(Date.now());
let unsubscribeTpm = null;
let tpmTimer = null;
const testing = ref(false);

function createBlankKeyEntry(index = 1) {
  return {
    id: `key-${Date.now()}-${index}`,
    label: "",
    api_key: "",
    tpm_limit: DEFAULT_GEMINI_LIVE_TPM_LIMIT,
    showKey: false,
  };
}

function validKeyPoolEntries() {
  return normalizeGeminiLiveKeys(
    keyEntries.value.map((item) => ({
      id: item.id,
      label: item.label,
      api_key: item.api_key,
      tpm_limit: item.tpm_limit,
    }))
  );
}

function primaryApiKey() {
  return validKeyPoolEntries()[0]?.api_key || "";
}

function addKeyEntry() {
  keyEntries.value.push(createBlankKeyEntry(keyEntries.value.length + 1));
}

async function removeKeyEntry(idx) {
  if (keyEntries.value.length <= 1) return;
  keyEntries.value.splice(idx, 1);
  await saveConfig();
}

async function onTpmLimitChange(entry) {
  const num = Number(entry.tpm_limit);
  if (!Number.isFinite(num) || num < 1000) {
    entry.tpm_limit = DEFAULT_GEMINI_LIVE_TPM_LIMIT;
  } else {
    entry.tpm_limit = Math.round(num);
  }
  await saveConfig();
}

function keyStatus(entry) {
  return getGeminiLiveKeyStatus(entry, tpmTick.value);
}

function formatTpmLabel(entry) {
  const st = keyStatus(entry);
  const percent = Math.round(st.ratio * 100);
  return t("llm.tpmUsageBadge", { tpm: st.tpm, limit: st.limit, percent });
}
const testResult = ref(null);
const saved = ref(false);
const savedMessage = ref("");
const error = ref("");

const voiceOptions = GEMINI_LIVE_VOICE_OPTIONS;
const selectedVoice = ref(GEMINI_LIVE_TTS_VOICE);
const voiceTesting = ref(false);
const voicePlaying = ref(false);
const targetLang = ref("es");

const showMetricsModal = ref(false);
const metricsMessage = ref("");

const liveModelOptions = [
  GEMINI_4_LIVE_MODEL,
  "gemini-3.8-live",
  "gemini-3.8-live-extended-thinking",
  "gemini-3.1-flash-live-preview",
];
const modelList = ref(liveModelOptions);
const fetchingModels = ref(false);

async function loadModels() {
  const trimmedUrl = (baseUrl.value || "").trim();
  const trimmedKey = primaryApiKey();

  if (!trimmedUrl || !trimmedKey) {
    error.value = t("llm.fetchModelsEmpty");
    return;
  }
  fetchingModels.value = true;
  error.value = "";
  try {
    const list = await fetchModels(trimmedUrl, trimmedKey);
    const fetched = Array.isArray(list) ? list : [];
    modelList.value = [...new Set([...liveModelOptions, ...fetched])];
  } catch (e) {
    console.error("Failed to load multimodal models list:", e);
    error.value = t("llm.fetchModelsFail") + ": " + (e.message || e);
  } finally {
    fetchingModels.value = false;
  }
}

async function onApiParamsChange() {
  await saveConfig();
  await loadModels();
}

onMounted(async () => {
  unsubscribeTpm = subscribeGeminiLiveTpm(() => {
    tpmTick.value = Date.now();
  });
  tpmTimer = setInterval(() => {
    tpmTick.value = Date.now();
  }, 2000);
  try {
    const [config, savedVoice, user, savedPoolRaw] = await Promise.all([
      getMultimodalConfig(),
      loadGeminiLiveVoiceSetting(),
      getCurrentUser().catch(() => null),
      getSetting(GEMINI_LIVE_API_KEYS_SETTING).catch(() => null),
    ]);
    selectedVoice.value = savedVoice || GEMINI_LIVE_TTS_VOICE;
    if (user && user.target_language) {
      targetLang.value = user.target_language;
    }
    mode.value = config.mode || "builtin";
    if (config.builtin) {
      builtin.value = {
        baseUrl: config.builtin.base_url || "",
        apiKey: config.builtin.api_key || "",
        model: config.builtin.model || "",
      };
    }
    if (config.custom) {
      baseUrl.value = config.custom.base_url || "https://generativelanguage.googleapis.com";
      modelName.value = config.custom.model || GEMINI_4_LIVE_MODEL;
    }
    const hydratedPool = normalizeGeminiLiveKeys(
      config.custom_api_keys?.length ? config.custom_api_keys : savedPoolRaw,
      config.custom?.api_key || ""
    );
    if (hydratedPool.length > 0) {
      keyEntries.value = hydratedPool.map((item) => ({
        ...item,
        showKey: false,
      }));
    }
    if (primaryApiKey() && baseUrl.value) {
      loadModels();
    }
    
    // UI Automated testing hook for screenshot generation
    const urlParams = new URLSearchParams(window.location.search);
    const testStep = urlParams.get("test_step");
    if (testStep) {
      setTimeout(async () => {
        if (testStep === "custom") {
          mode.value = "custom";
        } else if (testStep === "complete") {
          mode.value = "custom";
          keyEntries.value = [
            {
              id: "test-1",
              label: "Project A",
              api_key: "sk-mock-key-123456",
              tpm_limit: DEFAULT_GEMINI_LIVE_TPM_LIMIT,
              showKey: false,
            },
          ];
          baseUrl.value = "https://generativelanguage.googleapis.com";
          await loadModels();
          modelName.value = GEMINI_4_LIVE_MODEL;
        } else if (testStep === "test_metrics") {
          mode.value = "custom";
          keyEntries.value = [
            {
              id: "test-1",
              label: "Project A",
              api_key: "sk-mock-key-123456",
              tpm_limit: DEFAULT_GEMINI_LIVE_TPM_LIMIT,
              showKey: false,
            },
          ];
          baseUrl.value = "https://generativelanguage.googleapis.com";
          modelName.value = GEMINI_4_LIVE_MODEL;
          testConnection();
        }
      }, 500);
    }
  } catch (e) {
    console.error("Failed to load multimodal config:", e);
  }
});

onBeforeUnmount(() => {
  unsubscribeTpm?.();
  unsubscribeTpm = null;
  if (tpmTimer) {
    clearInterval(tpmTimer);
    tpmTimer = null;
  }
  if (voiceTesting.value || voicePlaying.value) {
    stopSpeech();
  }
});

async function selectVoice(voiceId) {
  error.value = "";
  saved.value = false;
  try {
    const next = await saveGeminiLiveVoiceSetting(voiceId);
    selectedVoice.value = next;
    savedMessage.value = t("llm.voiceSaved", { voice: next });
    saved.value = true;
    setTimeout(() => {
      saved.value = false;
    }, 2500);
  } catch (e) {
    console.error("Failed to save reading voice:", e);
    error.value = t("llm.saveFail");
  }
}

function toggleVoiceTest() {
  if (voiceTesting.value || voicePlaying.value) {
    stopSpeech();
    voiceTesting.value = false;
    voicePlaying.value = false;
    return;
  }

  error.value = "";
  const cfg = currentConfig();
  voiceTesting.value = true;
  voicePlaying.value = false;

  const started = previewGeminiLiveVoice({
    voiceName: selectedVoice.value,
    lang: targetLang.value || "es",
    config: cfg,
    onStart: () => {
      voiceTesting.value = false;
      voicePlaying.value = true;
    },
    onEnd: () => {
      voiceTesting.value = false;
      voicePlaying.value = false;
    },
    onError: (err) => {
      voiceTesting.value = false;
      voicePlaying.value = false;
      error.value = t("llm.voiceTestFail") + (err?.message ? ` (${err.message})` : "");
    },
  });

  if (!started) {
    voiceTesting.value = false;
    voicePlaying.value = false;
  }
}

function currentConfig() {
  if (mode.value === "builtin") {
    return {
      api_key: (builtin.value.apiKey || "").trim(),
      base_url: (builtin.value.baseUrl || "").trim(),
      model: (builtin.value.model || "").trim(),
    };
  }
  const pool = validKeyPoolEntries();
  return {
    api_key: pool[0]?.api_key || "",
    api_keys: pool,
    base_url: (baseUrl.value || "").trim(),
    model: (modelName.value || "").trim(),
  };
}

async function saveConfig() {
  saved.value = false;
  error.value = "";
  try {
    await saveSetting("multimodal_mode", mode.value);
    if (mode.value === "custom") {
      const pool = validKeyPoolEntries();
      await saveSetting(GEMINI_LIVE_API_KEYS_SETTING, JSON.stringify(pool));
      const cfg = {
        api_key: pool[0]?.api_key || "",
        base_url: (baseUrl.value || "").trim(),
        model: (modelName.value || "").trim(),
      };
      await saveMultimodalConfig(cfg);
      if (!cfg.api_key || !cfg.base_url || !cfg.model) {
        error.value = t("llm.configEmpty");
      } else {
        error.value = "";
        savedMessage.value = t("llm.saved");
        saved.value = true;
        setTimeout(() => { saved.value = false; }, 2500);
      }
    } else {
      savedMessage.value = t("llm.savedBuiltin");
      saved.value = true;
      setTimeout(() => { saved.value = false; }, 2500);
    }
  } catch (e) {
    console.error("Failed to save multimodal config:", e);
    error.value = t("llm.saveFail");
  }
}

async function testConnection() {
  if (mode.value === "custom" && (!primaryApiKey() || !baseUrl.value || !modelName.value)) {
    testResult.value = "fail";
    return;
  }
  testing.value = true;
  testResult.value = null;
  error.value = "";
  try {
    const cfg = currentConfig();
    let result = null;
    const modelStr = cfg.model || "";
    const baseUrlStr = cfg.base_url || "";
    const isGemini4Live = modelStr.replace(/^models\//, "") === GEMINI_4_LIVE_MODEL;
    if (modelStr.includes("live") || baseUrlStr.includes("generativelanguage.googleapis.com")) {
      const wsResult = await testGeminiLiveConnection(cfg, { timeoutMs: 10000 });
      if (isGemini4Live || wsResult?.success) {
        result = wsResult;
      } else {
        try {
          result = await testMultimodalConnection(cfg);
        } catch (fallbackErr) {
          result = {
            success: false,
            message: wsResult?.message || fallbackErr?.message || String(fallbackErr),
          };
        }
        if (result && !result.success && wsResult?.message && !result.message) {
          result.message = wsResult.message;
        }
      }
    } else {
      result = await testMultimodalConnection(cfg);
    }

    if (result && result.success) {
      testResult.value = "ok";
      const ttftVal = result.time_to_first_token_ms ?? 0;
      const thinkSpeedVal = result.thinking_speed ?? 0;
      const decodeSpeedVal = result.decode_speed ?? 0;
      const thinkTokensVal = result.thinking_tokens ?? 0;
      const completionTokensVal = result.completion_tokens ?? 0;
      metricsMessage.value = `${t('llm.ttft')}: ${ttftVal} ms\n` +
                             `${t('llm.thinkingSpeed')}: ${thinkSpeedVal.toFixed(1)} tokens/s\n` +
                             `${t('llm.decodeSpeed')}: ${decodeSpeedVal.toFixed(1)} tokens/s\n` +
                             `${t('llm.thinkingTokens')}: ${thinkTokensVal} tokens\n` +
                             `${t('llm.completionTokens')}: ${completionTokensVal} tokens`;
      showMetricsModal.value = true;
    } else {
      testResult.value = "fail";
      if (result && result.message) {
        error.value = result.message;
      }
    }
  } catch (err) {
    testResult.value = "fail";
    if (err && err.message) {
      error.value = err.message;
    }
  } finally {
    testing.value = false;
  }
}
</script>

<style scoped>
.llm-config-page {
  min-height: 100%;
  background: var(--bg);
  padding-bottom: 24px;
}
.config-body { padding: 12px; }
.intro {
  margin: 0 0 12px;
  font-size: 12px;
  line-height: 1.4;
  color: var(--text-light);
}
.settings-card {
  background: var(--surface);
  border-radius: var(--radius-md);
  overflow: visible;
  margin-bottom: 12px;
}
.field-group { padding: 10px 14px; }
.field-label {
  display: block;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-lighter);
  margin-bottom: 6px;
}
.field-input {
  width: 100%;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  font-size: 14px;
  color: var(--text);
  background: var(--bg);
  outline: none;
  font-family: inherit;
  box-sizing: border-box;
}

/* Segmented Control */
.segmented-control {
  display: flex;
  background: var(--bg);
  border-radius: var(--radius-sm);
  padding: 3px;
  border: 1px solid var(--border);
  gap: 2px;
}
.source-option {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 8px 12px;
  cursor: pointer;
  border-radius: calc(var(--radius-sm) - 2px);
  transition: all var(--transition);
  outline: none;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-lighter);
  position: relative;
  user-select: none;
}
.source-option:hover {
  background: var(--surface-variant);
}
.source-option.selected {
  background: var(--surface);
  color: var(--blue);
  box-shadow: 0 1px 3px rgba(0,0,0,0.08);
}
.source-option:focus-visible,
.btn-test:focus-visible,
.btn-save:focus-visible,
.btn-voice-test:focus-visible,
.btn-add-key:focus-visible,
.btn-remove-key:focus-visible,
.voice-chip:focus-visible,
.field-input:focus-visible {
  z-index: 2;
  outline: 3px solid var(--blue) !important;
  outline-offset: 2px;
  box-shadow: 0 0 0 4px rgba(28, 176, 246, 0.2) !important;
  transform: none !important;
}
.source-option:focus-visible {
  background: var(--green-bg);
  outline-offset: -3px;
  box-shadow: inset 0 0 0 1px rgba(28, 176, 246, 0.22) !important;
}
.source-radio {
  position: absolute;
  opacity: 0;
  width: 0;
  height: 0;
  pointer-events: none;
}
.source-title {
  font-size: 14px;
  font-weight: 500;
}

/* Notice card */
.notice-card {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 12px;
  background: #fff7e6;
  color: #8a5a00;
  border-radius: var(--radius-sm);
  margin-bottom: 12px;
  font-size: 12px;
  line-height: 1.4;
  border: 1px solid #ffe58f;
}
.notice-icon {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  border-radius: 50%;
  background: #ffa940;
  color: #fff;
  font-weight: 700;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
}
.notice-text {
  flex: 1;
}

/* Model input + fetch button */
.model-input-wrapper {
  display: flex;
  gap: 0;
}
.model-input-wrapper .field-input {
  border-top-right-radius: 0;
  border-bottom-right-radius: 0;
  border-right: none;
}
.fetch-models-btn {
  width: 40px;
  border: 1px solid var(--border);
  border-left: none;
  border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
  background: var(--bg);
  color: var(--text-lighter);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background var(--transition), color var(--transition);
  flex-shrink: 0;
}
.fetch-models-btn:hover {
  background: var(--border);
  color: var(--blue);
}
.fetch-models-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.btn-spinner {
  width: 16px;
  height: 16px;
  border: 2px solid var(--border);
  border-top-color: var(--blue);
  border-radius: 50%;
  animation: test-spin 0.8s linear infinite;
}

/* API key input + toggle */
.api-key-wrapper {
  display: flex;
  gap: 0;
}
.api-key-wrapper .field-input {
  border-top-right-radius: 0;
  border-bottom-right-radius: 0;
  border-right: none;
}
.toggle-key-btn {
  width: 40px;
  border: 1px solid var(--border);
  border-left: none;
  border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
  background: var(--bg);
  color: var(--text-lighter);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background var(--transition), color var(--transition);
  flex-shrink: 0;
}
.toggle-key-btn:hover {
  background: var(--surface-variant);
  color: var(--text);
}

/* Multi-key pool */
.key-pool-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 4px;
}
.key-pool-title {
  margin-bottom: 0;
}
.key-pool-hint {
  margin: 0 0 10px;
  font-size: 11px;
  line-height: 1.4;
  color: var(--text-light);
}
.btn-add-key {
  padding: 4px 10px;
  border-radius: 999px;
  border: 1px solid var(--blue);
  background: var(--surface);
  color: var(--blue);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  font-family: inherit;
}
.btn-add-key:hover {
  background: #e8f0fe;
}
.key-pool-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.key-entry-card {
  padding: 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface-variant, var(--bg));
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.key-entry-top {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.key-label-input {
  flex: 1;
  min-width: 110px;
  padding: 6px 10px;
  font-size: 13px;
}
.tpm-limit-box {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  color: var(--text-light);
}
.tpm-limit-input {
  width: 82px;
  padding: 6px 8px;
  font-size: 12px;
}
.btn-remove-key {
  padding: 6px 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--surface);
  color: var(--red, #d73a49);
  font-size: 12px;
  cursor: pointer;
  font-family: inherit;
}
.key-tpm-meter {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.key-tpm-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  color: var(--text-light);
}
.tpm-badge.warn {
  color: #ad6800;
  font-weight: 600;
}
.key-tpm-bar-track {
  height: 5px;
  border-radius: 999px;
  background: var(--border);
  overflow: hidden;
}
.key-tpm-bar-fill {
  height: 100%;
  background: var(--blue);
  transition: width 0.25s ease;
}
.key-tpm-bar-fill.warn {
  background: #fa8c16;
}

/* Voice selector card */
.voice-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 10px;
}
.voice-label {
  margin-bottom: 2px;
}
.voice-desc {
  margin: 0;
  font-size: 11px;
  line-height: 1.35;
  color: var(--text-light);
}
.btn-voice-test {
  flex-shrink: 0;
  height: 32px;
  padding: 0 12px;
  border: 1px solid var(--blue);
  border-radius: 999px;
  background: var(--surface);
  color: var(--blue);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  transition: all var(--transition);
  font-family: inherit;
}
.btn-voice-test:hover {
  background: #e8f0fe;
}
.btn-voice-test.active {
  background: var(--blue);
  color: #fff;
}
.btn-voice-test.active .test-spinner {
  border-color: #fff;
  border-top-color: transparent;
}
.voice-icon {
  font-size: 12px;
  line-height: 1;
}
.voice-options-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(105px, 1fr));
  gap: 8px;
}
.voice-chip {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg);
  color: var(--text);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: all var(--transition);
  font-family: inherit;
}
.voice-chip:hover {
  background: var(--surface-variant);
}
.voice-chip.selected {
  border-color: var(--blue);
  background: #e8f0fe;
  color: var(--blue);
  font-weight: 600;
}
.voice-hidden-badge {
  font-size: 10px;
  font-weight: 700;
  padding: 1px 5px;
  border-radius: 999px;
  background: #fff1b8;
  color: #ad6800;
  border: 1px solid #ffd666;
  line-height: 1.2;
}

/* Action buttons */
.action-buttons {
  display: flex;
  gap: 12px;
  margin-top: 14px;
  margin-bottom: 10px;
}

/* Test button */
.btn-test {
  flex: 1;
  height: 42px;
  border: 1px solid var(--blue);
  border-radius: var(--radius-md);
  background: var(--surface);
  color: var(--blue);
  font-size: 14px;
  font-weight: 600;
  cursor: pointer;
  transition: all var(--transition);
  font-family: inherit;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  box-sizing: border-box;
}
.btn-test:hover:not(:disabled) {
  background: #e8f0fe;
}
.btn-test:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.test-spinner {
  width: 14px;
  height: 14px;
  border: 2px solid var(--blue);
  border-top-color: transparent;
  border-radius: 50%;
  animation: spin 0.6s linear infinite;
}
@keyframes spin { to { transform: rotate(360deg); } }
.test-result {
  text-align: center;
  padding: 8px;
  border-radius: var(--radius-sm);
  font-size: 13px;
  font-weight: 500;
  margin-bottom: 10px;
}
.test-result.ok { background: #e6ffed; color: #1a7f37; }
.test-result.fail { background: #ffeef0; color: #d73a49; }

/* Save button */
.btn-save {
  flex: 1;
  height: 42px;
  border: none;
  border-radius: var(--radius-md);
  background: var(--green);
  color: #fff;
  font-size: 14px;
  font-weight: 700;
  cursor: pointer;
  transition: background var(--transition);
  font-family: inherit;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  box-sizing: border-box;
}
.btn-save:hover {
  background: var(--green-hover);
}

.error-banner {
  margin-bottom: 10px;
  padding: 8px 12px;
  background: var(--red-bg);
  color: var(--red);
  border-radius: var(--radius-sm);
  font-size: 12px;
}
.save-toast {
  text-align: center;
  padding: 10px;
  margin-top: 10px;
  background: #e6ffed;
  color: #1a7f37;
  border-radius: var(--radius-sm);
  font-size: 13px;
}
</style>
