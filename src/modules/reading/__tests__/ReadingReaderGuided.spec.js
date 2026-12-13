import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { mount, flushPromises } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import { createRouter, createMemoryHistory } from "vue-router";
import * as api from "@/shared/api.js";
import * as speechTtsModule from "@/shared/speechTts.js";

class MockSocket {
  static instances = [];
  readyState = 1;
  sent = [];
  constructor(url) {
    this.url = url;
    MockSocket.instances.push(this);
  }
  send(payload) {
    this.sent.push(JSON.parse(payload));
  }
  close() {
    this.readyState = 3;
  }
}

class MockAudioContext {
  state = "running";
  currentTime = 0;
  sampleRate = 24000;
  destination = {};
  resume = async () => {};
  close = async () => {
    this.state = "closed";
  };
  createMediaStreamSource() {
    return { connect() {}, disconnect() {} };
  }
  createGain() {
    return { gain: { value: 0 }, connect() {}, disconnect() {} };
  }
  createScriptProcessor() {
    return { connect() {}, disconnect() {}, onaudioprocess: null };
  }
}

const ReadingReader = (await import("@/modules/reading/ReadingReader.vue")).default;

async function mountReader(id = 301) {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: "/learn/reading/:id", component: ReadingReader, props: true }],
  });
  await router.push({ path: `/learn/reading/${id}` });
  await router.isReady();
  return mount(ReadingReader, {
    props: { id },
    global: {
      plugins: [router],
      stubs: { WordPopup: true },
    },
  });
}

describe("ReadingReader Guided Reading UI", () => {
  let speakOpts = null;

  beforeEach(() => {
    localStorage.clear();
    MockSocket.instances = [];
    setActivePinia(createPinia());
    window.HTMLElement.prototype.scrollIntoView = vi.fn();
    vi.stubGlobal("WebSocket", MockSocket);
    vi.stubGlobal("AudioContext", MockAudioContext);
    vi.stubGlobal("navigator", {
      mediaDevices: {
        getUserMedia: vi.fn(async () => ({
          getTracks: () => [{ stop: vi.fn() }],
        })),
      },
    });

    vi.spyOn(speechTtsModule, "canUseSpeechTts").mockReturnValue(true);
    vi.spyOn(speechTtsModule, "speakText").mockImplementation((_text, _lang, opts) => {
      speakOpts = opts;
      opts?.onStart?.();
      return true;
    });
    vi.spyOn(speechTtsModule, "stopSpeech").mockImplementation(() => {});

    api.__setInvoke(
      vi.fn((command) => {
        if (command === "get_current_user") {
          return Promise.resolve({ id: "u1", native_language: "zh" });
        }
        if (command === "get_target_language_cmd") return Promise.resolve("es");
        if (command === "get_learning_goals_cmd") {
          return Promise.resolve([{ target_language: "es", cefr_level: "A2" }]);
        }
        if (command === "get_reading_article_cmd") {
          return Promise.resolve({
            id: 301,
            user_id: "u1",
            title: "Guided Story",
            body: "Primera frase. Segunda frase. Tercera frase.",
            cefr_level: "A2",
            created_at: "2026-12-01T10:00:00",
          });
        }
        if (command === "mark_reading_article_read_cmd") return Promise.resolve();
        if (command === "get_classroom_live_config_cmd") {
          return Promise.resolve({ api_key: "fake-key", model: "gemini-4-live" });
        }
        return Promise.resolve(null);
      }),
    );
  });

  afterEach(() => {
    api.__resetInvoke();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("activates GuidedReadingBar, updates settings, and exits cleanly", async () => {
    const wrapper = await mountReader(301);
    await flushPromises();

    const guidedBtn = wrapper.find(".btn-guided");
    expect(guidedBtn.exists()).toBe(true);
    expect(wrapper.find(".guided-bar").exists()).toBe(false);

    await guidedBtn.trigger("click");
    await flushPromises();

    expect(wrapper.find(".guided-bar").exists()).toBe(true);
    const socket = MockSocket.instances.at(-1);
    expect(socket).toBeTruthy();
    socket.onopen();
    socket.onmessage({ data: JSON.stringify({ setupComplete: {} }) });
    await flushPromises();

    expect(wrapper.find(".guided-bar").classes()).toContain("is-playing");
    expect(wrapper.find(".guided-progress-pill").text()).toBe("1/1");
    expect(speakOpts).toBeTruthy();

    // Open settings and switch pace to sentence-by-sentence
    const actionBtns = wrapper.findAll(".guided-action-btn");
    const settingsBtn = actionBtns.find((btn) => btn.text().includes("设置") || btn.text().includes("Settings"));
    expect(settingsBtn).toBeTruthy();
    await settingsBtn.trigger("click");
    expect(wrapper.find(".guided-settings-panel").exists()).toBe(true);

    const chips = wrapper.findAll(".guided-chip");
    await chips[0].trigger("click");
    await flushPromises();
    expect(wrapper.find(".guided-progress-pill").text()).toBe("1/3");

    // Exit guided mode
    const exitBtn = wrapper
      .findAll(".guided-action-btn")
      .find((btn) => btn.text().includes("退出") || btn.text().includes("Exit"));
    await exitBtn.trigger("click");
    await flushPromises();

    expect(wrapper.find(".guided-bar").exists()).toBe(false);
  });
});
