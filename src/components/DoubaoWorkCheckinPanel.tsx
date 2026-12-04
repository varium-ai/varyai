import { OptionSelect } from "@/components/ui/option-select";
import { useId, useState } from "react";
import { CheckCircle2, ChevronDown } from "lucide-react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  doubaoCheckinApi,
  type DoubaoCheckinStatus,
} from "@/lib/api/doubao-checkin";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import {
  CheckinAccountTools,
  CheckinNotice,
  CalendarCheckinProgress,
} from "./CheckinProgress";
import "./daily-checkin.css";

const queryKey = ["doubaoCheckin"];

export function DoubaoWorkCheckinPanel({
  embedded = false,
  selectedAccountId,
  onSelectedAccountChange,
}: {
  embedded?: boolean;
  selectedAccountId?: string | null;
  onSelectedAccountChange?: (id: string) => void;
}) {
  const { t } = useTranslation();
  const accountId = useId();
  const autoId = useId();
  const detailsId = useId();
  const [expanded, setExpanded] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const client = useQueryClient();
  const query = useQuery({
    queryKey,
    queryFn: doubaoCheckinApi.accounts,
    staleTime: 60_000,
    refetchInterval: 60_000,
  });
  const selected =
    query.data?.accounts.find(
      (account) =>
        account.id ===
        (selectedAccountId ??
          selectedId ??
          query.data.accounts.find((a) => a.current)?.id),
    ) ?? (!query.data?.connected ? query.data?.accounts[0] : undefined);
  const update = (value: DoubaoCheckinStatus) =>
    client.setQueryData(queryKey, value);
  const claim = useMutation({
    mutationFn: (id: string) => doubaoCheckinApi.checkIn(id),
    onSuccess: update,
  });
  const auto = useMutation({
    mutationFn: ({ id, enabled }: { id: string; enabled: boolean }) =>
      doubaoCheckinApi.setAutoEnabled(id, enabled),
    onSuccess: (value, { id }) => {
      const saved = value.accounts.find((account) => account.id === id);
      if (!saved) return;
      client.setQueryData<DoubaoCheckinStatus>(
        queryKey,
        (previous) =>
          previous && {
            ...previous,
            autoConfigured: value.autoConfigured,
            accounts: previous.accounts.map((account) =>
              account.id === id
                ? { ...account, autoEnabled: saved.autoEnabled }
                : account,
            ),
          },
      );
    },
  });
  const busy = claim.isPending || auto.isPending;
  const canClaim =
    query.data?.connected &&
    selected &&
    !["claimed", "already_checked", "inactive"].includes(selected.outcome);
  const hasReward =
    selected && ["claimed", "already_checked"].includes(selected.outcome);

  return (
    <section aria-label={t("doubaowork.checkin.title")} className="mp-checkin">
      <h3 hidden={embedded} className="mp-checkin-heading">
        <button
          type="button"
          aria-expanded={expanded}
          aria-controls={detailsId}
          onClick={() => setExpanded((value) => !value)}
          className="mp-checkin-toggle"
        >
          {t("doubaowork.checkin.title")}
          <ChevronDown aria-hidden="true" />
        </button>
      </h3>
      <div
        id={detailsId}
        hidden={!embedded && !expanded}
        className="mp-checkin-body"
      >
        <div className="mp-checkin-intro">
          <div className="mp-checkin-actions">
            <Button
              variant="outline"
              size="sm"
              className="mp-checkin-button mp-checkin-primary"
              data-complete={hasReward}
              disabled={!canClaim || busy || query.isError}
              onClick={() => {
                auto.reset();
                if (selected) claim.mutate(selected.id);
              }}
            >
              {hasReward && <CheckCircle2 size={15} aria-hidden="true" />}
              {hasReward
                ? t(
                    selected?.credit != null
                      ? "dailyCheckin.todayReward"
                      : "dailyCheckin.todayChecked",
                    { credit: selected?.credit },
                  )
                : t(
                    claim.isPending
                      ? "doubaowork.checkin.checking"
                      : selected && !selected.current
                        ? "doubaowork.checkin.switchAndCheckin"
                        : "doubaowork.checkin.checkNow",
                  )}
            </Button>
          </div>
        </div>
        <div className="mp-checkin-accounts">
          <div className="mp-checkin-field">
            <label htmlFor={accountId}>{t("doubaowork.checkin.account")}</label>
            <OptionSelect
              id={accountId}
              value={selected?.id ?? ""}
              disabled={busy || !query.data?.accounts.length}
              onValueChange={(value) => {
                setSelectedId(value);
                onSelectedAccountChange?.(value);
                claim.reset();
                auto.reset();
              }}
            >
              {!selected && (
                <option value="">
                  {t("doubaowork.checkin.selectAccount")}
                </option>
              )}
              {query.data?.accounts.map((account) => (
                <option key={account.id} value={account.id}>
                  {account.label}
                  {account.current
                    ? ` (${t("doubaowork.checkin.currentAccount")})`
                    : ""}
                </option>
              ))}
            </OptionSelect>
          </div>
          <CheckinAccountTools>
            <p>{t("doubaowork.checkin.description")}</p>
            <Button
              variant="ghost"
              size="sm"
              className="mp-checkin-button mp-checkin-quiet"
              disabled={busy || query.isFetching}
              onClick={() => void query.refetch()}
            >
              {t("doubaowork.checkin.reload")}
            </Button>
          </CheckinAccountTools>
        </div>
        {selected && !selected.current && canClaim && (
          <p className="mp-checkin-muted">
            {t("doubaowork.checkin.switchHint")}
          </p>
        )}
        {query.isError ? (
          <p role="alert" className="mp-checkin-error">
            {t("doubaowork.checkin.loadFailed")}
          </p>
        ) : query.data ? (
          <div
            role="status"
            className="mp-checkin-status"
            data-complete={hasReward}
          >
            <p className="mp-checkin-outcome" data-complete={hasReward}>
              {t(
                `doubaowork.checkin.outcomes.${selected?.outcome ?? query.data.outcome}`,
              )}
            </p>
            {!query.data.connected && selected && (
              <p className="mp-checkin-muted">
                {t("agentRewards.savedResult")}{" "}
                {t(`doubaowork.checkin.outcomes.${query.data.outcome}`)}
              </p>
            )}
            {hasReward && selected.totalDays != null && (
              <p className="mp-checkin-muted">
                {t("doubaowork.checkin.totalDays", {
                  count: selected.totalDays,
                })}
              </p>
            )}
          </div>
        ) : (
          <p role="status" className="mp-checkin-muted">
            {t("common.loading")}
          </p>
        )}
        <CalendarCheckinProgress
          day={query.data?.day}
          totalDays={selected?.streak}
          confirmedDates={selected?.confirmedDates}
          todayConfirmed={!!hasReward}
          summaryLabel="dailyCheckin.streak"
          summaryDate={new Date().toLocaleDateString()}
        />
        <div className="mp-checkin-auto">
          <div>
            <label htmlFor={autoId}>{t("doubaowork.checkin.autoLabel")}</label>
            <p className="mp-checkin-muted">
              {t("doubaowork.checkin.autoHint")}
            </p>
            {auto.isPending && (
              <p className="mp-checkin-muted" role="status">
                {t("common.saving")}
              </p>
            )}
          </div>
          <Switch
            id={autoId}
            className="mp-switch"
            aria-busy={auto.isPending}
            checked={
              auto.isPending
                ? auto.variables.enabled
                : (selected?.autoEnabled ?? query.data?.autoConfigured ?? false)
            }
            disabled={
              !query.data?.connected || !selected || busy || query.isError
            }
            onCheckedChange={(enabled) => {
              claim.reset();
              if (selected) auto.mutate({ id: selected.id, enabled });
            }}
          />
        </div>
        {(claim.isError || auto.isError) && (
          <p role="alert" className="mp-checkin-error">
            {t("doubaowork.checkin.operationFailed")}
          </p>
        )}
        <CheckinNotice />
      </div>
    </section>
  );
}
