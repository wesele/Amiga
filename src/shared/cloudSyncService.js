import { listen } from "@tauri-apps/api/event";
import { inTauri, isWizardCompleted, runCloudSync } from "@/shared/api.js";
import { isWebMode } from "@/shared/appMode.js";
import { eventBus } from "@/shared/eventBus.js";

export const CLOUD_SYNC_UPDATED = "cloud-sync:updated";

const SYNC_POLL_INTERVAL_MS = 20_000;
const DEFAULT_MIN_INTERVAL_MS = 4_000;
const SYNC_ON_ROUTE_NAMES = new Set([
  "learn",
  "vocab",
  "news",
  "reading",
  "achievements",
  "profile",
]);

export function installCloudSyncService(
  router,
  {
    inTauriFn = inTauri,
    isWebModeValue = isWebMode,
    isWizardCompletedFn = isWizardCompleted,
    runCloudSyncFn = runCloudSync,
    listenFn = listen,
    eventBusObj = eventBus,
    pollIntervalMs = SYNC_POLL_INTERVAL_MS,
    minIntervalMs = DEFAULT_MIN_INTERVAL_MS,
    nowFn = () => Date.now(),
  } = {},
) {
  if (isWebModeValue || !inTauriFn()) {
    return () => {};
  }

  let disposed = false;
  let inFlight = null;
  let lastTriggerAt = 0;
  let unlistenTauri = null;
  let tauriEventAttached = false;

  const triggerSync = async ({ force = false } = {}) => {
    if (disposed) return null;
    if (typeof document !== "undefined" && document.visibilityState === "hidden") {
      return null;
    }
    const now = nowFn();
    if (!force && now - lastTriggerAt < minIntervalMs) {
      return null;
    }
    if (inFlight) {
      return inFlight;
    }
    lastTriggerAt = now;
    inFlight = (async () => {
      try {
        const completed = await isWizardCompletedFn();
        if (!completed || disposed) return null;
        const result = await runCloudSyncFn();
        if (!disposed && !tauriEventAttached && result?.remote_changed) {
          eventBusObj.emit(CLOUD_SYNC_UPDATED, result);
        }
        return result;
      } catch {
        return null;
      } finally {
        inFlight = null;
      }
    })();
    return inFlight;
  };

  Promise.resolve(
    listenFn("cloud-sync-updated", (event) => {
      if (!disposed) {
        eventBusObj.emit(CLOUD_SYNC_UPDATED, event?.payload ?? null);
      }
    }),
  )
    .then((unlisten) => {
      if (disposed) {
        unlisten?.();
        return;
      }
      tauriEventAttached = typeof unlisten === "function";
      unlistenTauri = unlisten;
    })
    .catch(() => {
      tauriEventAttached = false;
    });

  const onVisibilityChange = () => {
    if (document.visibilityState === "visible") {
      triggerSync();
    }
  };
  const onFocus = () => {
    triggerSync();
  };

  if (typeof document !== "undefined") {
    document.addEventListener("visibilitychange", onVisibilityChange);
  }
  if (typeof window !== "undefined") {
    window.addEventListener("focus", onFocus);
  }

  const removeAfterEach = router?.afterEach
    ? router.afterEach((to) => {
        if (SYNC_ON_ROUTE_NAMES.has(to?.name)) {
          triggerSync();
        }
      })
    : () => {};

  const timer =
    pollIntervalMs > 0
      ? setInterval(() => {
          triggerSync();
        }, pollIntervalMs)
      : null;

  return () => {
    disposed = true;
    removeAfterEach?.();
    if (timer !== null) clearInterval(timer);
    if (typeof document !== "undefined") {
      document.removeEventListener("visibilitychange", onVisibilityChange);
    }
    if (typeof window !== "undefined") {
      window.removeEventListener("focus", onFocus);
    }
    unlistenTauri?.();
    unlistenTauri = null;
  };
}
