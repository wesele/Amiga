<template>
  <div class="chat-view" :class="{ 'keyboard-open': keyboardOpen }" ref="chatView">
    <header class="chat-header">
       <div class="contact-avatar">
         <TranslatorIcon :size="32" />
       </div>
      <div class="header-info">
        <div class="header-name">{{ t('chat.translator') }}</div>
      </div>
      <button class="menu-btn" :disabled="!sessionId || loading" @click="showMenu = !showMenu">&#8943;</button>
    </header>
    <div v-if="showMenu" class="menu-overlay" @click="showMenu = false" />
    <transition name="fade">
      <div v-if="showMenu" class="menu-panel">
        <div class="menu-item danger" @click="deleteCurrentSession">{{ t('chat.clearTranslation') }}</div>
      </div>
    </transition>

    <div class="chat-messages" ref="msgList">
      <button v-if="failed" @click="initTranslation">{{ t('common.retry') }}</button>
      <div v-else-if="messages.length === 0" class="welcome-box">
        <p>{{ t('chat.welcomeTranslator1') }}</p>
        <p>{{ t('chat.welcomeTranslator2') }}</p>
      </div>
      <div
        v-for="(msg, i) in messages"
        :key="msg.id || i"
        class="msg-row"
        :class="msg.role === 'user' ? 'msg-user' : 'msg-other'"
      >
         <div v-if="msg.role !== 'user'" class="msg-avatar">
           <TranslatorIcon :size="24" />
         </div>
        <div class="msg-bubble">
          <MarkdownText v-if="msg.role !== 'user'" class="msg-text" :content="msg.content" />
          <div v-else class="msg-text msg-text-plain">{{ msg.content }}</div>
        </div>
         <div v-if="msg.role === 'user'" class="msg-avatar user-avatar">
           <StylizedAvatar :id="getAvatarId(userAvatar)" :size="24" />
         </div>
      </div>
         <div v-if="loading" class="msg-row msg-other">
           <div class="msg-avatar">
             <TranslatorIcon :size="24" />
           </div>
        <div class="msg-bubble typing">
          <span class="dot" /><span class="dot" /><span class="dot" />
        </div>
      </div>
    </div>

    <div class="chat-input-bar">
      <input
        ref="inputEl"
        :disabled="!sessionId"
        v-model="inputText"
        class="chat-input"
        :placeholder="t('chat.translationInput')"
        @keydown.enter.prevent="sendMessage"
        @focus="onInputFocus"
      />
        <div class="send-btn" :class="{ disabled: loading || !inputText.trim() }" @click="sendMessage">{{ t('chat.send') }}</div>
    </div>
  </div>
</template>

<script setup>
import { ref, nextTick, onMounted, onUnmounted, computed } from "vue";
import { useRoute, useRouter } from "vue-router";
import {
  chatCompletionWithSession,
  chatStreamWithSession,
  createChatSession,
  deleteChatSession,
  getChatMessages,
  getChatSessions,
} from "@/shared/api.js";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentUser } from "@/shared/api.js";
import MarkdownText from "@/shared/components/MarkdownText.vue";
import TranslatorIcon from "@/shared/components/TranslatorIcon.vue";
import StylizedAvatar from "@/shared/components/StylizedAvatar.vue";
import { useI18n } from "@/shared/i18n";
import { useTargetLangStore } from "@/stores/targetLang.js";

const { t, locale } = useI18n();
const route = useRoute();
const router = useRouter();
const targetLangStore = useTargetLangStore();
const userAvatar = ref("😊");

const avatarMapping = {
  "😊": 0, "😎": 1, "🤓": 2, "🌸": 3, "🦊": 4, "🐱": 5, "🐶": 6, "🐻": 7, "🦉": 8, "🌟": 9, "🎯": 10, "🎨": 11
};
function getAvatarId(emoji) {
  return avatarMapping[emoji] ?? 0;
}

const failed = ref(false);
const messages = ref([]);
const inputText = ref("");
const loading = ref(false);
const msgList = ref(null);
const inputEl = ref(null);
const chatView = ref(null);
const showMenu = ref(false);
const sessionId = ref("");
const targetLang = ref("es");
const nativeLang = computed(() => locale.value);
const keyboardOpen = ref(false);
let cachedViewportHeight = 0;
let syncRaf = null;

function getVisualViewport() {
  return typeof window === "undefined" ? null : window.visualViewport || null;
}

function startSync() {
  stopSync();
  const vv = getVisualViewport();
  if (!vv || !chatView.value) return;
  function tick() {
    if (!chatView.value) return;
    const v = chatView.value;
    v.style.top = `${vv.offsetTop}px`;
    v.style.height = `${vv.height}px`;
    syncRaf = requestAnimationFrame(tick);
  }
  tick();
}

