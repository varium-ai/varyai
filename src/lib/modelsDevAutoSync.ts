import { usageApi } from "@/lib/api/usage";
import {
  fetchModelsDevPricing,
  flattenModels,
  resolveModelsDevSelection,
  toModelPricing,
  normalizeModelIdForPricing,
} from "@/lib/modelsDevPricing";
import type { ModelsDevSyncState } from "@/types/usage";

export interface ModelsDevSyncResult {
  skipped: boolean;
  selected: number;
  imported: number;
  changed: number;
  syncedAt: number | null;
}

export const MODELS_DEV_SYNC_CONFIG_QUERY_KEY = [
  "models-dev-sync-config",
] as const;
export const MODELS_DEV_STARTUP_SYNC_INTERVAL_MS = 24 * 60 * 60 * 1000;
export const MODELS_DEV_MISSING_SYNC_INTERVAL_MS = 6 * 60 * 60 * 1000;
export const MODELS_DEV_CHECK_INTERVAL_MS = 60 * 60 * 1000;
const MODELS_DEV_FAILURE_RETRY_MS = 60 * 60 * 1000;
let inFlight: Promise<ModelsDevSyncResult> | null = null;
let retryAfter = 0;

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error);

export async function syncModelsDevPricing(
  state?: ModelsDevSyncState,
  force = false,
): Promise<ModelsDevSyncResult> {
  if (inFlight) return inFlight;
  inFlight = runSync(state, force).finally(() => {
    inFlight = null;
  });
  return inFlight;
}

async function runSync(
  state?: ModelsDevSyncState,
  force = false,
): Promise<ModelsDevSyncResult> {
  const initialState = state ?? (await usageApi.getModelsDevSyncConfig());
  const recentlySynced =
    initialState.config.lastSyncAt !== null &&
    Date.now() - initialState.config.lastSyncAt <
      (initialState.missingModelIds?.length
        ? MODELS_DEV_MISSING_SYNC_INTERVAL_MS
        : MODELS_DEV_STARTUP_SYNC_INTERVAL_MS);
  if (
    !force &&
    (!initialState.config.autoSyncEnabled ||
      recentlySynced ||
      Date.now() < retryAfter)
  ) {
    return {
      skipped: true,
      selected: 0,
      imported: 0,
      changed: 0,
      syncedAt: initialState.config.lastSyncAt,
    };
  }

  try {
    const data = await fetchModelsDevPricing();
    const latestState = await usageApi.getModelsDevSyncConfig();
    if (!force && !latestState.config.autoSyncEnabled) {
      return {
        skipped: true,
        selected: 0,
        imported: 0,
        changed: 0,
        syncedAt: latestState.config.lastSyncAt,
      };
    }
    const entries = flattenModels(data);
    const selectedEntries = resolveModelsDevSelection(
      entries,
      latestState.config,
    );
    const missing = new Set(
      latestState.missingModelIds?.map(normalizeModelIdForPricing),
    );
    const makers = new Set([
      "openai",
      "anthropic",
      "google",
      "deepseek",
      "xai",
      "alibaba",
      "zai",
      "moonshotai",
      "minimax-cn",
      "xiaomi",
      "longcat",
    ]);
    for (const entry of entries) {
      if (
        missing.has(entry.normalizedId) &&
        makers.has(entry.providerId) &&
        !selectedEntries.some((e) => e.normalizedId === entry.normalizedId) &&
        !latestState.config.excludedCommonModelKeys.includes(entry.key)
      )
        selectedEntries.push(entry);
    }
    const pricing = toModelPricing(selectedEntries);
    const changed = pricing.length
      ? await usageApi.updateModelPricingBatch(pricing, true)
      : 0;
    retryAfter = 0;
    const syncedAt = Date.now();
    await usageApi.recordModelsDevSyncResult(syncedAt, null);
    return {
      skipped: false,
      selected: selectedEntries.length,
      imported: pricing.length,
      changed,
      syncedAt,
    };
  } catch (error) {
    retryAfter = Date.now() + MODELS_DEV_FAILURE_RETRY_MS;
    try {
      await usageApi.recordModelsDevSyncResult(null, errorMessage(error));
    } catch (saveError) {
      console.warn(
        "[models.dev] Failed to persist automatic sync error",
        saveError,
      );
    }
    throw error;
  }
}

let startupSync: Promise<ModelsDevSyncResult> | null = null;

/** Run once per renderer and at most once per interval across WebView rebuilds. */
export function syncModelsDevPricingOnStartup(): Promise<ModelsDevSyncResult> {
  startupSync ??= syncModelsDevPricing();
  return startupSync;
}

/** One scheduler per main renderer; focus also catches time spent suspended. */
export function startModelsDevPricingRefresh(
  onResult: (result: ModelsDevSyncResult) => void,
  onError: (error: unknown) => void,
): () => void {
  let disposed = false;
  const check = () => {
    void syncModelsDevPricing()
      .then((r) => {
        if (!disposed) onResult(r);
      })
      .catch((e) => {
        if (!disposed) onError(e);
      });
  };
  check();
  const timer = window.setInterval(check, MODELS_DEV_CHECK_INTERVAL_MS);
  window.addEventListener("focus", check);
  const visible = () => {
    if (document.visibilityState === "visible") check();
  };
  document.addEventListener("visibilitychange", visible);
  return () => {
    disposed = true;
    window.clearInterval(timer);
    window.removeEventListener("focus", check);
    document.removeEventListener("visibilitychange", visible);
  };
}
