import { OptionSelect } from "@/components/ui/option-select";
import { useEffect, useId, useState } from "react";
import { CheckCircle2, ChevronDown } from "lucide-react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  agentRewardsApi,
  type RewardApp,
  type AgentRewardStatus,
} from "@/lib/api/agent-rewards";
import { settingsApi } from "@/lib/api/settings";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import {
  CheckinAccountTools,
  CheckinNotice,
  CheckinProgress,
  QoderCheckinProgress,
  TraeCheckinProgress,
} from "./CheckinProgress";
import "./daily-checkin.css";

export function AgentRewardsPanel({
  app,
  embedded = false,
}: {
  app: RewardApp;
  embedded?: boolean;
}) {
  const { t } = useTranslation();
  const detailsId = useId();
  const accountId = useId();
  const autoId = useId();
  const [expanded, setExpanded] = useState(false);
  const [loginId, setLoginId] = useState<string | null>(null);
  const client = useQueryClient();
  const queryKey = ["agentRewards", app];
  const query = useQuery({
    queryKey,
    queryFn: () => agentRewardsApi.status(app),
    staleTime: 60_000,
    refetchInterval: 60_000,
  });
  const update = async (value: AgentRewardStatus) => {
    await client.cancelQueries({ queryKey });
    client.setQueryData(queryKey, value);
  };
  const claim = useMutation({
    mutationFn: (id: string) => agentRewardsApi.claim(app, id),
    onSuccess: update,
  });
  const auto = useMutation({
    mutationFn: ({ id, enabled }: { id: string; enabled: boolean }) =>
      agentRewardsApi.setAuto(app, id, enabled),
    onSuccess: async (value) => {
      await client.cancelQueries({ queryKey });
      client.setQueryData<AgentRewardStatus>(queryKey, (previous) =>
        previous?.accountId === value.accountId
          ? {
              ...previous,
              autoEnabled: value.autoEnabled,
              autoConfigured: value.autoConfigured,
            }
          : previous,
      );
    },
  });
  const native = useMutation({
    mutationFn: agentRewardsApi.nativeAccount,
    onSuccess: update,
  });
  const authorize = useMutation({
    mutationFn: async () => {
      const login = await agentRewardsApi.startLogin(app);
      try {
        await settingsApi.openExternal(login.url);
      } catch {
        await agentRewardsApi.cancelLogin(app, login.loginId);
        throw new Error("agentRewards.operationFailed");
      }
      return login;
    },
    onSuccess: (login) => setLoginId(login.loginId),
  });
  const login = useQuery({
    queryKey: ["agentRewardsLogin", app, loginId],
    queryFn: () => agentRewardsApi.pollLogin(app, loginId!),
    enabled: !!loginId,
    retry: false,
    refetchInterval: (state) =>
      state.state.error || state.state.data?.complete ? false : 2000,
  });
  useEffect(() => {
    if (login.data?.complete) {
      setLoginId(null);
      void client.invalidateQueries({ queryKey: ["agentRewards", app] });
    }
  }, [login.data, client, app]);
  const cancel = useMutation({
    mutationFn: () => agentRewardsApi.cancelLogin(app, loginId!),
    onSuccess: () => setLoginId(null),
  });
  const forget = useMutation({
    mutationFn: (id: string) => agentRewardsApi.forget(app, id),
    onSuccess: () => client.invalidateQueries({ queryKey }),
  });
  const data = query.data;
  const protectedZcode =
    app === "zcode" && data?.outcome === "credentials_protected";
  const canReadNative =
    app === "qoder" &&
    data?.nativeAvailable &&
    (data.source !== "native" || !data.accountId);
  const browserAccountId =
    data?.browserAccountId ??
    (data?.source !== "native" ? data?.accountId : null);
  const busy =
    claim.isPending ||
    auto.isPending ||
    authorize.isPending ||
    cancel.isPending ||
    forget.isPending ||
    native.isPending ||
    !!loginId;
  const outcome = data?.savedOutcome ?? data?.outcome;
  const complete = outcome && ["claimed", "already_checked"].includes(outcome);
  const hasError =
    claim.isError ||
    auto.isError ||
    authorize.isError ||
    cancel.isError ||
    forget.isError ||
    native.isError;
  return (
    <section aria-label={t("agentRewards.title")} className="mp-checkin">
      <h3 hidden={embedded} className="mp-checkin-heading">
        <button
          type="button"
          aria-expanded={expanded}
          aria-controls={detailsId}
          onClick={() => setExpanded((value) => !value)}
          className="mp-checkin-toggle"
        >
          {t("agentRewards.title")}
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
              data-complete={complete}
              disabled={
                busy ||
                query.isFetching ||
                query.isError ||
                !data?.accountId ||
                data.outcome !== "not_checked"
              }
              onClick={() => {
                auto.reset();
                if (data?.accountId) claim.mutate(data.accountId);
              }}
            >
              {complete && <CheckCircle2 size={15} aria-hidden="true" />}
              {complete
                ? t(
                    app === "zcode"
                      ? data?.credit != null
                        ? "dailyCheckin.claimedReward"
                        : "dailyCheckin.claimed"
                      : data?.credit != null
                        ? "dailyCheckin.todayReward"
                        : "dailyCheckin.todayChecked",
                    { credit: data?.credit },
                  )
                : t(
                    claim.isPending
                      ? "agentRewards.claiming"
                      : app === "zcode" && data?.outcome === "own_app_required"
                        ? "agentRewards.verificationRequired"
                        : "agentRewards.claim",
                  )}
            </Button>
          </div>
        </div>
        <div className="mp-checkin-accounts">
          <div className="mp-checkin-field">
            <label htmlFor={accountId}>{t("agentRewards.account")}</label>
            <OptionSelect
              id={accountId}
              value={data?.accountId ?? ""}
              disabled={
                busy || query.isFetching || query.isError || !data?.accountId
              }
            >
              <option value={data?.accountId ?? ""}>
                {data?.label ??
                  t(
                    data?.savedOutcome
                      ? "agentRewards.savedAccount"
                      : protectedZcode
                        ? "agentRewards.zcodeProtectedAccount"
                        : "agentRewards.outcomes.sign_in_required",
                  )}
              </option>
            </OptionSelect>
          </div>
          <CheckinAccountTools>
            <p>{t(`agentRewards.descriptions.${app}`)}</p>
            {!protectedZcode && (app === "zcode" || app === "trae") && (
              <p>{t("agentRewards.nativeAccountManagement")}</p>
            )}
            <Button
              variant="ghost"
              size="sm"
              className="mp-checkin-button mp-checkin-quiet"
              disabled={busy || query.isFetching}
              onClick={() => {
                if (canReadNative) native.mutate();
                else void query.refetch();
              }}
            >
              {t("agentRewards.refresh")}
            </Button>
            {app === "qoder" && (
              <>
                {canReadNative && (
                  <Button
                    variant="outline"
                    size="sm"
                    className="mp-checkin-button"
                    disabled={busy || query.isFetching}
                    onClick={() => native.mutate()}
                  >
                    {t("agentRewards.readNative")}
                  </Button>
                )}
                <Button
                  variant="outline"
                  size="sm"
                  className="mp-checkin-button"
                  disabled={busy}
                  onClick={() => authorize.mutate()}
                >
                  {t("agentRewards.authorize")}
                </Button>
                {browserAccountId && (
                  <Button
                    variant="ghost"
                    size="sm"
                    className="mp-checkin-button mp-checkin-quiet"
                    disabled={busy}
                    onClick={() => forget.mutate(browserAccountId)}
                  >
                    {t("agentRewards.forget")}
                  </Button>
                )}
              </>
            )}
          </CheckinAccountTools>
        </div>
        {app === "qoder" && data?.source && data.accountId && (
          <p className="mp-checkin-muted">
            {t(`agentRewards.sources.${data.source}`)}
          </p>
        )}
        {canReadNative && (
          <p className="mp-checkin-muted">
            {t("agentRewards.nativeAccessHint")}
          </p>
        )}
        {loginId && (
          <div className="mp-checkin-actions">
            <p role="status">
              {t(
                login.isError
                  ? "agentRewards.loginFailed"
                  : "agentRewards.loginWaiting",
              )}
            </p>
            <Button
              variant="ghost"
              size="sm"
              className="mp-checkin-button"
              disabled={cancel.isPending}
              onClick={() => cancel.mutate()}
            >
              {t("common.cancel")}
            </Button>
          </div>
        )}
        {query.isError ? (
          <p role="alert" className="mp-checkin-error">
            {t("agentRewards.operationFailed")}
          </p>
        ) : data ? (
          <div
            role="status"
            className="mp-checkin-status"
            data-complete={complete}
          >
            <p className="mp-checkin-outcome" data-complete={complete}>
              {t(
                app === "zcode" && data?.outcome === "own_app_required"
                  ? "agentRewards.zcodeVerificationHint"
                  : protectedZcode && !data.savedOutcome
                    ? "agentRewards.zcodeProtectedHint"
                    : `agentRewards.outcomes.${outcome}`,
              )}
            </p>
            {data.savedOutcome && (
              <p className="mp-checkin-muted">
                {t("agentRewards.savedResult")}{" "}
                {t(
                  protectedZcode
                    ? "agentRewards.zcodeProtectedHint"
                    : `agentRewards.outcomes.${data.outcome}`,
                )}
              </p>
            )}
            {!complete && data.credit != null && (
              <p>{t("agentRewards.available", { credit: data.credit })}</p>
            )}
            {data.checkedAt != null && (
              <p className="mp-checkin-muted">
                {t("agentRewards.lastChecked", {
                  time: new Date(data.checkedAt).toLocaleString(),
                })}
              </p>
            )}
          </div>
        ) : (
          <p role="status" className="mp-checkin-muted">
            {t("common.loading")}
          </p>
        )}
        {app === "qoder" ? (
          <QoderCheckinProgress
            day={data?.rewardDay}
            confirmedDates={data?.confirmedDates}
          />
        ) : app === "trae" ? (
          <TraeCheckinProgress
            confirmedDates={data?.accountId ? data.confirmedDates : undefined}
            confirmedUntil={complete ? data?.nextCheckAt : null}
          />
        ) : (
          <CheckinProgress
            current={{
              complete: !!complete,
              label: "agentRewards.currentWindow",
            }}
          />
        )}
        <div className="mp-checkin-auto">
          <div>
            <label htmlFor={autoId}>{t("agentRewards.autoLabel")}</label>
            <p className="mp-checkin-muted">{t("agentRewards.autoHint")}</p>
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
                : ((data?.accountId
                    ? data.autoEnabled
                    : data?.autoConfigured) ?? false)
            }
            disabled={
              !data?.accountId || !!data.savedOutcome || busy || query.isError
            }
            onCheckedChange={(enabled) => {
              claim.reset();
              if (data?.accountId) auto.mutate({ id: data.accountId, enabled });
            }}
          />
        </div>
        {hasError && (
          <p role="alert" className="mp-checkin-error">
            {t("agentRewards.operationFailed")}
          </p>
        )}
        <CheckinNotice />
      </div>
    </section>
  );
}
