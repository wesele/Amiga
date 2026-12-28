import { getMultimodalConfig, leScoreSpeech } from "@/shared/api.js";
import { getActiveMultimodalConfig } from "@/shared/speechTts.js";
import {
  buildGeminiLiveWsUrl,
  float32ToPcm16Base64,
} from "@/modules/speaking/useGeminiLiveSession.js";
import {
  formatGeminiLiveQuotaWaitMessage,
  isGeminiLiveRateLimitError,
  markGeminiLiveKeyRateLimited,
  recordGeminiLiveUsage,
  resolveGeminiLiveKeyPool,
  selectGeminiLiveKey,
} from "@/shared/geminiLiveKeyPool.js";

const DEFAULT_LIVE_MODEL = "gemini-4-live";
const TARGET_SAMPLE_RATE = 16000;
const CHUNK_SAMPLES = 4096; // 256ms at 16kHz
const LEADING_SILENCE_SAMPLES = 1600; // 100ms leading silence
const TRAILING_SILENCE_SAMPLES = 4800; // 300ms trailing silence
const MIN_AUDIBLE_PEAK = 0.0005;
const DEFAULT_TIMEOUT_MS = 35000;
const DEFAULT_NUDGE_DELAY_MS = 10000;
const TOOL_NAME = "submit_speech_score";

/**
 * Checks whether the active multimodal configuration should use Gemini Live
 * WebSocket (`BidiGenerateContent`) for speech scoring.
 *
 * @param {any} config
 * @returns {boolean}
 */
