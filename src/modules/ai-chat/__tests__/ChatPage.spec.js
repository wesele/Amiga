import { describe, it, expect, vi, beforeEach } from "vitest";
import { mount, flushPromises } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import { createRouter, createMemoryHistory } from "vue-router";
import * as api from "@/shared/api.js";
import { setLocale } from "@/shared/i18n";

vi.mock("@tauri-apps/plugin-shell", () => ({}));

const ChatPage = (await import("@/modules/ai-chat/ChatPage.vue")).default;

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", component: { template: "<div/>" } },
      {
        path: "/translator",
        name: "translator",
        component: ChatPage,
        props: true,
      },
    ],
  });
}

async function mountPage() {
  const router = makeRouter();
  await router.push("/translator");
  await router.isReady();
  return mount(ChatPage, {
    global: { plugins: [router] },
  });
}

describe("ChatPage", () => {
  let mockInvoke;
  let viewport;
  let resizeHandler;

  beforeEach(() => {
    setActivePinia(createPinia());
    mockInvoke = vi.fn();
    api.__setInvoke(mockInvoke);
    setLocale("zh", { persist: false });
    resizeHandler = null;
    viewport = {
      height: 700,
      offsetTop: 0,
      addEventListener: vi.fn((event, handler) => {
        if (event === "resize") resizeHandler = handler;
      }),
      removeEventListener: vi.fn(),
    };
    Object.defineProperty(window, "visualViewport", {
      configurable: true,
      value: viewport,
    });
    vi.stubGlobal("requestAnimationFrame", vi.fn(() => 1));
    vi.stubGlobal("cancelAnimationFrame", vi.fn());
  });

  it("shows the translator name and 🌐 avatar when the session is a translator one", async () => {
    let sessionsArgs = null;
    mockInvoke.mockImplementation((cmd, args) => {
      if (cmd === "get_current_user") {
        return Promise.resolve({ id: "u1", native_language: "zh" });
      }
      if (cmd === "get_chat_sessions_cmd") {
        sessionsArgs = args;
        return Promise.resolve([
          {
            id: "translator-sess",
            user_id: "u1",
            title: "翻译",
            contact_type: "translator",
            target_language: "en",
            last_message: "",
            created_at: "",
            updated_at: "",
            message_count: 0,
            user_profile_json: "{}",
            conversation_summary: "",
          },
        ]);
      }
      if (cmd === "get_chat_messages_cmd") return Promise.resolve([]);
      return Promise.resolve(null);
    });

    const { useTargetLangStore } = await import("@/stores/targetLang.js");
    const store = useTargetLangStore();
    vi.spyOn(store, "load").mockResolvedValue("en");

    const wrapper = await mountPage();
    await flushPromises();
    await flushPromises();

    // The page must query with the active targetLang; assert that here
    // so this test doubles as the regression guard for the
    // "进去后是Amiga" bug.
    expect(sessionsArgs).toMatchObject({ targetLang: "en" });
    expect(wrapper.find(".header-name").text()).toBe("翻译");
    const translatorAvatar = wrapper.find(".contact-avatar svg");
    expect(translatorAvatar.exists()).toBe(true);
    expect(translatorAvatar.attributes("viewBox")).toBe("0 0 24 24");
    expect(wrapper.text()).toContain("你好！我是翻译助手");
  });

  it("creates a translator session when the session lookup returns nothing", async () => {
    let sessionsArgs = null;
    mockInvoke.mockImplementation((cmd, args) => {
      if (cmd === "get_current_user") {
        return Promise.resolve({ id: "u1", native_language: "zh" });
      }
      if (cmd === "get_chat_sessions_cmd") {
        // The page must still pass the targetLang, even when no rows
        // match — the bug was that the page would silently miss the
        // session because the call ran with target_language = ''.
        sessionsArgs = args;
        return Promise.resolve([]);
      }
      if (cmd === "get_chat_messages_cmd") return Promise.resolve([]);
      return Promise.resolve(null);
    });

    const { useTargetLangStore } = await import("@/stores/targetLang.js");
    const store = useTargetLangStore();
    vi.spyOn(store, "load").mockResolvedValue("en");

    const wrapper = await mountPage();
    await flushPromises();
    await flushPromises();

    expect(sessionsArgs).toMatchObject({ targetLang: "en" });
    expect(wrapper.find(".header-name").text()).toBe("翻译");
    expect(wrapper.find(".back-btn").exists()).toBe(false);
    expect(mockInvoke).toHaveBeenCalledWith("create_chat_session_cmd",
      expect.objectContaining({ contactType: "translator", targetLang: "en" }));
  });

  it("getChatSessions is invoked with the active targetLang (regression: was called with no arg)", async () => {
    const calls = [];
    mockInvoke.mockImplementation((cmd, args) => {
      if (cmd === "get_chat_sessions_cmd") {
        calls.push(args);
        return Promise.resolve([]);
      }
      if (cmd === "get_current_user") {
        return Promise.resolve({ id: "u1", native_language: "zh" });
      }
      if (cmd === "get_chat_messages_cmd") return Promise.resolve([]);
      return Promise.resolve(null);
    });

    const { useTargetLangStore } = await import("@/stores/targetLang.js");
    const store = useTargetLangStore();
    vi.spyOn(store, "load").mockResolvedValue("es");

    await mountPage();
    await flushPromises();
    await flushPromises();

    expect(calls.length).toBeGreaterThan(0);
    for (const c of calls) {
      // The previous bug left targetLang undefined; the backend would
      // then run `WHERE target_language = ''` and return zero rows,
      // causing the header to silently fall back to amiga.
      expect(c).toBeDefined();
      expect(c.targetLang).toBe("es");
    }
  });

  it("uses the full viewport only while the keyboard is open", async () => {
    mockInvoke.mockImplementation((cmd) => {
      if (cmd === "get_current_user") {
        return Promise.resolve({ id: "u1", native_language: "zh" });
      }
      if (cmd === "get_chat_sessions_cmd") return Promise.resolve([]);
      if (cmd === "get_chat_messages_cmd") return Promise.resolve([]);
      return Promise.resolve(null);
    });

    const wrapper = await mountPage();
    await flushPromises();

    const view = wrapper.find(".chat-view");
    expect(view.classes()).not.toContain("keyboard-open");

    viewport.height = 500;
    resizeHandler();
    await flushPromises();
    expect(view.classes()).toContain("keyboard-open");

    viewport.height = 700;
    resizeHandler();
    await flushPromises();
    expect(view.classes()).not.toContain("keyboard-open");
  });

  it("resets the fixed chat viewport styles after the keyboard closes", async () => {
    mockInvoke.mockImplementation((cmd) => {
      if (cmd === "get_current_user") {
        return Promise.resolve({ id: "u1", native_language: "zh" });
      }
      if (cmd === "get_chat_sessions_cmd") return Promise.resolve([]);
      if (cmd === "get_chat_messages_cmd") return Promise.resolve([]);
      return Promise.resolve(null);
    });

    const wrapper = await mountPage();
    await flushPromises();

    const chatView = wrapper.find(".chat-view").element;
    expect(chatView.style.height).toBe("");

    viewport.height = 500;
    resizeHandler();
    expect(chatView.style.height).toBe("500px");

    viewport.height = 700;
    resizeHandler();
    expect(chatView.style.height).toBe("");
    expect(chatView.style.top).toBe("");
  });
});