function stopSync({ reset = false } = {}) {
  if (syncRaf) {
    cancelAnimationFrame(syncRaf);
    syncRaf = null;
  }
  if (reset && chatView.value) {
    chatView.value.style.top = "";
    chatView.value.style.height = "";
  }
}

function onViewportResize() {
  const vv = getVisualViewport();
  if (!vv) return;
  const diff = cachedViewportHeight - vv.height;
  if (diff > 80) {
    keyboardOpen.value = true;
    startSync();
    scrollToBottom();
  } else {
    cachedViewportHeight = vv.height;
    keyboardOpen.value = false;
    stopSync({ reset: true });
  }
}

function onInputFocus() {
  scrollToBottom();
}

function scrollToBottom() {
  nextTick(() => {
    if (msgList.value) msgList.value.scrollTop = msgList.value.scrollHeight;
  });
}

function focusInput() {
  nextTick(() => {
    inputEl.value?.focus();
  });
}

async function loadMessages() {
  if (!sessionId.value) return;
  try {
    messages.value = await getChatMessages(sessionId.value, 50);
    scrollToBottom();
  } catch { /* empty */ }
}

async function sendMessage() {
  focusInput();
  const text = inputText.value.trim();
  if (!text || loading.value || !sessionId.value) return;
  inputText.value = "";

  messages.value.push({ id: Date.now(), role: "user", content: text });
  scrollToBottom();

  loading.value = true;

  // Try streaming first (requires Tauri environment)
  if (isTauri()) {
    const eventChannel = `llm-stream-${Date.now()}`;
    // Push empty assistant message as placeholder — content will grow as tokens arrive
    const assistantMsg = { id: Date.now() + 1, role: "assistant", content: "" };
    messages.value.push(assistantMsg);
    const msgIndex = messages.value.length - 1;

    let unlisten = null;
    let streamDone = false;

    try {
      const { listen } = await import("@tauri-apps/api/event");
      unlisten = await listen(eventChannel, (event) => {
        const { delta, done } = event.payload;
        if (delta) {
          messages.value[msgIndex].content += delta;
          scrollToBottom();
        }
        if (done) {
          streamDone = true;
          loading.value = false;
          focusInput();
          if (unlisten) unlisten();
        }
      });

      await chatStreamWithSession(
        eventChannel,
        sessionId.value,
        text,
        nativeLang.value,
        targetLang.value,
      );

      // Guard: if invoke returned but done event never fired (edge case)
      if (!streamDone) {
        loading.value = false;
        focusInput();
        if (unlisten) unlisten();
        if (!messages.value[msgIndex].content) {
          messages.value[msgIndex].content = t("chat.replyFail");
        }
      }
    } catch {
      if (unlisten) unlisten();
      if (!messages.value[msgIndex]?.content) {
        messages.value[msgIndex].content = t("chat.replyFail");
      }
      loading.value = false;
      focusInput();
    }
  } else {
    // Browser dev mode — fall back to non-streaming invoke
    try {
      const reply = await chatCompletionWithSession(
        sessionId.value,
        text,
        nativeLang.value,
        targetLang.value,
      );
      messages.value.push({ id: Date.now() + 1, role: "assistant", content: reply });
    } catch {
      messages.value.push({ id: Date.now() + 2, role: "assistant", content: t("chat.replyFail") });
    }
    loading.value = false;
    scrollToBottom();
    focusInput();
  }
}

async function deleteCurrentSession() {
  showMenu.value = false;
  try {
    await deleteChatSession(sessionId.value);
    messages.value = [];
    await initTranslation();
  } catch { /* ignore */ }
}

onUnmounted(() => {
  const vv = getVisualViewport();
  stopSync({ reset: true });
  if (vv) {
    vv.removeEventListener("resize", onViewportResize);
  }
});

onMounted(async () => {
  const vv = getVisualViewport();
  if (vv) {
    cachedViewportHeight = vv.height;
    vv.addEventListener("resize", onViewportResize);
  }
  await initTranslation();
});

async function initTranslation() {
  failed.value = false;
  sessionId.value = "";
  try {
    const user = await getCurrentUser();
    userAvatar.value = user?.avatar || "😊";
    const lang = route.query.lang || await targetLangStore.load() || "es";
    targetLang.value = lang;
    const sessions = await getChatSessions(lang);
    const existing = sessions.find((session) => session.contact_type === "translator");
    sessionId.value = existing?.id ?? await createChatSession(
      user?.id || "default", t("chat.translator"), "translator", lang,
    );
  } catch {
    failed.value = true;
    return;
  }

  await loadMessages();
  if (!chatView.value) return;

  // Check for initial message from query parameter
  const initialMessage = route.query.message;
  if (initialMessage && typeof initialMessage === 'string' && initialMessage.trim()) {
    inputText.value = initialMessage.trim();
    // Clear the query parameter to avoid re-sending on navigation
    router.replace({ query: { lang: route.query.lang } });
    // Auto-send the message
    await sendMessage();
  }
}
</script>

