import { beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "@/shared/api.js";
import { resetGeminiLiveTpmTracker } from "@/shared/geminiLiveKeyPool.js";
import {
  buildSpeechEvalSetupPayload,
  buildSpeechEvalSystemInstruction,
  decodeAudioToPcm16Chunks,
  evaluateSpeechViaGeminiLive,
  isGeminiLiveSpeechEvalConfigured,
  normalizeSpeechScoreArgs,
  scoreEngineSpeechAudio,
} from "../geminiLiveSpeechEval.js";

function makeFakeWebSocketClass(instances) {
  return class FakeWebSocket {
    constructor(url) {
      this.url = url;
      this.readyState = 1;
      this.sent = [];
      this.closed = false;
      this.binaryType = "";
      instances.push(this);
      queueMicrotask(() => {
        if (!this.closed) this.onopen?.();
      });
    }
    send(payload) {
      this.sent.push(JSON.parse(payload));
    }
    close() {
      this.closed = true;
      this.readyState = 3;
    }
    emitJson(obj) {
      this.onmessage?.({ data: JSON.stringify(obj) });
    }
    emitBinaryJson(obj) {
      const encoded = new TextEncoder().encode(JSON.stringify(obj));
      this.onmessage?.({ data: encoded.buffer });
    }
    emitClose(reason = "") {
      this.readyState = 3;
      this.onclose?.({ reason });
    }
  };
}

function makeFakeAudioContext(sampleRate = 48000, samplesLen = 4800) {
  const closed = vi.fn().mockResolvedValue(undefined);
  class FakeAudioContext {
    decodeAudioData() {
      const ch0 = new Float32Array(samplesLen);
      for (let i = 0; i < samplesLen; i++) {
        ch0[i] = Math.sin((2 * Math.PI * 440 * i) / sampleRate) * 0.4;
      }
      return Promise.resolve({
        sampleRate,
        numberOfChannels: 1,
        getChannelData: () => ch0,
      });
    }
    close() {
      return closed();
    }
  }
  return { FakeAudioContext, closed };
}

describe("geminiLiveSpeechEval", () => {
  beforeEach(() => {
    resetGeminiLiveTpmTracker();
  });

  it("detects Gemini Live speech eval configs accurately", () => {
    expect(
      isGeminiLiveSpeechEvalConfigured({
        mode: "custom",
        custom: {
          provider: "gemini",
          base_url: "https://generativelanguage.googleapis.com",
          api_key: "AIza-live-1",
          model: "gemini-3.8-live",
        },
      }),
    ).toBe(true);

    expect(
      isGeminiLiveSpeechEvalConfigured({
        mode: "builtin",
        builtin: {
          provider: "gemini",
          base_url: "https://generativelanguage.googleapis.com",
          api_key: "AIza-live-2",
          model: "models/gemini-4-live",
        },
      }),
    ).toBe(true);

    expect(
      isGeminiLiveSpeechEvalConfigured({
        mode: "custom",
        custom: {
          provider: "gemini",
          base_url: "https://generativelanguage.googleapis.com",
          api_key: "",
          model: "gemini-3.8-live",
        },
        custom_api_keys: [{ api_key: "AIza-pool-1", tpm_limit: 65000 }],
      }),
    ).toBe(true);

    // Rejects nvapi placeholder key on Google endpoint
    expect(
      isGeminiLiveSpeechEvalConfigured({
        mode: "builtin",
        builtin: {
          provider: "gemini",
          base_url: "https://generativelanguage.googleapis.com",
          api_key: "nvapi-placeholder",
          model: "gemini-3.8-live",
        },
      }),
    ).toBe(false);

    // Rejects non-live REST model or non-Gemini provider
    expect(
      isGeminiLiveSpeechEvalConfigured({
        mode: "custom",
        custom: {
          provider: "gemini",
          base_url: "https://generativelanguage.googleapis.com",
          api_key: "AIza-rest",
          model: "gemini-3.5-flash-lite",
        },
      }),
    ).toBe(false);

    expect(
      isGeminiLiveSpeechEvalConfigured({
        mode: "custom",
        custom: {
          provider: "openai",
          base_url: "https://api.openai.com/v1",
          api_key: "sk-123",
          model: "gpt-4o-audio-live",
        },
      }),
    ).toBe(false);

    expect(isGeminiLiveSpeechEvalConfigured(null)).toBe(false);
  });

  it("builds Gemini 4 Live setup payload with AUDIO modality and submit_speech_score tool", () => {
    const sys = buildSpeechEvalSystemInstruction({
      taskType: "shadowing",
      targetTextEs: "Buenos días.",
      promptZh: "早上好。",
      cefrLevel: "A1",
    });
    expect(sys).toContain("Shadowing");
    expect(sys).toContain("Buenos días.");
    expect(sys).toContain("submit_speech_score");

    const setup = buildSpeechEvalSetupPayload({
      model: "gemini-4-live",
      systemInstruction: sys,
    });
    expect(setup.setup.model).toBe("models/gemini-4-live");
    expect(setup.setup.generationConfig.responseModalities).toEqual(["AUDIO"]);
    expect(setup.setup.inputAudioTranscription).toEqual({});
    expect(setup.setup.realtimeInputConfig.automaticActivityDetection.disabled).toBe(true);
    expect(setup.setup.tools[0].functionDeclarations[0].name).toBe("submit_speech_score");
    expect(setup.setup.tools[0].functionDeclarations[0].behavior).toBe("NON_BLOCKING");
  });

  it("normalizes scores using exact shadowing and situational_qa weights", () => {
    const shadow = normalizeSpeechScoreArgs(
      {
        transcript: "Quisiera un café con leche.",
        pronunciation_score: 84,
        fluency_score: 80,
        relevance_score: 92,
        feedback_zh: "发音自然，语调流畅",
        improved_example_es: "Quisiera un café con leche, por favor.",
      },
      { taskType: "shadowing" },
    );
    expect(shadow.total_score).toBe(84);
    expect(shadow.normalized_score).toBeCloseTo(0.84, 5);
    expect(shadow.is_text_fallback).toBe(false);

    const qa = normalizeSpeechScoreArgs(
      {
        transcript: "",
        pronunciation_score: 84,
        fluency_score: 80,
        relevance_score: 92,
        feedback_zh: "",
        improved_example_es: "Uso este lápiz.",
      },
      { taskType: "situational_qa", fallbackTranscript: "Uso un lápiz." },
    );
    expect(qa.transcript).toBe("Uso un lápiz.");
    expect(qa.total_score).toBe(87);
    expect(qa.feedback_zh).toBe("发音清晰，继续保持！");

    expect(() =>
      normalizeSpeechScoreArgs({ transcript: "   " }, { taskType: "shadowing" }),
    ).toThrow("未识别到有效西班牙语语音");
  });

  it("decodes recorded audio into 16kHz PCM16 base64 chunks and closes AudioContext", async () => {
    const { FakeAudioContext, closed } = makeFakeAudioContext(48000, 9600);
    const fakeBlob = {
      arrayBuffer: vi.fn().mockResolvedValue(new Uint8Array([1, 2, 3, 4]).buffer),
    };

    const chunks = await decodeAudioToPcm16Chunks({
      blob: fakeBlob,
      AudioContextImpl: FakeAudioContext,
    });
    expect(chunks.length).toBeGreaterThan(0);
    expect(typeof chunks[0]).toBe("string");
    expect(closed).toHaveBeenCalledTimes(1);
  });

  it("streams PCM chunks to Gemini 4 Live and resolves score on toolCall", async () => {
    const sockets = [];
    const FakeWS = makeFakeWebSocketClass(sockets);

    const evalPromise = evaluateSpeechViaGeminiLive({
      config: {
        mode: "custom",
        custom: {
          provider: "gemini",
          base_url: "https://generativelanguage.googleapis.com",
          api_key: "AIza-test-key",
          model: "gemini-4-live",
        },
      },
      pcmChunks: ["AAAA", "BBBB"],
      taskType: "situational_qa",
      targetTextEs: "¿Qué usas para estudiar?",
      promptZh: "在教室里回答老师问题",
      cefrLevel: "A1",
      WebSocketImpl: FakeWS,
      timeoutMs: 5000,
      nudgeDelayMs: 5000,
    });

    await Promise.resolve();
    expect(sockets).toHaveLength(1);
    const ws = sockets[0];
    expect(ws.url).toContain("BidiGenerateContent?key=AIza-test-key");
    expect(ws.sent[0].setup.model).toBe("models/gemini-4-live");

    // Server confirms setup (binary ArrayBuffer frame)
    ws.emitBinaryJson({ setupComplete: {} });
    await Promise.resolve();
    await Promise.resolve();

    const realtimeMsgs = ws.sent.filter((m) => m.realtimeInput);
    expect(realtimeMsgs[0].realtimeInput.activityStart).toEqual({});
    const audioMsgs = ws.sent.filter((m) => m.realtimeInput?.audio);
    expect(audioMsgs).toHaveLength(2);
    expect(audioMsgs[0].realtimeInput.audio.mimeType).toBe("audio/pcm;rate=16000");
    expect(realtimeMsgs.at(-1).realtimeInput.activityEnd).toEqual({});
    expect(ws.sent.some((m) => m.realtimeInput?.audioStreamEnd)).toBe(false);

    // Server sends inputTranscription + toolCall
    ws.emitJson({
      serverContent: { inputTranscription: { text: "Uso este lápiz y hoy no nieva." } },
    });
    ws.emitJson({
      toolCall: {
        functionCalls: [
          {
            id: "fc-1",
            name: "submit_speech_score",
            args: {
              transcript: "",
              pronunciation_score: 86,
              fluency_score: 82,
              relevance_score: 90,
              feedback_zh: "回答切题，发音清晰。",
              improved_example_es: "Uso este lápiz para estudiar. Hoy no nieva.",
            },
          },
        ],
      },
    });

    const result = await evalPromise;
    expect(result.transcript).toBe("Uso este lápiz y hoy no nieva.");
    expect(result.total_score).toBe(87);
    expect(result.normalized_score).toBeCloseTo(0.87, 5);
    expect(result.feedback_zh).toBe("回答切题，发音清晰。");
    expect(ws.closed).toBe(true);
    expect(
      ws.sent.some((m) => m.toolResponse?.functionResponses?.[0]?.id === "fc-1"),
    ).toBe(true);
  });

  it("nudges model once when turnComplete arrives without toolCall", async () => {
    const sockets = [];
    const FakeWS = makeFakeWebSocketClass(sockets);

    const evalPromise = evaluateSpeechViaGeminiLive({
      config: {
        provider: "gemini",
        base_url: "https://generativelanguage.googleapis.com",
        api_key: "AIza-nudge",
        model: "gemini-3.8-live",
      },
      pcmChunks: ["AAAA"],
      taskType: "shadowing",
      targetTextEs: "Hola",
      promptZh: "你好",
      cefrLevel: "A1",
      WebSocketImpl: FakeWS,
      timeoutMs: 5000,
      nudgeDelayMs: 5000,
    });

    await Promise.resolve();
    const ws = sockets[0];
    ws.emitJson({ setupComplete: {} });
    await Promise.resolve();

    // Model completes turn without toolCall
    ws.emitJson({ serverContent: { turnComplete: true } });
    await Promise.resolve();

    const nudgeMsg = ws.sent.find((m) => m.clientContent?.turns?.[0]?.parts?.[0]?.text);
    expect(nudgeMsg).toBeDefined();
    expect(nudgeMsg.clientContent.turns[0].parts[0].text).toContain("submit_speech_score");

    ws.emitJson({
      toolCall: {
        functionCalls: [
          {
            id: "fc-nudge",
            name: "submit_speech_score",
            args: {
              transcript: "Hola",
              pronunciation_score: 90,
              fluency_score: 90,
              relevance_score: 90,
              feedback_zh: "很标准。",
              improved_example_es: "Hola.",
            },
          },
        ],
      },
    });

    const result = await evalPromise;
    expect(result.total_score).toBe(90);
  });

  it("rotates to backup key in pool on Gemini Live rate-limit error", async () => {
    const sockets = [];
    const FakeWS = makeFakeWebSocketClass(sockets);

    const evalPromise = evaluateSpeechViaGeminiLive({
      config: {
        mode: "custom",
        custom: {
          provider: "gemini",
          base_url: "https://generativelanguage.googleapis.com",
          api_key: "AIza-key-1",
          model: "gemini-3.8-live",
        },
        custom_api_keys: [
          { api_key: "AIza-key-1", tpm_limit: 65000 },
          { api_key: "AIza-key-2", tpm_limit: 65000 },
        ],
      },
      pcmChunks: ["AAAA"],
      taskType: "shadowing",
      targetTextEs: "Gracias",
      promptZh: "谢谢",
      cefrLevel: "A1",
      WebSocketImpl: FakeWS,
      timeoutMs: 5000,
      nudgeDelayMs: 5000,
    });

    await Promise.resolve();
    expect(sockets).toHaveLength(1);
    expect(sockets[0].url).toContain("key=AIza-key-1");

    // Simulate 429 rate-limit on key 1
    sockets[0].emitJson({ error: { message: "429 RESOURCE_EXHAUSTED quota exceeded" } });

    // Wait for retry socket on key 2
    for (let i = 0; i < 6 && sockets.length < 2; i++) {
      await Promise.resolve();
    }
    expect(sockets).toHaveLength(2);
    expect(sockets[1].url).toContain("key=AIza-key-2");

    sockets[1].emitJson({ setupComplete: {} });
    await Promise.resolve();
    sockets[1].emitJson({
      toolCall: {
        functionCalls: [
          {
            id: "fc-2",
            name: "submit_speech_score",
            args: {
              transcript: "Gracias",
              pronunciation_score: 95,
              fluency_score: 90,
              relevance_score: 100,
              feedback_zh: "非常地道！",
              improved_example_es: "Muchas gracias.",
            },
          },
        ],
      },
    });

    const result = await evalPromise;
    expect(result.transcript).toBe("Gracias");
    expect(result.total_score).toBe(94);
  });

  it("scoreEngineSpeechAudio routes to backend leScoreSpeech when config is non-live", async () => {
    const mockInvoke = vi.fn().mockImplementation((cmd) => {
      if (cmd === "get_multimodal_config_cmd") {
        return Promise.resolve({
          mode: "custom",
          custom: {
            provider: "openai",
            base_url: "https://api.example.com/v1",
            api_key: "sk-test",
            model: "gpt-4o-audio-preview",
          },
        });
      }
      if (cmd === "le_score_speech_cmd") {
        return Promise.resolve({
          transcript: "Hola",
          pronunciation_score: 80,
          fluency_score: 80,
          relevance_score: 80,
          total_score: 80,
          normalized_score: 0.8,
          feedback_zh: "不错",
          improved_example_es: "Hola.",
          is_text_fallback: false,
        });
      }
      return Promise.resolve(null);
    });
    api.__setInvoke(mockInvoke);

    const out = await scoreEngineSpeechAudio({
      taskType: "shadowing",
      targetTextEs: "Hola",
      promptZh: "你好",
      cefrLevel: "A1",
      audioBase64: "AAAA",
      audioFormat: "webm",
    });
    expect(out.total_score).toBe(80);
    expect(mockInvoke).toHaveBeenCalledWith(
      "le_score_speech_cmd",
      expect.objectContaining({ taskType: "shadowing", audioBase64: "AAAA" }),
    );
  });

  it("scoreEngineSpeechAudio routes to Gemini 4 Live when live model is configured", async () => {
    const sockets = [];
    const FakeWS = makeFakeWebSocketClass(sockets);
    const { FakeAudioContext } = makeFakeAudioContext(16000, 3200);
    const mockInvoke = vi.fn().mockImplementation((cmd) => {
      if (cmd === "get_multimodal_config_cmd") {
        return Promise.resolve({
          mode: "builtin",
          builtin: {
            provider: "gemini",
            base_url: "https://generativelanguage.googleapis.com",
            api_key: "AIza-builtin-live",
            model: "gemini-4-live",
          },
        });
      }
      return Promise.resolve(null);
    });
    api.__setInvoke(mockInvoke);

    const fakeBlob = {
      arrayBuffer: vi.fn().mockResolvedValue(new Uint8Array([1, 2, 3, 4]).buffer),
    };
    const promise = scoreEngineSpeechAudio({
      taskType: "situational_qa",
      targetTextEs: "¿Nieva hoy?",
      promptZh: "询问今天是否下雪",
      cefrLevel: "A1",
      audioBase64: "AAAA",
      audioFormat: "webm",
      audioBlob: fakeBlob,
      WebSocketImpl: FakeWS,
      AudioContextImpl: FakeAudioContext,
    });

    for (let i = 0; i < 6 && sockets.length === 0; i++) {
      await Promise.resolve();
    }
    expect(sockets).toHaveLength(1);
    const ws = sockets[0];
    ws.emitJson({ setupComplete: {} });
    await Promise.resolve();
    ws.emitJson({
      toolCall: {
        functionCalls: [
          {
            id: "fc-live-route",
            name: "submit_speech_score",
            args: {
              transcript: "No, hoy no nieva.",
              pronunciation_score: 88,
              fluency_score: 84,
              relevance_score: 94,
              feedback_zh: "表达自然准确。",
              improved_example_es: "No, hoy no nieva; hace sol.",
            },
          },
        ],
      },
    });

    const out = await promise;
    expect(out.transcript).toBe("No, hoy no nieva.");
    expect(out.total_score).toBe(90);
    expect(mockInvoke).not.toHaveBeenCalledWith("le_score_speech_cmd", expect.anything());
  });

  it("rejects silent microphone recordings with a clear mic diagnostic", async () => {
    await expect(
      scoreEngineSpeechAudio({
        taskType: "shadowing",
        targetTextEs: "Hola",
        promptZh: "你好",
        cefrLevel: "A1",
        pcm16Chunks: ["AAAA"],
        peak: 0,
        mmConfig: {
          mode: "builtin",
          builtin: {
            provider: "gemini",
            base_url: "https://generativelanguage.googleapis.com",
            api_key: "AIza-live",
            model: "gemini-4-live",
          },
        },
      }),
    ).rejects.toThrow("未检测到麦克风声音");
  });
});
