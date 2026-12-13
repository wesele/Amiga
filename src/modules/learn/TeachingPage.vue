<template>
  <section class="teaching-page">
    <header class="teaching-header">
      <RouterLink class="teaching-back" :to="{ name: 'learn' }" :aria-label="t('app.back')">
        <ClassroomIcon name="back" />
      </RouterLink>
      <h1>{{ t("teaching.title") }}</h1>
    </header>

    <form class="teaching-form" @submit.prevent="submit" @paste="onPaste">
      <label for="teaching-goal">{{ t("teaching.goal") }}</label>
      <textarea
        id="teaching-goal"
        v-model="goal"
        :placeholder="t('teaching.placeholder')"
        :disabled="generating"
        maxlength="16000"
        rows="8"
      ></textarea>
      <div class="teaching-attachments">
        <input
          ref="fileInput"
          class="teaching-file-input"
          type="file"
          accept="image/png,image/jpeg,image/webp,image/gif"
          multiple
          :disabled="generating || images.length >= MAX_TEACHING_IMAGES"
          @change="onFilesSelected"
        />
        <button
          type="button"
          class="teaching-image-add"
          :disabled="generating || images.length >= MAX_TEACHING_IMAGES"
          @click="pickImages"
        >
          <span aria-hidden="true">+</span>
          <span>{{ t("teaching.addImages") }}</span>
        </button>
        <span class="teaching-image-hint">
          {{
            images.length
              ? t("teaching.imageCount", { count: images.length, max: MAX_TEACHING_IMAGES })
              : t("teaching.imageHint", { max: MAX_TEACHING_IMAGES })
          }}
        </span>
      </div>
      <div v-if="images.length" class="teaching-image-grid">
        <div v-for="img in images" :key="img.id" class="teaching-image-card">
          <img :src="img.dataUrl" :alt="img.name" />
          <button
            type="button"
            class="teaching-image-remove"
            :aria-label="t('teaching.removeImage')"
            :disabled="generating"
            @click="removeImage(img.id)"
          >
            ×
          </button>
        </div>
      </div>
      <p v-if="error" class="teaching-error" role="alert">
        {{ error }}
      </p>
      <button v-if="!generating" type="submit" :disabled="!goal.trim() && !images.length">
        {{ t("teaching.generate") }}
      </button>
      <PlanGenerationStatus v-if="generating" :stage="generationStage" :token-count="tokenCount" />
      <RouterLink
        v-if="latest && !generating"
        class="teaching-resume"
        :to="{ name: 'learn-teaching-classroom', params: { topicId: latest.version } }"
        >{{ t("teaching.openCourse", { title: latest.title }) }}</RouterLink
      >
    </form>
  </section>
</template>

<script setup>
import { onBeforeUnmount, ref } from "vue";
import { RouterLink, useRouter } from "vue-router";
import { getLocale, useI18n } from "@/shared/i18n";
import { generateTopicTeachingPlan } from "@/shared/api.js";
import ClassroomIcon from "@/modules/reading/classroom/ClassroomIcon.vue";
import PlanGenerationStatus from "@/modules/reading/classroom/PlanGenerationStatus.vue";
import { getTopicClassroom, storeTopicClassroom } from "./topicClassroom.js";
import {
  extractClipboardImages,
  MAX_TEACHING_IMAGES,
  prepareTeachingImage,
} from "./teachingImages.js";

const { t } = useI18n();
const router = useRouter();
const latest = ref(getTopicClassroom()?.plan);
const goal = ref(latest.value?.learning_goal || "");
const images = ref([]);
const fileInput = ref(null);
const generating = ref(false);
const generationStage = ref("preparing");
const tokenCount = ref(null);
const error = ref("");
let active = true;
onBeforeUnmount(() => {
  active = false;
});

function pickImages() {
  if (generating.value || images.value.length >= MAX_TEACHING_IMAGES) return;
  fileInput.value?.click();
}

function formatImageError(cause) {
  if (cause?.code === "too_large") return t("teaching.imageTooLarge");
  if (cause?.code === "unsupported") return t("teaching.imageUnsupported");
  return String(cause?.message || cause);
}

async function addFiles(fileList) {
  const files = Array.from(fileList || []);
  if (!files.length) return;
  error.value = "";
  const remaining = MAX_TEACHING_IMAGES - images.value.length;
  if (remaining <= 0) {
    error.value = t("teaching.imageLimitReached", { max: MAX_TEACHING_IMAGES });
    return;
  }
  const accepted = files.slice(0, remaining);
  if (files.length > remaining) {
    error.value = t("teaching.imageLimitReached", { max: MAX_TEACHING_IMAGES });
  }
  for (const file of accepted) {
    try {
      const prepared = await prepareTeachingImage(file);
      if (!active) return;
      images.value.push(prepared);
    } catch (cause) {
      if (active) error.value = formatImageError(cause);
    }
  }
}