<style scoped>
.chat-view {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--bg);
  box-sizing: border-box;
  overscroll-behavior: none;
}

/* --- Header --- */
.chat-header {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: calc(8px + var(--safe-top)) 12px 8px;
  background: var(--white);
  border-bottom: 1px solid var(--border);
}
.chat-view.keyboard-open {
  position: fixed;
  inset: 0;
  z-index: 110;
}
.contact-avatar {
  line-height: 1;
  display: flex;
  align-items: center;
  justify-content: center;
}
.header-info {
  flex: 1;
}
.header-name {
  font-weight: 700;
  font-size: 16px;
  color: var(--text);
}
.menu-btn {
  background: none;
  border: none;
  color: var(--text);
  font-size: 20px;
  cursor: pointer;
  padding: 4px 8px;
}
.menu-overlay {
  position: absolute;
  inset: 0;
  z-index: 10;
  background: transparent;
}
.menu-panel {
  position: absolute;
  top: 56px;
  right: 12px;
  background: var(--white);
  border-radius: var(--radius);
  box-shadow: 0 4px 12px rgba(0,0,0,.12);
  z-index: 11;
  overflow: hidden;
}
.menu-item {
  padding: 12px 20px;
  font-size: 14px;
  cursor: pointer;
  white-space: nowrap;
}
.menu-item.danger {
  color: var(--red, #f44336);
}
.menu-item:hover {
  background: var(--bg);
}
.fade-enter-active, .fade-leave-active {
  transition: opacity .15s ease;
}
.fade-enter-from, .fade-leave-to {
  opacity: 0;
}

/* --- Messages --- */
.chat-messages {
  flex: 1;
  overflow-y: auto;
  padding: 12px 8px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.welcome-box {
  background: var(--green-bg);
  border-radius: var(--radius);
  padding: 20px;
  font-size: 14px;
  line-height: 1.7;
  color: var(--text);
  text-align: center;
  margin: auto 0;
}
.welcome-box p + p {
  margin-top: 8px;
}

.msg-row {
  display: flex;
  align-items: flex-end;
  gap: 4px;
  max-width: 85%;
}
.msg-user {
  align-self: flex-end;
}
.msg-other {
  align-self: flex-start;
  max-width: 92%;
}

.msg-avatar {
  line-height: 1;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
}
.user-avatar {
  font-size: 24px;
}

.msg-bubble {
  background: var(--white);
  border-radius: 16px 16px 16px 4px;
  padding: 10px 14px;
  box-shadow: 0 1px 3px rgba(0,0,0,.06);
}
.msg-other .msg-bubble {
  padding: 10px 10px 10px 12px;
}
.msg-user .msg-bubble {
  background: var(--green);
  color: #fff;
  border-radius: 16px 16px 4px 16px;
}
.msg-text {
  font-size: 14px;
  line-height: 1.5;
  word-break: break-word;
}
.msg-text-plain {
  white-space: pre-wrap;
}

.typing {
  display: flex;
  gap: 4px;
  padding: 14px 18px;
}
.dot {
  width: 8px;
  height: 8px;
  background: var(--text-lighter);
  border-radius: 50%;
  animation: bounce 1.4s infinite ease-in-out both;
}
.dot:nth-child(1) { animation-delay: -0.32s; }
.dot:nth-child(2) { animation-delay: -0.16s; }
.dot:nth-child(3) { animation-delay: 0s; }
@keyframes bounce {
  0%, 80%, 100% { transform: scale(0); }
  40% { transform: scale(1); }
}

/* --- Input bar --- */
.chat-input-bar {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px 10px;
  background: var(--white);
  border-top: 1px solid var(--border);
}
.chat-input {
  flex: 1;
  border: none;
  background: var(--bg);
  border-radius: 20px;
  padding: 10px 16px;
  font-size: 14px;
  outline: none;
  color: var(--text);
}
.chat-input::placeholder {
  color: var(--text-lighter);
}
.chat-input:disabled {
  opacity: 0.5;
}
.send-btn {
  flex-shrink: 0;
  border: none;
  border-radius: 20px;
  background: var(--green);
  color: #fff;
  font-size: 14px;
  font-weight: 600;
  padding: 8px 16px;
  cursor: pointer;
  transition: background var(--transition);
}
.send-btn.disabled {
  background: var(--border);
  pointer-events: none;
}
.send-btn:not(.disabled):hover {
  background: var(--green-hover);
}

</style>
