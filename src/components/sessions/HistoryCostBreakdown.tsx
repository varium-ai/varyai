import { useState } from "react";
import { Portal as TooltipPortal } from "@radix-ui/react-tooltip";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import type { HistoryCostStatus, HistoryModelCost } from "@/lib/api/sessions";

export function parseCostNumber(costUsd?: string | null): number {
  return costUsd && /^\d+(?:\.\d+)?$/.test(costUsd) ? Number(costUsd) : NaN;
}

export function formatUsdAmount(amount: number, locale: string): string {
  const format = (n: number) =>
    n.toLocaleString(locale || "en", {
      style: "currency",
      currency: "USD",
      currencyDisplay: "narrowSymbol",
      minimumFractionDigits: 2,
      maximumFractionDigits: 6,
    });
  return amount > 0 && amount < 0.000001
    ? `<${format(0.000001)}`
    : format(amount);
}

export function formatCostStatusName(
  t: TFunction,
  costStatus?: HistoryCostStatus | null,
): string {
  if (costStatus === "complete") return t("sessionHistory.costStatusComplete");
  if (costStatus === "partial") return t("sessionHistory.costStatusPartial");
  if (costStatus === "estimated")
    return t("sessionHistory.costStatusEstimated");
  if (costStatus === "free") return t("sessionHistory.costStatusFree");
  return t("sessionHistory.costUnknown");
}

export function formatCostBadgeText(
  t: TFunction,
  locale: string,
  costUsd?: string | null,
  costStatus?: HistoryCostStatus | null,
  costCredits?: string | null,
): { text: string | undefined; priced: boolean } {
  const amount = parseCostNumber(costUsd);
  const priced = Number.isFinite(amount);
  const credits =
    costCredits && /^\d+(?:\.\d+)?$/.test(costCredits)
      ? t("sessionHistory.costCredits", { amount: costCredits })
      : undefined;
  const formattedAmount = priced ? formatUsdAmount(amount, locale) : undefined;
  const text = priced
    ? costStatus === "free"
      ? t("sessionHistory.costFreeLabel")
      : costStatus === "partial"
        ? t("sessionHistory.costPartialLabel", { amount: formattedAmount })
        : costStatus === "estimated"
          ? t("sessionHistory.costEstimatedLabel", { amount: formattedAmount })
          : formattedAmount
    : credits;
  return { text, priced };
}

export function formatModelCostResult(
  t: TFunction,
  locale: string,
  entry: HistoryModelCost,
): string {
  const amount = parseCostNumber(entry.costUsd);
  if (!Number.isFinite(amount)) {
    return t("sessionHistory.costUnpriced");
  }
  if (entry.costStatus === "free") {
    return t("sessionHistory.costFreeLabel");
  }
  const formatted = formatUsdAmount(amount, locale);
  if (entry.costStatus === "partial") {
    return t("sessionHistory.costPartialLabel", { amount: formatted });
  }
  if (entry.costStatus === "estimated") {
    return t("sessionHistory.costEstimatedLabel", { amount: formatted });
  }
  return formatted;
}

export function formatCostTitle(
  t: TFunction,
  locale: string,
  costUsd?: string | null,
  costStatus?: HistoryCostStatus | null,
  modelCosts?: HistoryModelCost[] | null,
  priced?: boolean,
): string {
  const isPriced = priced ?? Number.isFinite(parseCostNumber(costUsd));
  const summary = isPriced
    ? costStatus === "free"
      ? t("sessionHistory.costFree")
      : costStatus === "partial"
        ? t("sessionHistory.costPartial", { amount: costUsd })
        : costStatus === "estimated"
          ? t("sessionHistory.costEstimated", { amount: costUsd })
          : costStatus === "complete"
            ? t("sessionHistory.costComplete", { amount: costUsd })
            : t("sessionHistory.costRecorded", { amount: costUsd })
    : t("sessionHistory.creditsRecorded");
  if (!isPriced || !modelCosts || modelCosts.length <= 1) {
    return summary;
  }
  const lines = modelCosts.map(
    (entry) => `${entry.model}: ${formatModelCostResult(t, locale, entry)}`,
  );
  return `${summary}\n${lines.join("\n")}`;
}

export function HistoryCostBreakdown({
  costUsd,
  costStatus,
  modelCosts,
  costCredits,
}: {
  costUsd?: string | null;
  costStatus?: HistoryCostStatus | null;
  modelCosts?: HistoryModelCost[] | null;
  costCredits?: string | null;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || "en";
  const [pinnedOpen, setPinnedOpen] = useState(false);
  const [hoverOpen, setHoverOpen] = useState(false);

  const items = modelCosts?.filter((entry) => Boolean(entry.model)) ?? [];
  const { text, priced } = formatCostBadgeText(
    t,
    locale,
    costUsd,
    costStatus,
    costCredits,
  );
  if (!items.length || (!priced && !text && items.length <= 1)) {
    return null;
  }

  const triggerText = text ?? t("sessionHistory.costUnknown");
  const label = t("sessionHistory.costBreakdownLabel");

  return (
    <div className="history-cost-breakdown" role="group" aria-label={label}>
      <TooltipProvider delayDuration={150}>
        <Tooltip
          open={pinnedOpen || hoverOpen}
          onOpenChange={(next) => {
            setHoverOpen(next);
            if (!next) setPinnedOpen(false);
          }}
        >
          <TooltipTrigger asChild>
            <button
              type="button"
              aria-label={label}
              aria-expanded={pinnedOpen || hoverOpen}
              className="history-cost-trigger"
              data-cost-status={priced ? (costStatus ?? undefined) : undefined}
              onClick={() => setPinnedOpen((prev) => !prev)}
            >
              {triggerText}
            </button>
          </TooltipTrigger>
          <TooltipPortal>
            <TooltipContent
              side="bottom"
              align="start"
              collisionPadding={12}
              className="history-cost-popover space-y-2 py-3 leading-5 tabular-nums"
            >
              <table className="history-cost-table">
                <thead>
                  <tr>
                    <th scope="col">
                      {t("sessionHistory.costBreakdownModel")}
                    </th>
                    <th scope="col">
                      {t("sessionHistory.costBreakdownResult")}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {items.map((entry) => (
                    <tr key={entry.model}>
                      <td>{entry.model}</td>
                      <td
                        data-cost-status={
                          entry.costUsd != null
                            ? (entry.costStatus ?? undefined)
                            : "unpriced"
                        }
                      >
                        {formatModelCostResult(t, locale, entry)}
                      </td>
                    </tr>
                  ))}
                </tbody>
                <tfoot>
                  <tr>
                    <th scope="row">
                      {t("sessionHistory.costBreakdownStatus")}
                    </th>
                    <td
                      data-cost-status={
                        priced ? (costStatus ?? undefined) : "unknown"
                      }
                    >
                      {formatCostStatusName(t, priced ? costStatus : null)}
                    </td>
                  </tr>
                </tfoot>
              </table>
            </TooltipContent>
          </TooltipPortal>
        </Tooltip>
      </TooltipProvider>
    </div>
  );
}
