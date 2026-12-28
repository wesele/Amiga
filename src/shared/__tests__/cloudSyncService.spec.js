import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installCloudSyncService, CLOUD_SYNC_UPDATED } from "@/shared/cloudSyncService.js";
import { eventBus } from "@/shared/eventBus.js";

describe("cloudSyncService", () => {
  let cleanups = [];

  beforeEach(() => {
    cleanups = [];
  });

  afterEach(() => {
    cleanups.forEach((fn) => fn());
    vi.useRealTimers();
  });

  it("no-ops when not in Tauri", () => {
    const runCloudSyncFn = vi.fn();
    const stop = installCloudSyncService(
      { afterEach: () => () => {} },
      { inTauriFn: () => false, runCloudSyncFn },
    );
    cleanups.push(stop);
    window.dispatchEvent(new Event("focus"));
    expect(runCloudSyncFn).not.toHaveBeenCalled();
  });

  it("forwards Tauri cloud-sync-updated events to eventBus", async () => {
    let listenerCb = null;
    const listenFn = vi.fn((_name, cb) => {
      listenerCb = cb;
      return Promise.resolve(() => {});
    });
    const received = [];
    const off = eventBus.on(CLOUD_SYNC_UPDATED, (p) => received.push(p));
    cleanups.push(off);

    const stop = installCloudSyncService(
      { afterEach: () => () => {} },
      {
        inTauriFn: () => true,
        isWebModeValue: false,
        listenFn,
        pollIntervalMs: 0,
      },
    );
    cleanups.push(stop);

    await Promise.resolve();
    listenerCb({ payload: { direction: "pull" } });
    expect(received).toEqual([{ direction: "pull" }]);
  });

  it("triggers throttled sync on focus, route entry, and polling", async () => {
    vi.useFakeTimers();
    let now = 10_000;
    let routeCb = null;
    const runCloudSyncFn = vi.fn().mockResolvedValue({ direction: "noop", remote_changed: false });
    const stop = installCloudSyncService(
      {
        afterEach: (cb) => {
          routeCb = cb;
          return () => {};
        },
      },
      {
        inTauriFn: () => true,
        isWebModeValue: false,
        isWizardCompletedFn: vi.fn().mockResolvedValue(true),
        runCloudSyncFn,
        listenFn: vi.fn().mockResolvedValue(() => {}),
        pollIntervalMs: 20_000,
        minIntervalMs: 4_000,
        nowFn: () => now,
      },
    );
    cleanups.push(stop);

    window.dispatchEvent(new Event("focus"));
    await Promise.resolve();
    await Promise.resolve();
    expect(runCloudSyncFn).toHaveBeenCalledTimes(1);

    // Within minIntervalMs -> throttled
    now += 1_000;
    routeCb({ name: "vocab" });
    await Promise.resolve();
    expect(runCloudSyncFn).toHaveBeenCalledTimes(1);

    // After minIntervalMs -> allowed
    now += 4_000;
    routeCb({ name: "vocab" });
    await Promise.resolve();
    await Promise.resolve();
    expect(runCloudSyncFn).toHaveBeenCalledTimes(2);

    // Periodic poll
    now += 20_000;
    vi.advanceTimersByTime(20_000);
    await Promise.resolve();
    await Promise.resolve();
    expect(runCloudSyncFn).toHaveBeenCalledTimes(3);
  });
});
