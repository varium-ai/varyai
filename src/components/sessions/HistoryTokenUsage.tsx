import { Fragment } from "react";
import { Portal as TooltipPortal } from "@radix-ui/react-tooltip";
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { useTranslation } from "react-i18next";
import type { HistoryMetrics } from "@/lib/api/sessions";

export function recordedTokenMetrics(
  primary?: HistoryMetrics,
  fallback?: HistoryMetrics,
) {
  const hasTokens = (metrics?: HistoryMetrics) =>
    [
      metrics?.totalTokens,
      metrics?.inputTokens,
      metrics?.outputTokens,
      metrics?.cacheReadTokens,
      metrics?.cacheCreationTokens,
    ].some((value) => value != null);
  return hasTokens(primary) ? primary : fallback;
}

const compact = new Intl.NumberFormat("en", {
  notation: "compact",
  maximumFractionDigits: 1,
});

const UNKNOWN_BREAKDOWN_KEYS = [
  "sessionHistory.inputTokensUnknown",
  "sessionHistory.outputTokensUnknown",
  "sessionHistory.cacheReadTokensUnknown",
  "sessionHistory.cacheWriteTokensUnknown",
] as const;

export function HistoryTokenUsage({ metrics }: { metrics?: HistoryMetrics }) {
  const { t, i18n } = useTranslation();
  const counters = [
    metrics?.inputTokens,
    metrics?.outputTokens,
    metrics?.cacheReadTokens,
    metrics?.cacheCreationTokens,
  ];
  const recordedTotal = metrics?.totalTokens;
  const isInvalidCounter = (value: number | null | undefined) =>
    value != null && (!Number.isSafeInteger(value) || value < 0);
  if (isInvalidCounter(recordedTotal) || counters.some(isInvalidCounter))
    return null;

  const hasBreakdown = counters.some((value) => value != null);
  const breakdownTotal = counters.reduce<number>(
    (sum, value) => sum + (value ?? 0),
    0,
  );
  if (!Number.isSafeInteger(breakdownTotal)) return null;

  const unknownBreakdown =
    recordedTotal != null &&
    recordedTotal > 0 &&
    (!hasBreakdown || breakdownTotal === 0);
  if (!hasBreakdown && !unknownBreakdown) return null;

  const total = unknownBreakdown ? recordedTotal : breakdownTotal;
  const inputCounters = [
    metrics?.inputTokens,
    metrics?.cacheReadTokens,
    metrics?.cacheCreationTokens,
  ];
  const totalInput =
    !unknownBreakdown && inputCounters.every((value) => value != null)
      ? inputCounters.reduce<number>((sum, value) => sum + (value ?? 0), 0)
      : null;
  const complete =
    !unknownBreakdown && counters.every((value) => value != null);
  const format = (value: number) => value.toLocaleString(i18n.language || "en");
  const cached =
    !unknownBreakdown &&
    metrics?.cacheReadTokens != null &&
    metrics.cacheCreationTokens != null
      ? metrics.cacheReadTokens + metrics.cacheCreationTokens
      : null;
  const totalKey =
    complete || unknownBreakdown
      ? "sessionHistory.tokenCount"
      : "sessionHistory.partialTokenCount";
  const summary = unknownBreakdown
    ? [t("sessionHistory.compactTotal", { amount: compact.format(total) })]
    : [
        t(complete ? "sessionHistory.compactTotal" : totalKey, {
          amount: compact.format(total),
        }),
        metrics?.inputTokens != null &&
          t("sessionHistory.compactInput", {
            amount: compact.format(metrics.inputTokens),
          }),
        metrics?.outputTokens != null &&
          t("sessionHistory.outputTokens", {
            amount: compact.format(metrics.outputTokens),
          }),
        cached != null &&
          t("sessionHistory.compactCache", { amount: compact.format(cached) }),
      ].filter(Boolean);
  const label = t("sessionHistory.tokenUsage");
  return (
    <div className="history-token-usage" role="group" aria-label={label}>
      <TooltipProvider delayDuration={150}>
        <Tooltip>
          <TooltipTrigger asChild>
            <button
              type="button"
              aria-label={label}
              className="history-token-trigger"
            >
              {summary.map((line, index) => (
                <Fragment key={index}>
                  {index > 0 && " · "}
                  <span>{line}</span>
                </Fragment>
              ))}
            </button>
          </TooltipTrigger>
          <TooltipPortal>
            <TooltipContent
              side="bottom"
              align="start"
              collisionPadding={12}
              className="space-y-2 py-3 leading-5 tabular-nums"
            >
              <strong>{t(totalKey, { amount: format(total) })}</strong>
              <p className="max-w-sm text-muted-foreground">
                {t("sessionHistory.accountingScopeHelp")}
              </p>
              <ul className="grid gap-x-4 sm:grid-cols-2">
                {unknownBreakdown ? (
                  UNKNOWN_BREAKDOWN_KEYS.map((key) => (
                    <li key={key}>{t(key)}</li>
                  ))
                ) : (
                  <>
                    {totalInput != null && (
                      <li>
                        {t("sessionHistory.totalInputTokens", {
                          amount: format(totalInput),
                        })}
                      </li>
                    )}
                    {counters.map((value, index) =>
                      value == null ? null : (
                        <li key={index}>
                          {t(
                            [
                              "sessionHistory.inputTokens",
                              "sessionHistory.outputTokens",
                              "sessionHistory.cacheReadTokens",
                              "sessionHistory.cacheWriteTokens",
                            ][index],
                            { amount: format(value) },
                          )}
                        </li>
                      ),
                    )}
                  </>
                )}
              </ul>
              {metrics?.usageBreakdown?.length ? (
                <ul className="space-y-1 border-t border-border pt-2">
                  {metrics.usageBreakdown.map((part) => {
                    const values = [
                      part.inputTokens,
                      part.outputTokens,
                      part.cacheReadTokens,
                      part.cacheCreationTokens,
                    ];
                    const total = values.reduce((sum, value) => sum + value, 0);
                    if (
                      !values.every(
                        (value) => Number.isSafeInteger(value) && value >= 0,
                      ) ||
                      !Number.isSafeInteger(total)
                    )
                      return null;
                    const labels = {
                      main: "scopeMain",
                      subagent: "scopeSubagent",
                      auxiliary: "scopeAuxiliary",
                      unclassified: "scopeUnclassified",
                    } as const;
                    if (!(part.kind in labels)) return null;
                    return (
                      <li key={part.kind}>
                        {t("sessionHistory." + labels[part.kind])}:{" "}
                        {format(total)}
                        {part.costUsd && /^\d+(?:\.\d+)?$/.test(part.costUsd)
                          ? " · $" + part.costUsd
                          : " · " + t("sessionHistory.scopeCostUnknown")}
                      </li>
                    );
                  })}
                </ul>
              ) : null}
              <p className="border-t border-border pt-2 text-muted-foreground">
                {t("sessionHistory.scopeMainHelp")}
              </p>
              <p className="text-muted-foreground">
                {t("sessionHistory.inputTokenFormula")}
              </p>
            </TooltipContent>
          </TooltipPortal>
        </Tooltip>
      </TooltipProvider>
    </div>
  );
}
