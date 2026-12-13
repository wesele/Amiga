export const MAX_TEACHING_IMAGES = 6;
export const MAX_TEACHING_IMAGE_DIMENSION = 1600;
export const MAX_TEACHING_IMAGE_DATA_URL_BYTES = 5 * 1024 * 1024;
const RAW_PASSTHROUGH_BYTES = 1.2 * 1024 * 1024;
const ALLOWED_IMAGE_TYPES = new Set(["image/png", "image/jpeg", "image/jpg", "image/webp", "image/gif"]);

export function TeachingImageError(code) {
  const error = new Error(code);
  error.code = code;
  return error;
}

function readAsDataUrl(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ""));
    reader.onerror = () => reject(TeachingImageError("unsupported"));
    reader.readAsDataURL(file);
  });
}

function loadImage(src) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(TeachingImageError("unsupported"));
    img.src = src;
  });
}

function scaledDimensions(width, height, maxDimension = MAX_TEACHING_IMAGE_DIMENSION) {
  if (!width || !height) return { width, height };
  const longest = Math.max(width, height);
  if (longest <= maxDimension) return { width, height };
  const scale = maxDimension / longest;
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}

async function compressDataUrlIfNeeded(dataUrl, mimeType) {
  if (mimeType === "image/gif" || typeof document === "undefined" || typeof Image === "undefined") {
    return dataUrl;
  }
  const canvas = document.createElement("canvas");
  const ctx = canvas?.getContext?.("2d");
  if (!ctx) {
    return dataUrl;
  }
  const img = await loadImage(dataUrl);
  const { width, height } = scaledDimensions(img.naturalWidth || img.width, img.naturalHeight || img.height);
  const needsResize = width !== (img.naturalWidth || img.width) || height !== (img.naturalHeight || img.height);
  const isStandardWebImage = mimeType === "image/png" || mimeType === "image/jpeg" || mimeType === "image/webp";
  if (!needsResize && isStandardWebImage && dataUrl.length <= RAW_PASSTHROUGH_BYTES) {
    return dataUrl;
  }
  canvas.width = width;
  canvas.height = height;
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, width, height);
  ctx.drawImage(img, 0, 0, width, height);
  const encoded = canvas.toDataURL("image/jpeg", 0.88);
  return encoded && encoded.startsWith("data:image/") ? encoded : dataUrl;
}

export async function prepareTeachingImage(file) {
  const mimeType = String(file?.type || "").toLowerCase();
  if (!ALLOWED_IMAGE_TYPES.has(mimeType)) {
    throw TeachingImageError("unsupported");
  }
  const rawUrl = await readAsDataUrl(file);
  if (!rawUrl.startsWith("data:image/")) {
    throw TeachingImageError("unsupported");
  }
  const normalizedType = mimeType === "image/jpg" ? "image/jpeg" : mimeType;
  const dataUrl = await compressDataUrlIfNeeded(rawUrl, normalizedType);
  if (dataUrl.length > MAX_TEACHING_IMAGE_DATA_URL_BYTES) {
    throw TeachingImageError("too_large");
  }
  const id = globalThis.crypto?.randomUUID?.() || `img-${Date.now()}-${Math.random().toString(36).slice(2)}`;
  return {
    id,
    name: file?.name || "image",
    dataUrl,
  };
}

export function extractClipboardImages(clipboardData) {
  const fromItems = Array.from(clipboardData?.items || [])
    .filter((item) => item.kind === "file" && String(item.type || "").startsWith("image/"))
    .map((item) => item.getAsFile())
    .filter(Boolean);
  if (fromItems.length > 0) return fromItems;
  return Array.from(clipboardData?.files || []).filter((file) =>
    String(file?.type || "").startsWith("image/"),
  );
}
