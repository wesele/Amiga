import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { createMemoryHistory, createRouter } from "vue-router";
import { generateTopicTeachingPlan } from "@/shared/api.js";
import { setLocale } from "@/shared/i18n";
import TeachingPage from "../TeachingPage.vue";
import { MAX_TEACHING_IMAGES } from "../teachingImages.js";
import { getTopicClassroom } from "../topicClassroom.js";

vi.mock("@/shared/api.js", () => ({ generateTopicTeachingPlan: vi.fn() }));

let wrapper;

function createTestRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/learn", name: "learn", component: { template: "<div />" } },
      { path: "/learn/teaching", name: "learn-teaching", component: TeachingPage },
      {
        path: "/learn/teaching/:topicId",
        name: "learn-teaching-classroom",
        component: { template: "<div />" },
      },
    ],
  });
}

function makeImageFile(name, type = "image/png", bytes = "PNG") {
  return new File([bytes], name, { type });
}

async function attachFilesViaInput(input, files) {
  Object.defineProperty(input.element, "files", {
    configurable: true,
    value: files,
  });
  await input.trigger("change");
}

beforeEach(() => {
  generateTopicTeachingPlan.mockReset();
  setLocale("zh", { persist: false });
});

afterEach(() => {
  wrapper?.unmount();
  sessionStorage.clear();
});

it("keeps a multiline problem on failure and opens the generated classroom on retry", async () => {
  const router = createTestRouter();
  await router.push({ name: "learn-teaching" });
  const goal = "配平下面的方程式\nH₂ + O₂ → H₂O";
  const plan = {
    kind: "topic",
    title: "配平化学方程式",
    version: "chemistry",
    learning_goal: goal,
  };
  generateTopicTeachingPlan
    .mockRejectedValueOnce(new Error("请求超时"))
    .mockResolvedValueOnce(plan);
  wrapper = mount(TeachingPage, { global: { plugins: [router] } });

  expect(wrapper.get("button[type=submit]").element.disabled).toBe(true);
  await wrapper.get("textarea").setValue(goal);
  await wrapper.get("form").trigger("submit");
  await flushPromises();
  expect(generateTopicTeachingPlan).toHaveBeenCalledWith(goal, "zh", expect.any(Function));
  expect(wrapper.get("[role=alert]").text()).toContain("请求超时");
  expect(wrapper.get("textarea").element.value).toBe(goal);
  expect(router.currentRoute.value.name).toBe("learn-teaching");

  await wrapper.get("form").trigger("submit");
  await flushPromises();
  expect(getTopicClassroom()).toEqual({ plan, session: null });
  expect(router.currentRoute.value.params.topicId).toBe("chemistry");
});

it("allows submitting multiple images without text and preserves them if model rejects images", async () => {
  const router = createTestRouter();
  await router.push({ name: "learn-teaching" });
  const plan = {
    kind: "topic",
    title: "几何证明题",
    version: "geometry",
    learning_goal: "",
  };
  generateTopicTeachingPlan
    .mockRejectedValueOnce(new Error("当前选择的模型不支持图片输入"))
    .mockResolvedValueOnce(plan);

  wrapper = mount(TeachingPage, { global: { plugins: [router] } });
  const fileInput = wrapper.get('input[type="file"]');

  await attachFilesViaInput(fileInput, [
    makeImageFile("page1.png", "image/png", "img1"),
    makeImageFile("page2.jpg", "image/jpeg", "img2"),
  ]);

  await vi.waitFor(() => {
    expect(wrapper.findAll(".teaching-image-card")).toHaveLength(2);
  });
  expect(wrapper.get("button[type=submit]").element.disabled).toBe(false);

  await wrapper.get("form").trigger("submit");
  await flushPromises();
  expect(generateTopicTeachingPlan).toHaveBeenCalledWith(
    "",
    "zh",
    expect.any(Function),
    [expect.stringMatching(/^data:image\/png;base64,/), expect.stringMatching(/^data:image\/jpeg;base64,/)],
  );
  expect(wrapper.get("[role=alert]").text()).toContain("当前选择的模型不支持图片输入");
  expect(wrapper.findAll(".teaching-image-card")).toHaveLength(2);

  await wrapper.get("form").trigger("submit");
  await flushPromises();
  expect(getTopicClassroom()).toEqual({ plan, session: null });
  expect(router.currentRoute.value.params.topicId).toBe("geometry");
});

it("supports removing images, pasting images, rejecting unsupported files, and capping count", async () => {
  const router = createTestRouter();
  await router.push({ name: "learn-teaching" });
  wrapper = mount(TeachingPage, { global: { plugins: [router] } });

  const fileInput = wrapper.get('input[type="file"]');
  await attachFilesViaInput(fileInput, [makeImageFile("notes.txt", "text/plain", "hello")]);
  await vi.waitFor(() => {
    expect(wrapper.get("[role=alert]").text()).toContain("PNG、JPG、WebP 或 GIF");
  });
  expect(wrapper.findAll(".teaching-image-card")).toHaveLength(0);

  await wrapper.get("form").trigger("paste", {
    clipboardData: {
      items: [
        {
          kind: "file",
          type: "image/png",
          getAsFile: () => makeImageFile("clipboard.png", "image/png", "clip"),
        },
      ],
      files: [],
    },
  });
  await vi.waitFor(() => {
    expect(wrapper.findAll(".teaching-image-card")).toHaveLength(1);
  });

  const extra = Array.from({ length: MAX_TEACHING_IMAGES + 1 }, (_, i) =>
    makeImageFile(`p${i}.png`, "image/png", `d${i}`),
  );
  await attachFilesViaInput(fileInput, extra);
  await vi.waitFor(() => {
    expect(wrapper.findAll(".teaching-image-card")).toHaveLength(MAX_TEACHING_IMAGES);
  });
  expect(wrapper.get("[role=alert]").text()).toContain(`最多只能上传 ${MAX_TEACHING_IMAGES} 张图片`);

  await wrapper.get(".teaching-image-remove").trigger("click");
  expect(wrapper.findAll(".teaching-image-card")).toHaveLength(MAX_TEACHING_IMAGES - 1);
});
