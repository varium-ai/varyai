import type { RoutingTrace, RoutingTraceStep } from "@/lib/api/routingTrace";

export function attemptCandidateIndex(
  trace: RoutingTrace,
  step: RoutingTraceStep,
) {
  const index = step.candidate;
  if (
    step.kind === "attempt" &&
    index != null &&
    Number.isInteger(index) &&
    trace.candidates[index]
  )
    return index;
  return undefined;
}

export function awaitingUpstream(trace: RoutingTrace) {
  const last = trace.steps.at(-1);
  return (
    trace.state === "routing" &&
    !!last &&
    attemptCandidateIndex(trace, last) != null
  );
}

// Measure the gap between requests, so a slow retry keeps its context.
const RETRY_GAP_MS = 60_000;

export function previousFailure(current: RoutingTrace, rows: RoutingTrace[]) {
  const previous = rows.find(
    (row) =>
      row.startedAt < current.startedAt &&
      row.agent === current.agent &&
      row.model === current.model &&
      row.groupName === current.groupName &&
      row.kind === current.kind &&
      row.session === current.session,
  );
  if (!previous || previous.state !== "failed" || !previous.status) return;
  const gap = current.startedAt - previous.startedAt - previous.durationMs;
  if (gap < 0 || gap > RETRY_GAP_MS) return;
  const target = (row: RoutingTrace) => {
    const step = [...row.steps].reverse().find((s) => s.kind === "attempt");
    const index = step && attemptCandidateIndex(row, step);
    return index == null ? undefined : row.candidates[index];
  };
  const a = target(current);
  const b = target(previous);
  if (
    a &&
    b &&
    a.providerId === b.providerId &&
    a.sourceProviderId === b.sourceProviderId &&
    a.account?.id === b.account?.id &&
    a.model === b.model &&
    a.fixedEffort === b.fixedEffort
  )
    return previous;
}
