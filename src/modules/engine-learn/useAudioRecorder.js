import { onBeforeUnmount, ref } from "vue";
import { float32ToPcm16Base64 } from "@/modules/speaking/useGeminiLiveSession.js";

const TARGET_SAMPLE_RATE = 16000;
const PCM_CHUNK_SAMPLES = 4096;
const LEADING_SILENCE_SAMPLES = 1600; // 100ms
const TRAILING_SILENCE_SAMPLES = 4800; // 300ms

function pickRecorderMimeType() {
  if (typeof MediaRecorder === "undefined" || typeof MediaRecorder.isTypeSupported !== "function") {
    return { mimeType: "", format: "webm" };
  }
  const candidates = [
    { mimeType: "audio/webm;codecs=opus", format: "webm" },
    { mimeType: "audio/webm", format: "webm" },
    { mimeType: "audio/mp4", format: "mp4" },
    { mimeType: "audio/ogg;codecs=opus", format: "ogg" },
  ];
  return (
    candidates.find((c) => MediaRecorder.isTypeSupported(c.mimeType)) || {
      mimeType: "",
      format: "webm",
    }
  );
}

function blobToBase64(blob) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onloadend = () => {
      const res = String(reader.result || "");
      const idx = res.indexOf(",");
      resolve(idx >= 0 ? res.slice(idx + 1) : res);
    };
    reader.onerror = () => reject(new Error("Audio read failed"));
    reader.readAsDataURL(blob);
  });
}

