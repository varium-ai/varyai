/**
 * CLI lifecycle failures arrive as plain strings from the native command: a
 * machine-readable code (`cancelled`, `tool_lifecycle_timeout`) or a classified
 * installer failure (`install_failed:<reason>`). The backend never forwards raw
 * installer output, because it can contain local paths, registry URLs or
 * credentials, so the renderer localizes the reason instead of printing it.
 */
export type LifecycleStop = "cancelled" | "timeout" | "failed";

export type LifecycleFailure = {
  stop: LifecycleStop;
  /** Classified reason, localized through `agentInstall.failureReasons`. */
  failureReason?: string;
};

/** Reason codes are short identifiers so a stray error cannot smuggle text. */
const REASON = /^[A-Za-z][A-Za-z]{1,24}$/;
/** `tool_lifecycle_timeout` is the current code; `timeout` stays readable. */
const TIMEOUT_CODES = new Set(["tool_lifecycle_timeout", "timeout"]);

function messageOf(cause: unknown): string {
  if (typeof cause === "string") return cause;
  if (cause instanceof Error) return cause.message;
  return "";
}

export function parseLifecycleError(cause: unknown): LifecycleFailure {
  const [code] = messageOf(cause).trim().split("\n");
  if (code === "cancelled") return { stop: "cancelled" };
  if (TIMEOUT_CODES.has(code)) return { stop: "timeout" };
  const [kind, reason] = code.split(":");
  if (kind === "install_failed" && reason && REASON.test(reason)) {
    return { stop: "failed", failureReason: reason };
  }
  return { stop: "failed" };
}
