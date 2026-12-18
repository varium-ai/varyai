import type { TFunction } from "i18next";

const updateReasons = new Set([
  "homebrewTrust",
  "download",
  "verification",
  "archive",
  "running",
  "replace",
  "restore",
  "changed",
  "unsupported",
  "notInstalled",
  "install",
  "network",
  "permissions",
  "diskSpace",
  "runtime",
  "updaterBusy",
  "timeout",
  "cancelled",
  "missingNode",
]);

export function updateFailureReason(
  t: TFunction,
  reason?: string,
): string | undefined {
  return reason && updateReasons.has(reason)
    ? t(`agentUpdates.failureReasons.${reason}`)
    : undefined;
}
