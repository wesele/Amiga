import { computed, onBeforeUnmount, ref } from "vue";
import { GEMINI_4_LIVE_MODEL } from "@/modules/speaking/useGeminiLiveSession.js";
import { getClassroomLiveConfig } from "@/shared/api.js";
import { speakText, stopSpeech } from "@/shared/speechTts.js";
import { useClassroomLive } from "./classroom/useClassroomLive.js";
import {
  buildGuidedContextPayload,
  buildGuidedReadingInstruction,
  buildGuidedReadingGroups,
  findStartGroupIndex,
  guidedReadingTools,
  loadGuidedSettings,
  saveGuidedSettings,
} from "./guidedReadingSegments.js";

export const CONTINUE_COMMAND =
  /^(继续|继续放|继续播放|往下|往下放|往下读|下一句|下一段|continue|go on|next|continúa|sigue)[。.!！,，?？]*$/iu;
export const INACTIVITY_TIMEOUT_MS = 60000;

export function useGuidedReading({
  getArticleInfo,
  getAudioEl = () => null,
  getConfig = getClassroomLiveConfig,
  speak = speakText,
  stopSpeak = stopSpeech,
  liveFactory = useClassroomLive,
  onBeforeStart = () => {},
  inactivityTimeoutMs = INACTIVITY_TIMEOUT_MS,
} = {}) {
  const active = ref(false);
  const phase = ref("idle"); // idle | connecting | playing | pausing | listening | answering | awaiting_continue | paused | completed | error
  const settings = ref(loadGuidedSettings());
  const groups = ref([]);
  const currentGroupIndex = ref(0);
  const pauseRemainingSec = ref(0);
  const activeTtsSentence = ref(null);
  const errorMessage = ref("");
  const statusNotice = ref("");
  const settingsOpen = ref(false);
  const lastTeacherCaption = ref("");

  let runToken = 0;
  let pauseTimer = null;
  let pauseDeadline = 0;
  let inactivityTimer = null;
  let micFallbackTimer = null;
  let audioSliceCleanup = null;
  let readyPromise = null;
  let resolveReady = null;
  let rejectReady = null;

  let turnDone = false;
  let hadTeacherOutput = false;
  let didFetchContext = false;
  let studentUtterance = "";
  let pendingReplayAction = null;
  let pendingControlAction = null;
  let lastWaitPhase = "pausing";
  let currentArticleInfo = null;

  const currentGroup = computed(() => groups.value[currentGroupIndex.value] || null);
  const totalGroups = computed(() => groups.value.length);

  function clearTimers() {
    if (pauseTimer) {
      clearInterval(pauseTimer);
      pauseTimer = null;
    }
    if (inactivityTimer) {
      clearTimeout(inactivityTimer);
      inactivityTimer = null;
    }
    if (micFallbackTimer) {
      clearTimeout(micFallbackTimer);
      micFallbackTimer = null;
    }
  }

  function cleanupAudioSlice() {
    if (audioSliceCleanup) {
      audioSliceCleanup();
      audioSliceCleanup = null;
    }
  }

  function stopCurrentPlayback() {
    cleanupAudioSlice();
    activeTtsSentence.value = null;
    try {
      stopSpeak();
    } catch {
      /* ignore */
    }
    const audioEl = getAudioEl?.();
    if (audioEl) {
      try {
        audioEl.playbackRate = 1;
        audioEl.pause();
      } catch {
        /* ignore */
      }
    }
  }

  function rejectPendingReady(reason) {
    if (rejectReady) {
      const fn = rejectReady;
      resolveReady = null;
      rejectReady = null;
      readyPromise = null;
      fn(reason instanceof Error ? reason : new Error(String(reason || "连接失败")));
    }
  }

  const live = liveFactory({
    tools: guidedReadingTools,
    defaultModel: GEMINI_4_LIVE_MODEL,
    acceptOutput: () =>
      active.value && !["idle", "playing", "paused", "completed", "error"].includes(phase.value),
    onTool(name, args) {
      if (!active.value || ["idle", "paused", "completed", "error"].includes(phase.value)) {
        return { ok: false, reason: "Guided reading is not active" };
      }
      if (phase.value === "pausing") {
        beginListeningTurn();
      } else if (micFallbackTimer) {
        clearTimeout(micFallbackTimer);
        micFallbackTimer = null;
      }
      if (name === "get_reading_context") {
        didFetchContext = true;
        phase.value = "answering";
        const info = getArticleInfo ? getArticleInfo() : currentArticleInfo;
        return buildGuidedContextPayload(groups.value, currentGroupIndex.value, {
          articleTitle: info?.title || "",
          targetLang: info?.targetLang || "",
          nativeLang: info?.nativeLang || "zh",
          cefrLevel: info?.cefrLevel || "",
          allParagraphTexts: info?.paragraphs || [],
        });
      }
      if (name === "replay_segment") {
        pendingReplayAction = {
          target: args?.target === "previous" ? "previous" : "current",
          speed: args?.speed === "slow" ? "slow" : "normal",
        };
        return { ok: true };
      }
      if (name === "guided_control") {
        const action = args?.action;
        if (!["continue", "pause", "exit"].includes(action)) {
          return { ok: false, reason: "Unknown guided_control action" };
        }
        if (action === "continue" && (hadTeacherOutput || didFetchContext)) {
          return {
            ok: false,
            reason: "Wait for explicit learner continue command after answering.",
          };
        }
        pendingControlAction = action;
        return { ok: true };
      }
      return { ok: false, reason: "Unknown tool" };
    },
    onEvent(event) {
      if (!active.value) return;

      if (event.type === "ready") {
        if (resolveReady) {
          const fn = resolveReady;
          resolveReady = null;
          rejectReady = null;
          readyPromise = null;
          fn();
        }
        return;
      }

      if (event.type === "connection_lost") {
        rejectPendingReady(live.error.value || "Gemini Live 连接已断开");
        if (["connecting", "listening", "answering"].includes(phase.value)) {
          clearTimers();
          void live.stopMic();
          phase.value = "error";
          errorMessage.value = live.error.value || "Gemini Live 连接已断开";
        }
        return;
      }

      if (event.type === "mic_activity") {
        if (phase.value === "pausing") {
          const fallbackToken = runToken;
          beginListeningTurn();
          micFallbackTimer = setTimeout(() => {
            micFallbackTimer = null;
            if (
              active.value &&
              fallbackToken === runToken &&
              phase.value === "listening" &&
              !hadTeacherOutput &&
              !didFetchContext &&
              !studentUtterance
            ) {
              void enterPauseWindow(fallbackToken);
            }
          }, 4000);
        } else if (phase.value === "awaiting_continue") {
          if (inactivityTimer) clearTimeout(inactivityTimer);
          const timeoutToken = runToken;
          inactivityTimer = setTimeout(() => {
            if (!active.value || timeoutToken !== runToken || phase.value !== "awaiting_continue") {
              return;
            }
            void pauseGuided({ timedOut: true });
          }, inactivityTimeoutMs);
        }
        return;
      }

      if (event.type === "student_started" || event.type === "interrupted") {
        if (!["pausing", "awaiting_continue", "listening", "answering"].includes(phase.value)) {
          return;
        }
        beginListeningTurn();
        return;
      }

      if (event.type === "student_text") {
        if (!["pausing", "awaiting_continue", "listening"].includes(phase.value)) return;
        if (phase.value !== "listening") {
          beginListeningTurn();
        } else if (micFallbackTimer) {
          clearTimeout(micFallbackTimer);
          micFallbackTimer = null;
        }
        if (event.text) studentUtterance += event.text;
        if (event.finished !== false && CONTINUE_COMMAND.test(studentUtterance.trim())) {
          const token = ++runToken;
          live.silence();
          void live.stopMic();
          void continueToNext(token);
        }
        return;
      }

      if (event.type === "teacher_text") {
        if (["pausing", "listening", "answering"].includes(phase.value)) {
          if (phase.value === "pausing") beginListeningTurn();
          else clearTimers();
          phase.value = "answering";
          hadTeacherOutput = true;
          lastTeacherCaption.value = `${lastTeacherCaption.value}${event.text || ""}`.slice(-400);
        }
        return;
      }

      if (event.type === "audio_started") {
        if (["pausing", "listening", "answering"].includes(phase.value)) {
          if (phase.value === "pausing") beginListeningTurn();
          else clearTimers();
          phase.value = "answering";
          hadTeacherOutput = true;
        }
        return;
      }

      if (event.type === "turn_ended") {
        if (event.cancelled) return;
        if (["listening", "answering"].includes(phase.value)) {
          turnDone = true;
          settleTurn();
        }
        return;
      }

      if (event.type === "audio_drained") {
        if (["listening", "answering"].includes(phase.value)) {
          settleTurn();
        }
      }
    },
  });

  function beginListeningTurn() {
    if (phase.value === "pausing" || phase.value === "awaiting_continue") {
      lastWaitPhase = phase.value;
    }
    clearTimers();
    phase.value = "listening";
    turnDone = false;
    hadTeacherOutput = false;
    didFetchContext = false;
    studentUtterance = "";
    pendingReplayAction = null;
    pendingControlAction = null;
    lastTeacherCaption.value = "";
  }

  function settleTurn() {
    if (!turnDone || live.speaking.value) return;
    if (!["listening", "answering"].includes(phase.value)) return;

    turnDone = false;
    const control = pendingControlAction;
    const replay = pendingReplayAction;
    const spoke = hadTeacherOutput;
    const fetchedContext = didFetchContext;
    pendingControlAction = null;
    pendingReplayAction = null;

    if (fetchedContext && !spoke && !replay && !control) {
      // Tool-call turn ended before model audio arrived; keep waiting in answering.
      phase.value = "answering";
      return;
    }

    hadTeacherOutput = false;
    didFetchContext = false;

    const token = ++runToken;

    if (control === "exit") {
      void stop();
      return;
    }
    if (control === "pause") {
      void pauseGuided();
      return;
    }
    if (control === "continue") {
      live.silence();
      void live.stopMic();
      void continueToNext(token);
      return;
    }

    if (replay) {
      const targetIndex =
        replay.target === "previous"
          ? Math.max(0, currentGroupIndex.value - 1)
          : currentGroupIndex.value;
      const afterPhase = spoke ? "awaiting_continue" : "pausing";
      void playGroup(targetIndex, { speed: replay.speed, afterPhase, token });
      return;
    }

    if (spoke) {
      void enterAwaitingContinue(token);
      return;
    }

    // Spurious noise/VAD trigger without any Live output or tool call: return to wait state.
    if (lastWaitPhase === "awaiting_continue") {
      void enterAwaitingContinue(token);
    } else {
      void enterPauseWindow(token);
    }
  }

  async function ensureLiveConnected(info) {
    if (live.connected.value) return;
    if (readyPromise) return readyPromise;

    const config = await getConfig();
    const instruction = buildGuidedReadingInstruction({
      articleTitle: info?.title || "",
      targetLang: info?.targetLang || "",
      nativeLang: info?.nativeLang || "zh",
      cefrLevel: info?.cefrLevel || "",
    });

    readyPromise = new Promise((resolve, reject) => {
      resolveReady = resolve;
      rejectReady = reject;
    });

    try {
      await live.connect(config, instruction);
    } catch (err) {
      rejectPendingReady(err);
      throw err;
    }
    return readyPromise;
  }

  async function enterPauseWindow(token = runToken) {
    if (!active.value || token !== runToken) return;
    clearTimers();
    statusNotice.value = "";
    lastWaitPhase = "pausing";
    phase.value = "pausing";
    pauseRemainingSec.value = settings.value.pauseSeconds;

    try {
      const info = getArticleInfo ? getArticleInfo() : currentArticleInfo;
      await ensureLiveConnected(info);
      if (!active.value || token !== runToken) return;
      await live.startMic();
    } catch (err) {
      if (!active.value || token !== runToken) return;
      phase.value = "error";
      errorMessage.value = err?.message || live.error.value || "Gemini Live 连接失败";
      return;
    }

    if (!active.value || token !== runToken || phase.value !== "pausing") return;

    pauseDeadline = Date.now() + settings.value.pauseSeconds * 1000;
    pauseTimer = setInterval(() => {
      if (!active.value || token !== runToken || phase.value !== "pausing") {
        clearTimers();
        return;
      }
      const remainingMs = pauseDeadline - Date.now();
      if (remainingMs <= 0) {
        clearTimers();
        pauseRemainingSec.value = 0;
        const nextToken = ++runToken;
        void live.stopMic();
        void continueToNext(nextToken);
      } else {
        pauseRemainingSec.value = Math.ceil(remainingMs / 1000);
      }
    }, 200);
  }

  async function enterAwaitingContinue(token = runToken) {
    if (!active.value || token !== runToken) return;
    clearTimers();
    statusNotice.value = "";
    lastWaitPhase = "awaiting_continue";
    phase.value = "awaiting_continue";

    try {
      const info = getArticleInfo ? getArticleInfo() : currentArticleInfo;
      await ensureLiveConnected(info);
      if (!active.value || token !== runToken) return;
      await live.startMic();
    } catch (err) {
      if (!active.value || token !== runToken) return;
      phase.value = "error";
      errorMessage.value = err?.message || live.error.value || "Gemini Live 连接失败";
      return;
    }

    if (!active.value || token !== runToken || phase.value !== "awaiting_continue") return;

    inactivityTimer = setTimeout(() => {
      if (!active.value || token !== runToken || phase.value !== "awaiting_continue") return;
      void pauseGuided({ timedOut: true });
    }, inactivityTimeoutMs);
  }

  async function playGroup(index, { speed = "normal", afterPhase = "pausing", token = ++runToken } = {}) {
    if (!active.value || token !== runToken) return;
    clearTimers();
    stopCurrentPlayback();
    await live.stopMic();
    if (!active.value || token !== runToken) return;

    const group = groups.value[index];
    if (!group) {
      completeGuided();
      return;
    }

    currentGroupIndex.value = index;
    phase.value = "playing";
    statusNotice.value = "";
    errorMessage.value = "";

    const finishGroup = () => {
      if (!active.value || token !== runToken) return;
      if (afterPhase === "awaiting_continue") {
        void enterAwaitingContinue(token);
      } else {
        void enterPauseWindow(token);
      }
    };

    if (group.type === "imported") {
      playImportedGroup(group, { speed, token, onDone: finishGroup });
    } else {
      playTtsGroup(group, { speed, token, onDone: finishGroup });
    }
  }

  function playImportedGroup(group, { speed, token, onDone }) {
    const audioEl = getAudioEl?.();
    if (!audioEl) {
      phase.value = "error";
      errorMessage.value = "音频未就绪";
      return;
    }

    const rate = speed === "slow" ? 0.75 : 1;
    let finished = false;
    let fallbackTimer = null;
    let slicePollTimer = null;

    const finish = () => {
      if (finished) return;
      finished = true;
      if (fallbackTimer) clearTimeout(fallbackTimer);
      if (slicePollTimer) clearInterval(slicePollTimer);
      cleanupAudioSlice();
      try {
        audioEl.playbackRate = 1;
        audioEl.pause();
      } catch {
        /* ignore */
      }
      if (active.value && token === runToken) onDone();
    };

    const onTimeUpdate = () => {
      if (!active.value || token !== runToken) {
        cleanupAudioSlice();
        return;
      }
      if ((audioEl.currentTime || 0) >= group.endTime - 0.05) {
        finish();
      }
    };

    const onEnded = () => finish();
    const onError = () => {
      if (finished) return;
      finished = true;
      if (fallbackTimer) clearTimeout(fallbackTimer);
      if (slicePollTimer) clearInterval(slicePollTimer);
      cleanupAudioSlice();
      if (active.value && token === runToken) {
        phase.value = "error";
        errorMessage.value = "音频播放失败";
      }
    };

    audioEl.addEventListener("timeupdate", onTimeUpdate);
    audioEl.addEventListener("ended", onEnded);
    audioEl.addEventListener("error", onError);

    audioSliceCleanup = () => {
      if (fallbackTimer) clearTimeout(fallbackTimer);
      if (slicePollTimer) clearInterval(slicePollTimer);
      audioEl.removeEventListener("timeupdate", onTimeUpdate);
      audioEl.removeEventListener("ended", onEnded);
      audioEl.removeEventListener("error", onError);
    };

    const durationMs = Math.max(500, ((group.endTime - group.startTime) / rate) * 1000 + 600);
    fallbackTimer = setTimeout(() => {
      if (!finished && active.value && token === runToken && (audioEl.currentTime || 0) >= group.endTime - 0.15) {
        finish();
      }
    }, durationMs);

    const startPlayback = () => {
      if (!active.value || token !== runToken) return;
      try {
        audioEl.playbackRate = rate;
        audioEl.currentTime = group.startTime;
        if (slicePollTimer) clearInterval(slicePollTimer);
        slicePollTimer = setInterval(onTimeUpdate, 80);
        const playPromise = audioEl.play?.();
        if (playPromise && typeof playPromise.catch === "function") {
          playPromise.catch((err) => {
            onError(err);
          });
        }
      } catch (err) {
        onError(err);
      }
    };

    if (!audioEl.src) {
      let waitTimer = null;
      const onReadyToPlay = () => {
        if (waitTimer) clearTimeout(waitTimer);
        audioEl.removeEventListener("loadedmetadata", onReadyToPlay);
        audioEl.removeEventListener("canplay", onReadyToPlay);
        startPlayback();
      };
      audioEl.addEventListener("loadedmetadata", onReadyToPlay);
      audioEl.addEventListener("canplay", onReadyToPlay);
      waitTimer = setTimeout(() => {
        audioEl.removeEventListener("loadedmetadata", onReadyToPlay);
        audioEl.removeEventListener("canplay", onReadyToPlay);
        if (!finished && active.value && token === runToken) {
          if (audioEl.src) startPlayback();
          else onError(new Error("音频加载超时"));
        }
      }, 8000);
      const prevCleanup = audioSliceCleanup;
      audioSliceCleanup = () => {
        if (waitTimer) clearTimeout(waitTimer);
        audioEl.removeEventListener("loadedmetadata", onReadyToPlay);
        audioEl.removeEventListener("canplay", onReadyToPlay);
        prevCleanup?.();
      };
      return;
    }

    startPlayback();
  }

  function playTtsGroup(group, { speed, token, onDone }) {
    const info = getArticleInfo ? getArticleInfo() : currentArticleInfo;
    const lang = info?.targetLang || "en";
    const rate = speed === "slow" ? 0.65 : 0.9;

    function playItem(itemIdx) {
      if (!active.value || token !== runToken) return;
      if (itemIdx >= group.items.length) {
        activeTtsSentence.value = null;
        onDone();
        return;
      }
      const item = group.items[itemIdx];
      activeTtsSentence.value = {
        paragraphIndex: item.paragraphIndex,
        sentenceIndex: item.sentenceIndex,
      };
      let advanced = false;
      const advance = () => {
        if (advanced || !active.value || token !== runToken) return;
        advanced = true;
        playItem(itemIdx + 1);
      };

      let started = false;
      try {
        const res = speak(item.text, lang, {
          rate,
          onStart: () => {
            if (!active.value || token !== runToken) return;
            activeTtsSentence.value = {
              paragraphIndex: item.paragraphIndex,
              sentenceIndex: item.sentenceIndex,
            };
          },
          onEnd: advance,
          onError: (err) => {
            if (!active.value || token !== runToken) return;
            activeTtsSentence.value = null;
            phase.value = "error";
            errorMessage.value = err?.message || "语音朗读失败";
          },
        });
        started = res !== false && !(res && typeof res === "object" && res.started === false);
      } catch (err) {
        activeTtsSentence.value = null;
        phase.value = "error";
        errorMessage.value = err?.message || "语音朗读失败";
        return;
      }

      if (!started && active.value && token === runToken && phase.value === "playing") {
        activeTtsSentence.value = null;
        phase.value = "error";
        errorMessage.value = "语音朗读不可用";
      }
    }

    playItem(0);
  }

  function completeGuided() {
    clearTimers();
    stopCurrentPlayback();
    void live.stopMic();
    phase.value = "completed";
    statusNotice.value = "导读已完成";
  }

  async function start({ startParaIdx } = {}) {
    settings.value = loadGuidedSettings();
    const info = getArticleInfo ? getArticleInfo() : {};
    currentArticleInfo = info;
    const built = buildGuidedReadingGroups({
      isImported: Boolean(info.isImported),
      importedParagraphs: info.importedParagraphs,
      paragraphs: info.paragraphs,
      paceMode: settings.value.paceMode,
    });
    if (!built.length) {
      errorMessage.value = "当前文章暂无可导读内容";
      phase.value = "error";
      return false;
    }

    onBeforeStart();
    const token = ++runToken;
    clearTimers();
    stopCurrentPlayback();
    groups.value = built;
    const initialPara = typeof startParaIdx === "number" ? startParaIdx : info.bookmarkedParaIdx;
    currentGroupIndex.value = findStartGroupIndex(built, initialPara);
    active.value = true;
    phase.value = "connecting";
    errorMessage.value = "";
    statusNotice.value = "";
    lastTeacherCaption.value = "";

    try {
      await ensureLiveConnected(info);
    } catch (err) {
      if (!active.value || token !== runToken) return false;
      phase.value = "error";
      errorMessage.value = err?.message || live.error.value || "无法连接 Gemini 4 Live";
      return false;
    }

    if (!active.value || token !== runToken) return false;
    await playGroup(currentGroupIndex.value, { speed: "normal", afterPhase: "pausing", token });
    return true;
  }

  async function continueToNext(token = ++runToken) {
    if (!active.value) return;
    clearTimers();
    live.stopAudio({ protectEchoTail: false });
    await live.stopMic();
    if (!active.value || token !== runToken) return;

    const nextIdx = currentGroupIndex.value + 1;
    if (nextIdx >= groups.value.length) {
      completeGuided();
      return;
    }
    await playGroup(nextIdx, { speed: "normal", afterPhase: "pausing", token });
  }

  async function replayCurrent({ speed = "normal" } = {}) {
    if (!active.value) return;
    const token = ++runToken;
    clearTimers();
    live.stopAudio({ protectEchoTail: false });
    await live.stopMic();
    if (!active.value || token !== runToken) return;
    await playGroup(currentGroupIndex.value, { speed, afterPhase: "pausing", token });
  }

  async function jumpToParagraph(pidx) {
    if (!active.value || typeof pidx !== "number" || pidx < 0) return;
    const targetIdx = findStartGroupIndex(groups.value, pidx);
    const token = ++runToken;
    clearTimers();
    live.stopAudio({ protectEchoTail: false });
    await live.stopMic();
    if (!active.value || token !== runToken) return;
    await playGroup(targetIdx, { speed: "normal", afterPhase: "pausing", token });
  }

  async function pauseGuided({ timedOut = false } = {}) {
    if (!active.value) return;
    runToken += 1;
    clearTimers();
    stopCurrentPlayback();
    live.silence();
    await live.stopMic();
    phase.value = "paused";
    statusNotice.value = timedOut ? "60 秒无操作，已自动暂停" : "";
  }

  async function stop() {
    runToken += 1;
    clearTimers();
    stopCurrentPlayback();
    active.value = false;
    phase.value = "idle";
    settingsOpen.value = false;
    errorMessage.value = "";
    statusNotice.value = "";
    lastTeacherCaption.value = "";
    rejectPendingReady(new Error("Guided reading stopped"));
    await live.disconnect();
  }

  async function retryConnection() {
    if (!active.value) return start();
    const token = ++runToken;
    clearTimers();
    phase.value = "connecting";
    errorMessage.value = "";
    const info = getArticleInfo ? getArticleInfo() : currentArticleInfo;
    try {
      await ensureLiveConnected(info);
    } catch (err) {
      if (!active.value || token !== runToken) return;
      phase.value = "error";
      errorMessage.value = err?.message || live.error.value || "连接失败";
      return;
    }
    if (!active.value || token !== runToken) return;
    await playGroup(currentGroupIndex.value, { speed: "normal", afterPhase: "pausing", token });
  }

  function updateSettings(patch) {
    const prevPace = settings.value.paceMode;
    settings.value = saveGuidedSettings({ ...settings.value, ...patch });
    if (active.value && settings.value.paceMode !== prevPace) {
      const anchorPara = currentGroup.value?.startParaIdx ?? 0;
      const info = getArticleInfo ? getArticleInfo() : currentArticleInfo;
      const rebuilt = buildGuidedReadingGroups({
        isImported: Boolean(info?.isImported),
        importedParagraphs: info?.importedParagraphs,
        paragraphs: info?.paragraphs,
        paceMode: settings.value.paceMode,
      });
      if (rebuilt.length) {
        groups.value = rebuilt;
        currentGroupIndex.value = findStartGroupIndex(rebuilt, anchorPara);
      }
    }
  }

  function isSentenceActive(pidx, sidx) {
    if (!active.value) return false;
    if (phase.value === "playing" && activeTtsSentence.value) {
      return (
        activeTtsSentence.value.paragraphIndex === pidx &&
        activeTtsSentence.value.sentenceIndex === sidx
      );
    }
    const group = currentGroup.value;
    if (!group || group.type !== "tts") return false;
    return group.items.some((item) => item.paragraphIndex === pidx && item.sentenceIndex === sidx);
  }

  function isParagraphActive(pidx) {
    if (!active.value || !currentGroup.value || currentGroup.value.type !== "imported") return false;
    return pidx >= currentGroup.value.startParaIdx && pidx <= currentGroup.value.endParaIdx;
  }

  onBeforeUnmount(() => {
    void stop();
  });

  return {
    active,
    phase,
    settings,
    groups,
    currentGroup,
    currentGroupIndex,
    totalGroups,
    pauseRemainingSec,
    activeTtsSentence,
    errorMessage,
    statusNotice,
    settingsOpen,
    lastTeacherCaption,
    micEnabled: live.micEnabled,
    micError: live.micError,
    liveSpeaking: live.speaking,
    start,
    stop,
    continueToNext,
    replayCurrent,
    jumpToParagraph,
    pauseGuided,
    retryConnection,
    updateSettings,
    isSentenceActive,
    isParagraphActive,
  };
}