export function isGeminiLiveSpeechEvalConfigured(config) {
  const active = getActiveMultimodalConfig(config);
  if (!active) return false;

  const provider = String(active.provider || "").trim().toLowerCase();
  if (provider && provider !== "gemini") return false;

  const rawModel = String(active.model || active.live_model || "").trim();
  const normalizedModel = rawModel.toLowerCase().replace(/^models\//, "");
  if (!normalizedModel.includes("live")) return false;

  const baseUrl = String(active.base_url || active.baseUrl || active.live_base_url || "").trim();
  const pool = resolveGeminiLiveKeyPool(config);
  const apiKey = String(active.api_key || active.apiKey || active.live_api_key || "").trim();
  const effectiveKey = pool[0]?.api_key || apiKey;

  if (!effectiveKey) return false;
  if (
    effectiveKey.startsWith("nvapi-") &&
    (!baseUrl || baseUrl.includes("generativelanguage.googleapis.com"))
  ) {
    return false;
  }

  return true;
}

/**
 * Builds the evaluator system instruction for Gemini Live.
 */
export function buildSpeechEvalSystemInstruction({
  taskType = "situational_qa",
  targetTextEs = "",
  promptZh = "",
  cefrLevel = "A1",
} = {}) {
  const taskSection =
    taskType === "shadowing"
      ? `Task type: Shadowing (CEFR ${cefrLevel}).\nTarget Spanish sentence: "${targetTextEs}"\nChinese reference: ${promptZh}\nEvaluate pronunciation accuracy, stress, rhythm/fluency, and how closely the learner reproduced the target sentence.`
      : `Task type: Situational Spanish Q&A (CEFR ${cefrLevel}).\nAI question: "${targetTextEs}"\nScenario requirement: ${promptZh}\nEvaluate communicative relevance, grammar accuracy, pronunciation clarity, and fluency.`;

  return [
    "You are an expert Spanish CEFR speaking examiner.",
    taskSection,
    "",
    "Instructions:",
    "1. Listen carefully to the learner's Spanish audio recording.",
    `2. Immediately call the tool \`${TOOL_NAME}\` exactly once with:`,
    "   - transcript: verbatim transcription of what the learner actually spoke in Spanish (transcribe best-effort even with beginner pronunciation or accent; only return empty string if the audio is completely silent or pure background noise with no speech).",
    "   - pronunciation_score: integer 0-100.",
    "   - fluency_score: integer 0-100.",
    "   - relevance_score: integer 0-100.",
    "   - feedback_zh: concise Chinese feedback (1-2 sentences) with concrete improvement tips.",
    "   - improved_example_es: a natural, idiomatic Spanish example sentence.",
    "3. Do NOT converse with the learner or ask follow-up questions. Calling the tool is mandatory.",
  ].join("\n");
}

/**
 * Builds the BidiGenerateContent setup payload for Gemini Live speech evaluation.
 * Follows Gemini 3.8 / 4 Live constraints (AUDIO modality, no unsupported flags).
 */
export function buildSpeechEvalSetupPayload({
  model = DEFAULT_LIVE_MODEL,
  systemInstruction = "",
} = {}) {
  const rawModel = String(model || DEFAULT_LIVE_MODEL).trim() || DEFAULT_LIVE_MODEL;
  const normalizedModel = rawModel.startsWith("models/") ? rawModel : `models/${rawModel}`;

  return {
    setup: {
      model: normalizedModel,
      generationConfig: {
        responseModalities: ["AUDIO"],
        speechConfig: {
          voiceConfig: {
            prebuiltVoiceConfig: {
              voiceName: "Aoede",
            },
          },
        },
      },
      ...(systemInstruction
        ? { systemInstruction: { parts: [{ text: systemInstruction }] } }
        : {}),
      inputAudioTranscription: {},
      outputAudioTranscription: {},
      realtimeInputConfig: {
        automaticActivityDetection: {
          disabled: true,
        },
      },
      tools: [
        {
          functionDeclarations: [
            {
              name: TOOL_NAME,
              behavior: "NON_BLOCKING",
              description:
                "Submit the structured CEFR speaking evaluation for the learner's Spanish recording.",
              parameters: {
                type: "OBJECT",
                properties: {
                  transcript: {
                    type: "STRING",
                    description:
                      "Accurate verbatim Spanish transcription of what the learner spoke. Empty string if no intelligible Spanish speech was heard.",
                  },
                  pronunciation_score: {
                    type: "INTEGER",
                    description: "0-100 pronunciation accuracy and stress score.",
                  },
                  fluency_score: {
                    type: "INTEGER",
                    description: "0-100 pacing, linking, and fluency score.",
                  },
                  relevance_score: {
                    type: "INTEGER",
                    description: "0-100 target match or communicative relevance & grammar score.",
                  },
                  feedback_zh: {
                    type: "STRING",
                    description: "Concise Chinese feedback and specific improvement tips.",
                  },
                  improved_example_es: {
                    type: "STRING",
                    description: "Natural idiomatic Spanish example sentence.",
                  },
                },
                required: [
                  "transcript",
                  "pronunciation_score",
                  "fluency_score",
                  "relevance_score",
                  "feedback_zh",
                  "improved_example_es",
                ],
              },
            },
          ],
        },
      ],
    },
  };
}

function clampScore(value, fallback = 75) {
  const n = Number(value);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(0, Math.min(100, Math.round(n)));
}

/**
 * Normalizes raw score arguments into the SpeechScoreOutput contract shared with Rust.
 */
export function normalizeSpeechScoreArgs(args = {}, { taskType = "situational_qa", fallbackTranscript = "" } = {}) {
  const transcript = String(args?.transcript || "").trim() || String(fallbackTranscript || "").trim();
  if (!transcript) {
    throw new Error("未识别到有效西班牙语语音，请靠近麦克风重试");
  }

  const p = clampScore(args?.pronunciation_score, 75);
  const f = clampScore(args?.fluency_score, 75);
  const r = clampScore(args?.relevance_score, 75);

  const weighted =
    taskType === "shadowing"
      ? Math.round(p * 0.55 + f * 0.3 + r * 0.15)
      : Math.round(p * 0.3 + f * 0.25 + r * 0.45);
  const total = Math.max(0, Math.min(100, weighted));
  const feedbackZh = String(args?.feedback_zh || "").trim() || "发音清晰，继续保持！";
  const improvedExampleEs = String(args?.improved_example_es || "").trim();

  return {
    transcript,
    pronunciation_score: p,
    fluency_score: f,
    relevance_score: r,
    total_score: total,
    normalized_score: Math.max(0, Math.min(1, total / 100)),
    feedback_zh: feedbackZh,
    improved_example_es: improvedExampleEs,
    is_text_fallback: false,
  };
}

function base64ToArrayBuffer(base64) {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes.buffer;
}

function resampleFloat32(samples, inputRate, targetRate) {
  if (!samples || samples.length === 0) return new Float32Array(0);
  if (!inputRate || inputRate === targetRate) return samples;
  const ratio = inputRate / targetRate;
  const outLen = Math.max(1, Math.round(samples.length / ratio));
  const out = new Float32Array(outLen);
  for (let i = 0; i < outLen; i++) {
    const pos = i * ratio;
    const prev = Math.floor(pos);
    const next = Math.min(prev + 1, samples.length - 1);
    const frac = pos - prev;
    out[i] = samples[prev] * (1 - frac) + samples[next] * frac;
  }
  return out;
}

/**
 * Decodes a recorded Blob or base64 audio buffer into 16kHz PCM16 base64 chunks.
 *
 * @param {object} params
 * @param {Blob} [params.blob]
 * @param {string} [params.base64]
 * @param {any} [params.AudioContextImpl]
 * @returns {Promise<string[]>}
 */
export async function decodeAudioToPcm16Chunks({
  blob = null,
  base64 = "",
  AudioContextImpl = typeof AudioContext !== "undefined"
    ? AudioContext
    : typeof globalThis !== "undefined"
      ? globalThis.AudioContext || globalThis.webkitAudioContext
      : null,
} = {}) {
  let arrayBuffer = null;
  if (blob && typeof blob.arrayBuffer === "function") {
    arrayBuffer = await blob.arrayBuffer();
  } else if (base64 && String(base64).trim()) {
    arrayBuffer = base64ToArrayBuffer(String(base64).trim());
  }

  if (!arrayBuffer || arrayBuffer.byteLength === 0) {
    throw new Error("未收到录音数据，请重新录音");
  }

  if (!AudioContextImpl) {
    throw new Error("当前环境不支持音频解码");
  }

  const audioCtx = new AudioContextImpl();
  try {
    const decoded = await audioCtx.decodeAudioData(arrayBuffer.slice(0));
    const channelCount = decoded.numberOfChannels || 1;
    let mono;
    if (channelCount > 1) {
      const ch0 = decoded.getChannelData(0);
      const ch1 = decoded.getChannelData(1);
      mono = new Float32Array(ch0.length);
      for (let i = 0; i < ch0.length; i++) {
        mono[i] = (ch0[i] + ch1[i]) * 0.5;
      }
    } else {
      mono = decoded.getChannelData(0);
    }

    const resampled = resampleFloat32(mono, decoded.sampleRate || TARGET_SAMPLE_RATE, TARGET_SAMPLE_RATE);
    if (resampled.length === 0) {
      throw new Error("录音时长过短，请重新录音");
    }

    let peak = 0;
    for (let i = 0; i < resampled.length; i++) {
      const a = Math.abs(resampled[i]);
      if (a > peak) peak = a;
    }
    if (peak < MIN_AUDIBLE_PEAK) {
      throw new Error("未检测到麦克风声音，请检查麦克风是否静音或选择正确的输入设备");
    }

    const withSilence = new Float32Array(
      LEADING_SILENCE_SAMPLES + resampled.length + TRAILING_SILENCE_SAMPLES,
    );
    withSilence.set(resampled, LEADING_SILENCE_SAMPLES);

    const chunks = [];
    for (let offset = 0; offset < withSilence.length; offset += CHUNK_SAMPLES) {
      const slice = withSilence.subarray(offset, Math.min(offset + CHUNK_SAMPLES, withSilence.length));
      const b64 = float32ToPcm16Base64(slice, TARGET_SAMPLE_RATE, TARGET_SAMPLE_RATE);
      if (b64) chunks.push(b64);
    }
    return chunks;
  } finally {
    if (audioCtx && typeof audioCtx.close === "function") {
      try {
        await audioCtx.close();
      } catch (_) {}
    }
  }
}

async function parseWsFrame(data) {
  if (data == null) return null;
  if (typeof data === "string") {
    return JSON.parse(data);
  }
  if (data instanceof ArrayBuffer || ArrayBuffer.isView(data)) {
    const txt = new TextDecoder().decode(data);
    return JSON.parse(txt);
  }
  if (typeof data.text === "function") {
    const txt = await data.text();
    return JSON.parse(txt);
  }
  return null;
}

function tryExtractJsonFallback(text) {
  const trimmed = String(text || "").trim();
  const start = trimmed.indexOf("{");
  const end = trimmed.lastIndexOf("}");
  if (start < 0 || end <= start) return null;
  try {
    const parsed = JSON.parse(trimmed.slice(start, end + 1));
    if (
      parsed &&
      typeof parsed === "object" &&
      ("pronunciation_score" in parsed || "relevance_score" in parsed || "transcript" in parsed)
    ) {
      return parsed;
    }
  } catch (_) {}
  return null;
}

/**
 * Evaluates 16kHz PCM16 audio chunks via a single-turn Gemini Live WebSocket session.
 * Automatically rotates across the configured Gemini Live key pool on rate limits.
 */
export async function evaluateSpeechViaGeminiLive({
  config,
  pcmChunks,
  taskType = "situational_qa",
  targetTextEs = "",
  promptZh = "",
  cefrLevel = "A1",
  WebSocketImpl = typeof WebSocket !== "undefined" ? WebSocket : globalThis.WebSocket,
  timeoutMs = DEFAULT_TIMEOUT_MS,
  nudgeDelayMs = DEFAULT_NUDGE_DELAY_MS,
  signal = null,
} = {}) {
  if (!WebSocketImpl) {
    throw new Error("当前环境不支持 WebSocket");
  }
  if (!Array.isArray(pcmChunks) || pcmChunks.length === 0) {
    throw new Error("未收到录音数据，请重新录音");
  }

  const active = getActiveMultimodalConfig(config);
  const keyPool = resolveGeminiLiveKeyPool(config);
  const fallbackKey = String(active?.api_key || active?.apiKey || "").trim();
  const effectivePool =
    keyPool.length > 0
      ? keyPool
      : fallbackKey
        ? [{ api_key: fallbackKey, tpm_limit: 65000 }]
        : [];

  if (effectivePool.length === 0) {
    throw new Error("未配置 Gemini Live API Key");
  }

  const baseUrl = active?.base_url || active?.baseUrl || "";
  const model = active?.model || DEFAULT_LIVE_MODEL;
  const systemInstruction = buildSpeechEvalSystemInstruction({
    taskType,
    targetTextEs,
    promptZh,
    cefrLevel,
  });

  const triedKeys = new Set();

  const attemptWithKey = (apiKey) =>
    new Promise((resolve, reject) => {
      if (signal?.aborted) {
        reject(new Error("评分已取消"));
        return;
      }

      const wsUrl = buildGeminiLiveWsUrl(baseUrl, apiKey);
      let ws;
      try {
        ws = new WebSocketImpl(wsUrl);
        try {
          ws.binaryType = "arraybuffer";
        } catch (_) {}
      } catch (err) {
        reject(new Error(`Gemini Live 连接初始化失败: ${err?.message || err}`));
        return;
      }

      let settled = false;
      let audioSent = false;
      let nudged = false;
      let modelResponded = false;
      let inputTranscript = "";
      let outputTextBuffer = "";
      let nudgeTimer = null;
      let timeoutTimer = null;

      const cleanup = () => {
        if (nudgeTimer) {
          clearTimeout(nudgeTimer);
          nudgeTimer = null;
        }
        if (timeoutTimer) {
          clearTimeout(timeoutTimer);
          timeoutTimer = null;
        }
        if (signal) {
          signal.removeEventListener("abort", onAbort);
        }
        if (ws) {
          try {
            ws.onopen = null;
            ws.onmessage = null;
            ws.onerror = null;
            ws.onclose = null;
            ws.close();
          } catch (_) {}
          ws = null;
        }
      };

      const finishOk = (result) => {
        if (settled) return;
        settled = true;
        cleanup();
        resolve(result);
      };

      const finishErr = (err) => {
        if (settled) return;
        settled = true;
        cleanup();
        reject(err instanceof Error ? err : new Error(String(err)));
      };

      const onAbort = () => {
        finishErr(new Error("评分已取消"));
      };

      if (signal) {
        signal.addEventListener("abort", onAbort, { once: true });
      }

      const clearNudgeTimer = () => {
        if (nudgeTimer) {
          clearTimeout(nudgeTimer);
          nudgeTimer = null;
        }
      };

      const sendNudge = () => {
        if (settled || nudged || !ws || (ws.readyState != null && ws.readyState !== 1)) return;
        nudged = true;
        clearNudgeTimer();
        const heardNote = inputTranscript.trim()
          ? ` The learner's speech transcription was: "${inputTranscript.trim()}".`
          : "";
        try {
          ws.send(
            JSON.stringify({
              clientContent: {
                turns: [
                  {
                    role: "user",
                    parts: [
                      {
                        text: `Please evaluate the learner's Spanish audio above and immediately call the ${TOOL_NAME} tool now.${heardNote}`,
                      },
                    ],
                  },
                ],
                turnComplete: true,
              },
            }),
          );
        } catch (err) {
          finishErr(new Error(`Gemini Live 发送评分指令失败: ${err?.message || err}`));
        }
      };

      timeoutTimer = setTimeout(() => {
        finishErr(new Error("Gemini Live 语音评分超时，请重试"));
      }, timeoutMs);

      const handleMessage = (msg) => {
        if (settled || !msg) return;

        if (msg.usageMetadata) {
          recordGeminiLiveUsage(apiKey, msg);
        }

        if (msg.error) {
          const errMsg = msg.error.message || "Gemini Live 服务端错误";
          const err = new Error(`Gemini Live 语音评分失败: ${errMsg}`);
          if (isGeminiLiveRateLimitError(errMsg)) {
            err.isRateLimit = true;
          }
          finishErr(err);
          return;
        }

        if (msg.setupComplete && !audioSent) {
          audioSent = true;
          try {
            ws.send(
              JSON.stringify({
                realtimeInput: {
                  activityStart: {},
                },
              }),
            );
            for (const chunk of pcmChunks) {
              ws.send(
                JSON.stringify({
                  realtimeInput: {
                    audio: {
                      mimeType: `audio/pcm;rate=${TARGET_SAMPLE_RATE}`,
                      data: chunk,
                    },
                  },
                }),
              );
            }
            ws.send(
              JSON.stringify({
                realtimeInput: {
                  activityEnd: {},
                },
              }),
            );
            nudgeTimer = setTimeout(() => {
              if (!settled && !modelResponded) {
                sendNudge();
              }
            }, nudgeDelayMs);
          } catch (err) {
            finishErr(new Error(`Gemini Live 音频发送失败: ${err?.message || err}`));
          }
          return;
        }

        if (msg.serverContent) {
          const sc = msg.serverContent;
          if (sc.inputTranscription?.text) {
            clearNudgeTimer();
            inputTranscript += sc.inputTranscription.text;
          }
          if (sc.outputTranscription?.text) {
            clearNudgeTimer();
            modelResponded = true;
            outputTextBuffer += sc.outputTranscription.text;
          }
          if (Array.isArray(sc.modelTurn?.parts)) {
            if (sc.modelTurn.parts.length > 0) {
              clearNudgeTimer();
              modelResponded = true;
            }
            for (const part of sc.modelTurn.parts) {
              if (part.text && !part.thought) {
                outputTextBuffer += part.text;
              }
            }
          }
          if (sc.turnComplete) {
            if (!nudged) {
              sendNudge();
            } else {
              const fallbackParsed = tryExtractJsonFallback(outputTextBuffer);
              if (fallbackParsed) {
                try {
                  finishOk(
                    normalizeSpeechScoreArgs(fallbackParsed, {
                      taskType,
                      fallbackTranscript: inputTranscript,
                    }),
                  );
                } catch (err) {
                  finishErr(err);
                }
              } else {
                finishErr(new Error("Gemini Live 未返回结构化评分，请重试"));
              }
            }
          }
        }

        if (msg.toolCall && Array.isArray(msg.toolCall.functionCalls)) {
          clearNudgeTimer();
          const scoreCall = msg.toolCall.functionCalls.find((fc) => fc.name === TOOL_NAME);
          if (scoreCall) {
            try {
              ws.send(
                JSON.stringify({
                  toolResponse: {
                    functionResponses: [
                      {
                        id: scoreCall.id,
                        name: TOOL_NAME,
                        scheduling: "SILENT",
                        response: { ok: true, scheduling: "SILENT" },
                      },
                    ],
                  },
                }),
              );
            } catch (_) {}

            try {
              const result = normalizeSpeechScoreArgs(scoreCall.args || {}, {
                taskType,
                fallbackTranscript: inputTranscript,
              });
              finishOk(result);
            } catch (err) {
              finishErr(err);
            }
          }
        }
      };

      ws.onopen = () => {
        if (settled) return;
        try {
          const setupPayload = buildSpeechEvalSetupPayload({ model, systemInstruction });
          ws.send(JSON.stringify(setupPayload));
        } catch (err) {
          finishErr(new Error(`Gemini Live 初始化握手失败: ${err?.message || err}`));
        }
      };

      ws.onmessage = (event) => {
        if (settled) return;
        Promise.resolve(parseWsFrame(event?.data))
          .then((msg) => {
            if (msg) handleMessage(msg);
          })
          .catch(() => {});
      };

      ws.onerror = (err) => {
        finishErr(new Error(`Gemini Live WebSocket 连接失败: ${err?.message || "网络错误"}`));
      };

      ws.onclose = (event) => {
        if (settled) return;
        const reason = String(event?.reason || "").trim();
        const err = new Error(
          reason
            ? `Gemini Live 连接关闭: ${reason}`
            : "Gemini Live 语音评分连接已关闭，请重试",
        );
        if (isGeminiLiveRateLimitError(reason)) {
          err.isRateLimit = true;
        }
        finishErr(err);
      };
    });

  while (true) {
    const remainingPool = effectivePool.filter((entry) => !triedKeys.has(entry.api_key));
    if (remainingPool.length === 0) {
      const sel = selectGeminiLiveKey(effectivePool);
      throw new Error(formatGeminiLiveQuotaWaitMessage(sel.waitMs));
    }

    const selection = selectGeminiLiveKey(remainingPool);
    if (selection.exhausted || !selection.key) {
      throw new Error(formatGeminiLiveQuotaWaitMessage(selection.waitMs));
    }

    triedKeys.add(selection.key);
    try {
      return await attemptWithKey(selection.key);
    } catch (err) {
      if (err?.isRateLimit) {
        markGeminiLiveKeyRateLimited(selection.key);
        const hasMore = effectivePool.some((entry) => !triedKeys.has(entry.api_key));
        if (hasMore) {
          continue;
        }
        const nextSel = selectGeminiLiveKey(effectivePool);
        throw new Error(formatGeminiLiveQuotaWaitMessage(nextSel.waitMs));
      }
      throw err;
    }
  }
}

/**
 * Unified speech audio scorer for the learning engine (Shadowing, Situational QA, Placement).
 * Routes to Gemini Live WebSocket (`gemini-4-live`, etc.) when configured, and falls back
 * to the Tauri backend `leScoreSpeech` for non-live / custom REST multimodal providers.
 */
export async function scoreEngineSpeechAudio({
  taskType,
  targetTextEs = "",
  promptZh = "",
  cefrLevel = "A1",
  audioBase64 = "",
  audioFormat = "webm",
  audioBlob = null,
  pcm16Chunks = null,
  peak = null,
  mmConfig = undefined,
  WebSocketImpl,
  AudioContextImpl,
  signal = null,
} = {}) {
  const resolvedConfig =
    mmConfig !== undefined
      ? mmConfig
      : await getMultimodalConfig().catch(() => null);

  if (isGeminiLiveSpeechEvalConfigured(resolvedConfig)) {
    if (typeof peak === "number" && peak < MIN_AUDIBLE_PEAK) {
      throw new Error("未检测到麦克风声音，请检查麦克风是否静音或选择正确的输入设备");
    }
    const resolvedChunks =
      Array.isArray(pcm16Chunks) && pcm16Chunks.length > 0
        ? pcm16Chunks
        : await decodeAudioToPcm16Chunks({
            blob: audioBlob,
            base64: audioBase64,
            AudioContextImpl,
          });
    return evaluateSpeechViaGeminiLive({
      config: resolvedConfig,
      pcmChunks: resolvedChunks,
      taskType,
      targetTextEs,
      promptZh,
      cefrLevel,
      WebSocketImpl,
      signal,
    });
  }

  return leScoreSpeech({
    taskType,
    targetTextEs,
    promptZh,
    cefrLevel,
    audioBase64,
    audioFormat,
    transcriptFallback: null,
  });
}
