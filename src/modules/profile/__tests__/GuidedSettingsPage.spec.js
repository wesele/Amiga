import { describe, it, expect, beforeEach } from "vitest";
import { mount, flushPromises } from "@vue/test-utils";
import { createRouter, createMemoryHistory } from "vue-router";
import { setLocale } from "@/shared/i18n/index.js";
import { loadGuidedSettings } from "@/modules/reading/guidedReadingSegments.js";
import GuidedSettingsPage from "../GuidedSettingsPage.vue";

describe("GuidedSettingsPage", () => {
  beforeEach(() => {
    localStorage.clear();
    setLocale("zh", { persist: false });
  });

  it("renders pace options in shortest-to-longest order and persists updates", async () => {
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/profile", name: "profile", component: { template: "<div />" } },
        {
          path: "/profile/guided-reading",
          name: "guided-reading-settings",
          component: GuidedSettingsPage,
          meta: { parent: "profile" },
        },
      ],
    });
    await router.push("/profile/guided-reading");
    await router.isReady();

    const wrapper = mount(GuidedSettingsPage, {
      global: { plugins: [router] },
    });
    await flushPromises();

    expect(wrapper.text()).toContain("导读设置");
    expect(wrapper.text()).toContain("分段节奏");
    expect(wrapper.text()).toContain("停顿等待秒数");

    const chips = wrapper.findAll(".guided-setting-chip");
    const paceLabels = chips.slice(0, 4).map((c) => c.text());
    expect(paceLabels).toEqual(["逐句停顿", "紧凑精听", "标准节奏", "整段沉浸"]);

    const compactChip = chips.find((chip) => chip.text() === "紧凑精听");
    const eightSecChip = chips.find((chip) => chip.text() === "8 秒");
    expect(compactChip).toBeTruthy();
    expect(eightSecChip).toBeTruthy();

    await compactChip.trigger("click");
    await eightSecChip.trigger("click");
    await flushPromises();

    expect(compactChip.classes()).toContain("active");
    expect(eightSecChip.classes()).toContain("active");
    expect(loadGuidedSettings()).toEqual({ paceMode: "compact", pauseSeconds: 8 });
  });
});