async function onFilesSelected(event) {
  const input = event.target;
  await addFiles(input?.files);
  if (input) input.value = "";
}

async function onPaste(event) {
  if (generating.value) return;
  const pastedImages = extractClipboardImages(event.clipboardData);
  if (!pastedImages.length) return;
  event.preventDefault();
  await addFiles(pastedImages);
}

function removeImage(id) {
  if (generating.value) return;
  images.value = images.value.filter((item) => item.id !== id);
  error.value = "";
}

async function submit() {
  const text = goal.value.trim();
  const imageUrls = images.value.map((item) => item.dataUrl);
  if ((!text && !imageUrls.length) || generating.value) return;
  generating.value = true;
  generationStage.value = "preparing";
  tokenCount.value = null;
  error.value = "";
  try {
    const onProgress = (stage, count) => {
      if (!active) return;
      generationStage.value = stage;
      if (count) tokenCount.value = count;
    };
    const plan = imageUrls.length
      ? await generateTopicTeachingPlan(text, getLocale(), onProgress, imageUrls)
      : await generateTopicTeachingPlan(text, getLocale(), onProgress);
    if (!active) return;
    generationStage.value = "saving";
    storeTopicClassroom({ plan, session: null });
    latest.value = plan;
    await router.push({ name: "learn-teaching-classroom", params: { topicId: plan.version } });
  } catch (cause) {
    if (active) error.value = `${t("classroom.prepareFailed")} · ${String(cause?.message || cause)}`;
  } finally {
    generating.value = false;
  }
}
</script>

<style scoped>
.teaching-page {
  min-height: 100%;
  background: var(--bg);
}

.teaching-header {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 16px;
  background: var(--white);
}

.teaching-header h1 {
  margin: 0;
  font-size: 22px;
}

.teaching-back {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  color: var(--text);
  border-radius: var(--radius-md);
}

.teaching-back svg {
  width: 22px;
  height: 22px;
}

.teaching-form {
  display: grid;
  gap: 12px;
  max-width: 680px;
  margin: 0 auto;
  padding: 24px 20px;
}

.teaching-form label {
  font-weight: 700;
}

.teaching-form textarea {
  width: 100%;
  min-height: 200px;
  box-sizing: border-box;
  resize: vertical;
  padding: 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--white);
  color: var(--text);
  font: inherit;
  font-size: 16px;
  line-height: 1.55;
}

.teaching-attachments {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}

.teaching-file-input {
  display: none;
}

.teaching-image-add {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 38px;
  padding: 0 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--white);
  color: var(--text);
  font: inherit;
  font-size: 14px;
  font-weight: 600;
  cursor: pointer;
}

.teaching-image-add:disabled {
  opacity: 0.55;
  cursor: default;
}

.teaching-image-hint {
  font-size: 13px;
  color: var(--text-muted, #667085);
}

.teaching-image-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(92px, 1fr));
  gap: 10px;
}

.teaching-image-card {
  position: relative;
  aspect-ratio: 4 / 3;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  overflow: hidden;
  background: var(--white);
}

.teaching-image-card img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.teaching-image-remove {
  position: absolute;
  top: 4px;
  right: 4px;
  width: 24px;
  height: 24px;
  display: grid;
  place-items: center;
  padding: 0;
  border: 0;
  border-radius: 999px;
  background: rgba(15, 23, 42, 0.72);
  color: #ffffff;
  font-size: 16px;
  line-height: 1;
  cursor: pointer;
}

.teaching-image-remove:disabled {
  opacity: 0.5;
  cursor: default;
}

.teaching-form button[type="submit"] {
  min-height: 48px;
  border: 0;
  border-radius: var(--radius-md);
  background: var(--green);
  color: var(--white);
  font: inherit;
  font-weight: 700;
  cursor: pointer;
}

.teaching-form button[type="submit"]:disabled {
  opacity: 0.55;
  cursor: default;
}

.teaching-resume {
  justify-self: center;
  padding: 8px;
  color: var(--text);
  text-align: center;
  overflow-wrap: anywhere;
}

.teaching-error {
  margin: 0;
  color: var(--red, #b42318);
  overflow-wrap: anywhere;
}
</style>