function resampleMonoFloat32(samples, inputRate, targetRate) {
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

function encodeCapturedPcm(floatFrames, sampleRate) {
  let totalLen = 0;
  for (const frame of floatFrames) totalLen += frame.length;
  if (totalLen === 0) {
    return { pcm16Chunks: null, peak: null };
  }

  const merged = new Float32Array(totalLen);
  let writePos = 0;
  let peak = 0;
  for (const frame of floatFrames) {
    merged.set(frame, writePos);
    writePos += frame.length;
    for (let i = 0; i < frame.length; i++) {
      const a = Math.abs(frame[i]);
      if (a > peak) peak = a;
    }
  }

  const resampled = resampleMonoFloat32(merged, sampleRate || TARGET_SAMPLE_RATE, TARGET_SAMPLE_RATE);
  const padded = new Float32Array(
    LEADING_SILENCE_SAMPLES + resampled.length + TRAILING_SILENCE_SAMPLES,
  );
  padded.set(resampled, LEADING_SILENCE_SAMPLES);

  const pcm16Chunks = [];
  for (let offset = 0; offset < padded.length; offset += PCM_CHUNK_SAMPLES) {
    const slice = padded.subarray(offset, Math.min(offset + PCM_CHUNK_SAMPLES, padded.length));
    const b64 = float32ToPcm16Base64(slice, TARGET_SAMPLE_RATE, TARGET_SAMPLE_RATE);
    if (b64) pcm16Chunks.push(b64);
  }
  return { pcm16Chunks, peak };
}

export function useAudioRecorder() {
  const isRecording = ref(false);
  const error = ref("");
  const supported = ref(
    typeof navigator !== "undefined" &&
      Boolean(navigator.mediaDevices?.getUserMedia) &&
      typeof MediaRecorder !== "undefined",
  );

  let stream = null;
  let recorder = null;
  let chunks = [];
  let chosenFormat = "webm";
  let pcmAudioCtx = null;
  let pcmSource = null;
  let pcmProcessor = null;
  let pcmSilentGain = null;
  let pcmFloatFrames = [];
  let pcmSampleRate = TARGET_SAMPLE_RATE;

  function stopPcmCapture() {
    if (pcmProcessor) {
      try {
        pcmProcessor.onaudioprocess = null;
        pcmProcessor.disconnect();
      } catch (_) {}
      pcmProcessor = null;
    }
    if (pcmSource) {
      try {
        pcmSource.disconnect();
      } catch (_) {}
      pcmSource = null;
    }
    if (pcmSilentGain) {
      try {
        pcmSilentGain.disconnect();
      } catch (_) {}
      pcmSilentGain = null;
    }
    if (pcmAudioCtx) {
      try {
        if (pcmAudioCtx.state !== "closed") {
          pcmAudioCtx.close().catch(() => {});
        }
      } catch (_) {}
      pcmAudioCtx = null;
    }
  }

  function startPcmCapture(mediaStream) {
    pcmFloatFrames = [];
    pcmSampleRate = TARGET_SAMPLE_RATE;
    const AudioContextImpl =
      typeof AudioContext !== "undefined"
        ? AudioContext
        : typeof globalThis !== "undefined"
          ? globalThis.AudioContext || globalThis.webkitAudioContext
          : null;
    if (!AudioContextImpl) return;
    try {
      pcmAudioCtx = new AudioContextImpl();
      pcmSampleRate = pcmAudioCtx.sampleRate || TARGET_SAMPLE_RATE;
      pcmSource = pcmAudioCtx.createMediaStreamSource(mediaStream);
      if (typeof pcmAudioCtx.createScriptProcessor !== "function") {
        stopPcmCapture();
        return;
      }
      pcmProcessor = pcmAudioCtx.createScriptProcessor(PCM_CHUNK_SAMPLES, 1, 1);
      pcmProcessor.onaudioprocess = (ev) => {
        if (!isRecording.value) return;
        const ch = ev.inputBuffer?.getChannelData?.(0);
        if (ch && ch.length > 0) {
          pcmFloatFrames.push(new Float32Array(ch));
        }
      };
      pcmSource.connect(pcmProcessor);
      pcmSilentGain = pcmAudioCtx.createGain();
      pcmSilentGain.gain.value = 0;
      pcmProcessor.connect(pcmSilentGain);
      pcmSilentGain.connect(pcmAudioCtx.destination);
      if (pcmAudioCtx.state === "suspended") {
        pcmAudioCtx.resume().catch(() => {});
      }
    } catch (_) {
      stopPcmCapture();
    }
  }

  async function startRecording() {
    error.value = "";
    if (!supported.value) {
      error.value = "当前环境不支持麦克风录音，可切换文本作答";
      return false;
    }
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          channelCount: 1,
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true,
        },
      });
      const picked = pickRecorderMimeType();
      chosenFormat = picked.format;
      chunks = [];
      recorder = picked.mimeType
        ? new MediaRecorder(stream, { mimeType: picked.mimeType })
        : new MediaRecorder(stream);
      recorder.ondataavailable = (ev) => {
        if (ev.data && ev.data.size > 0) chunks.push(ev.data);
      };
      isRecording.value = true;
      startPcmCapture(stream);
      recorder.start();
      return true;
    } catch (e) {
      error.value = `无法开启麦克风：${e?.message || e}`;
      cleanup();
      return false;
    }
  }

  function stopRecording() {
    return new Promise((resolve, reject) => {
      if (!recorder || recorder.state === "inactive") {
        cleanup();
        reject(new Error("Recorder not active"));
        return;
      }
      const capturedFrames = pcmFloatFrames;
      const capturedRate = pcmSampleRate;
      isRecording.value = false;
      stopPcmCapture();

      recorder.onstop = async () => {
        try {
          const blob = new Blob(chunks, { type: recorder?.mimeType || "audio/webm" });
          const base64 = await blobToBase64(blob);
          const format = chosenFormat;
          const { pcm16Chunks, peak } = encodeCapturedPcm(capturedFrames, capturedRate);
          cleanup();
          resolve({ base64, format, blob, pcm16Chunks, peak });
        } catch (err) {
          cleanup();
          reject(err);
        }
      };
      recorder.stop();
    });
  }

  function cleanup() {
    isRecording.value = false;
    stopPcmCapture();
    pcmFloatFrames = [];
    if (stream) {
      stream.getTracks().forEach((t) => t.stop());
      stream = null;
    }
    recorder = null;
    chunks = [];
  }

  onBeforeUnmount(() => {
    cleanup();
  });

  return {
    isRecording,
    error,
    supported,
    startRecording,
    stopRecording,
    cleanup,
  };
}
