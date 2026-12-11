import type { HistoryCleanupEffect, HistoryRow } from "@/lib/api/sessions";

export function cleanupEffect(row: HistoryRow): HistoryCleanupEffect {
  if (row.trashable === false) return "unsupported";
  // Older responses do not establish native deletion capability.
  return row.cleanupEffect ?? "varyOnly";
}

export function cleanupLabel(effect: HistoryCleanupEffect): string {
  return `sessionHistory.cleanup.${effect}`;
}
