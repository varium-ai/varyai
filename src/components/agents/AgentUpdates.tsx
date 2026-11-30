import { RefreshCw, Download, Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import type { useAgentUpdates } from "@/hooks/useAgentUpdates";
import { Button } from "@/components/ui/button";
import { AppDialog } from "@/components/ui/app-dialog";
import { updatePromptState } from "@/components/agents/updatePrompts";

type Updates = ReturnType<typeof useAgentUpdates>;
export function AgentInstallButton({
  app,
  updates,
  disabled,
  onSelect,
  repair = false,
}: {
  app: AppId;
  updates: Updates;
  disabled: boolean;
  onSelect: () => void;
  repair?: boolean;
}) {
  const { t } = useTranslation();
  const installing = updates.installing === app;
  return (
    <button
      type="button"
      className="mp-agent-update"
      title={t(
        repair
          ? "agentInstall.repairConsent"
          : updates.canInstallCli(app)
            ? "agentInstall.cliHint"
            : "agentInstall.websiteHint",
      )}
      disabled={disabled || updates.busy}
      aria-busy={installing}
      onClick={onSelect}
    >
      {installing ? (
        <Loader2
          size={11}
          className="animate-spin motion-reduce:animate-none"
        />
      ) : (
        <Download size={11} />
      )}
      <span>
        {t(
          repair
            ? installing
              ? "agentInstall.repairing"
              : "agentInstall.repair"
            : installing
              ? "agentInstall.installing"
              : "agentInstall.install",
        )}
      </span>
    </button>
  );
}
export function AgentVersionTag({
  app,
  updates,
  disabled,
}: {
  app: AppId;
  updates: Updates;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const cli = updates.cli.get(app);
  const desktop = updates.desktop?.[app];
  const cliVersion =
    cli?.version ?? (desktop?.source === "cli" ? desktop.version : null);
  const appVersion =
    app !== "codex" && desktop?.source === "desktop" ? desktop.version : null;
  const waitingForExit = updates.deferred.includes(app);
  const updating = updates.active.includes(app);
  const showVersions = updatePromptState.visible;
  if (
    (!showVersions || (!cliVersion && !appVersion)) &&
    !waitingForExit &&
    !updating
  )
    return null;
  const cliLabel =
    app === "codex" || appVersion || desktop?.source === "cli"
      ? `CLI ${cliVersion}`
      : cliVersion;
  const appHint = appVersion ? t("agentUpdates.appHint") : undefined;
  const appTag = showVersions && appVersion && (
    <span className="mp-agent-version" title={appHint}>
      App {appVersion}
    </span>
  );
  const updateLabel = t(
    updating ? "agentUpdates.updating" : "agentUpdates.update",
    { version: appVersion ? desktop?.latest_version : cli?.latest_version },
  );
  return (
    <div className="mp-agent-cli">
      {showVersions && cliVersion && (
        <span className="mp-agent-version">{cliLabel}</span>
      )}
      {appTag}
      {((updatePromptState.visible && updates.updatable.includes(app)) ||
        updating) && (
        <button
          type="button"
          className="mp-agent-update mp-agent-version-update"
          title={appHint}
          disabled={
            disabled ||
            updates.isBusy(app) ||
            !!updates.installTarget ||
            !!updates.installing
          }
          aria-busy={updating}
          onClick={() => void updates.start([app])}
        >
          {updating ? (
            <Loader2
              size={11}
              className="animate-spin motion-reduce:animate-none"
            />
          ) : (
            <Download size={11} />
          )}
          <span>{updateLabel}</span>
        </button>
      )}
      {waitingForExit && (
        <span className="mp-agent-version" role="status">
          {t("agentUpdates.waitingForExit")}
        </span>
      )}
    </div>
  );
}
export function AgentUpdatesBar({
  updates,
  name,
  disabled,
}: {
  updates: Updates;
  name: (app: AppId) => string;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const { progress, active } = updates;
  const results = updates.results.filter(
    (result) => result.outcome !== "deferred",
  );
  const onlyDeferred = updates.results.length > 0 && results.length === 0;
  const changes = results
    .map((r) =>
      t(`agentUpdates.${r.failureReason ? "failedReason" : r.outcome}`, {
        app: name(r.app),
        from: r.from,
        to: r.to,
        reason: r.failureReason
          ? t(`agentUpdates.failureReasons.${r.failureReason}`)
          : undefined,
      }),
    )
    .join(" · ");
  const counts = {
    changed: results.filter((r) => r.outcome === "changed").length,
    failed: results.filter((r) => r.outcome === "failed").length,
    unverified: results.filter((r) => r.outcome === "unverified").length,
    preflightFailed: results.filter((r) => r.outcome === "preflightFailed")
      .length,
  };
  const summary =
    counts.changed === results.length
      ? t("agentUpdates.summary", { count: results.length })
      : t("agentUpdates.summaryPartial", {
          outcomes: Object.entries(counts)
            .filter(([, count]) => count > 0)
            .map(([outcome, count]) =>
              t(`agentUpdates.summaryCounts.${outcome}`, { count }),
            )
            .join(" · "),
        });
  const failed = results.some(
    (r) => r.outcome === "failed" || r.outcome === "preflightFailed",
  );
  const updateBusy =
    updates.busy && !updates.installTarget && !updates.installing;
  const message = updateBusy
    ? active.length
      ? t("agentUpdates.parallelProgress", {
          names: active.map(name).join(", "),
          completed: progress.index,
          count: progress.total,
        })
      : t(
          updates.pending
            ? "agentUpdates.awaitingConfirmation"
            : "agentUpdates.checking",
        )
    : results.length
      ? results.length === 1
        ? changes
        : `${summary} ${changes}`
      : t("agentUpdates.available", {
          count: updates.updatable.length,
          names: updates.updatable.map(name).join(", "),
        });
  return (
    <>
      {updates.showBar && (!onlyDeferred || updateBusy) && (
        <div
          className={`mp-agent-updates${failed ? " failed" : ""}`}
          role="status"
          aria-live="polite"
        >
          <span className="mp-agent-updates-say" title={message}>
            {message}
          </span>
          {!updateBusy && counts.unverified > 0 && (
            <button
              type="button"
              className="mp-agent-update"
              disabled={disabled || updates.busy}
              onClick={() => void updates.recheck()}
            >
              <RefreshCw size={11} />
              <span>{t("agentUpdates.recheck")}</span>
            </button>
          )}
          {(updates.updatable.length >= 2 || updateBusy) && (
            <button
              type="button"
              className="mp-agent-update mp-agent-update-all"
              disabled={disabled || updates.busy}
              aria-busy={updateBusy}
              aria-label={t("agentUpdates.all")}
              onClick={() => void updates.start(updates.updatable)}
            >
              {updateBusy ? (
                <Loader2
                  size={11}
                  className="animate-spin motion-reduce:animate-none"
                />
              ) : (
                <Download size={11} />
              )}
              <span>
                {t(updateBusy ? "agentUpdates.updating" : "agentUpdates.all")}
              </span>
            </button>
          )}
        </div>
      )}
      <AppDialog
        open={!!updates.pending}
        onOpenChange={(open) => {
          if (!open) updates.cancel();
        }}
        title={t("agentUpdates.confirmTitle")}
        description={t("agentUpdates.confirmHint", {
          names: updates.pending?.ambiguous.map(name).join(", "),
        })}
        footer={
          <>
            <Button variant="outline" onClick={updates.cancel}>
              {t("common.cancel")}
            </Button>
            <Button onClick={updates.confirm}>
              {t("agentUpdates.confirm")}
            </Button>
          </>
        }
      />
    </>
  );
}

export function AgentInstallDialog({
  updates,
  name,
}: {
  updates: Updates;
  name: (app: AppId) => string;
}) {
  const { t } = useTranslation();
  const target = updates.installTarget;
  const cli = target && updates.canInstallCli(target.app);
  return (
    <>
      {updates.installResult && (
        <p
          className={`mp-agent-install-result${["failed", "missingNode", "checkFailed", "unverified", "repairFailed"].includes(updates.installResult.outcome) ? " failed" : ""}`}
          role="status"
        >
          {t(`agentInstall.${updates.installResult.outcome}`, {
            app: name(updates.installResult.app),
          })}
        </p>
      )}
      <AppDialog
        open={!!target}
        onOpenChange={(open) => {
          if (!open) updates.cancelInstall();
        }}
        title={t(
          target?.repair ? "agentInstall.repairTitle" : "agentInstall.title",
          { app: target ? name(target.app) : "" },
        )}
        description={t(
          target?.repair
            ? "agentInstall.repairConsent"
            : cli
              ? "agentInstall.consent"
              : "agentInstall.websiteHint",
        )}
        footer={
          <>
            <Button variant="outline" onClick={updates.cancelInstall}>
              {t("common.cancel")}
            </Button>
            <Button onClick={() => void updates.confirmInstall()}>
              {t(
                target?.repair
                  ? "agentInstall.repairNow"
                  : cli
                    ? "agentInstall.confirm"
                    : "agentInstall.openWebsite",
              )}
            </Button>
          </>
        }
      />
    </>
  );
}
