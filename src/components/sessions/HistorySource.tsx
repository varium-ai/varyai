import { historyModel } from "./historyDisplay";
import { HistoryCostBreakdown } from "./HistoryCostBreakdown";
import { HistoryTokenUsage, recordedTokenMetrics } from "./HistoryTokenUsage";
import { CircleHelp, Terminal, Zap } from "lucide-react";
import { Portal as TooltipPortal } from "@radix-ui/react-tooltip";
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { useTranslation } from "react-i18next";
import type { HistoryRoute, HistoryRow } from "@/lib/api/sessions";

export function HistorySource({
  route,
  row,
  project,
}: {
  route?: HistoryRoute;
  row?: HistoryRow;
  project?: string | null;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || "en";
  const rate = row?.metrics?.cacheHitRate ?? route?.metrics?.cacheHitRate;
  const saved = row?.metrics?.cacheSavedUsd ?? route?.metrics?.cacheSavedUsd;
  const redactions = row?.metrics?.redactions || route?.metrics?.redactions;
  const costUsd = row?.costUsd ?? route?.costUsd;
  const costStatus = row?.costUsd != null ? row.costStatus : route?.costStatus;
  const modelCosts = row?.modelCosts?.length
    ? row.modelCosts
    : route?.modelCosts;
  const { label, provider } = historyModel(row, route);
  const fields = [
    t(route ? "sessionHistory.observed" : "sessionHistory.local"),
    label,
    !provider &&
      row?.modelGateway &&
      t("sessionHistory.unrecordedProviderVia", { gateway: row.modelGateway }),
    rate != null &&
      Number.isFinite(rate) &&
      rate >= 0 &&
      rate <= 1 &&
      t("sessionHistory.cacheHit", {
        rate: rate.toLocaleString(locale, {
          style: "percent",
          maximumFractionDigits: 2,
        }),
      }),
    saved &&
      t("sessionHistory.cacheSavings", {
        amount: Number(saved).toLocaleString(locale, {
          style: "currency",
          currency: "USD",
          currencyDisplay: "narrowSymbol",
          maximumFractionDigits: 8,
        }),
      }),
    redactions && t("sessionHistory.redactionCount", { count: redactions }),
    project,
  ];
  return (
    <div className="history-source">
      {route ? <Zap size={14} /> : <Terminal size={14} />}
      <div className="history-source-details">
        <span>{fields.filter(Boolean).join(" · ")}</span>
        <div className="history-source-metrics">
          <HistoryTokenUsage
            metrics={recordedTokenMetrics(row?.metrics, route?.metrics)}
          />
          <HistoryCostBreakdown
            costUsd={costUsd}
            costStatus={costStatus}
            modelCosts={modelCosts}
            costCredits={row?.costCredits}
          />
          {row && (
            <TooltipProvider delayDuration={150}>
              <Tooltip>
                <TooltipTrigger asChild>
                  <button
                    type="button"
                    aria-label={t("sessionHistory.scopeHelp")}
                    className="history-scope-help"
                  >
                    <CircleHelp size={14} aria-hidden />
                  </button>
                </TooltipTrigger>
                <TooltipPortal>
                  <TooltipContent
                    side="bottom"
                    align="end"
                    collisionPadding={12}
                    className="space-y-2 py-3 leading-5"
                  >
                    <p>{t("sessionHistory.transcriptScopeHelp")}</p>
                    <p>{t("sessionHistory.accountingScopeHelp")}</p>
                  </TooltipContent>
                </TooltipPortal>
              </Tooltip>
            </TooltipProvider>
          )}
        </div>
      </div>
    </div>
  );
}
