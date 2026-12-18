import { RefreshCw, Download, Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import type { useAgentUpdates } from "@/hooks/useAgentUpdates";
import { Button } from "@/components/ui/button";
import { AppDialog } from "@/components/ui/app-dialog";
import { updatePromptState } from "@/components/agents/updatePrompts";
import { formatDownloadBytes } from "@/lib/downloadProgress";
import { updateFailureReason } from "./updateFailure";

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
  const task = updates.installTasks[app];
  const installing = !!task;
  const desktop = updates.canInstallDesktop(app);
  const progress = task?.progress;
  const interrupted = progress?.stage === "interrupted";
  // External CLI installers report no progress, only completion, so the row
  // offers an explicit stop instead of a download meter.
  if (task?.mode === "cli") {
    return (
      <>
        <span className="mp-agent-update" aria-busy={!task.stopping}>
          <Loader2
            size={11}
            className="animate-spin motion-reduce:animate-none"
          />
          <span>
            {t(repair ? "agentInstall.repairing" : "agentInstall.installing")}
          </span>
        </span>
        <button
          type="button"
          className="mp-agent-update"
          disabled={task.stopping}
          onClick={() => void updates.stopCliInstall(app)}
        >
          {t(
            task.stopping
              ? "agentInstall.stopping"
              : "agentInstall.stopInstall",
          )}
        </button>
      </>
    );
  }
  if (task && (progress?.stage === "downloading" || interrupted)) {
    return (
      <>
        <span
          className="mp-agent-update mp-agent-download-progress"
          aria-busy={!interrupted}
        >
          {!interrupted && (
            <Loader2
              size={11}
              className="animate-spin motion-reduce:animate-none"
            />
          )}
          <span className="tabular-nums">
            {t(
              interrupted
                ? "agentInstall.interrupted"
                : "agentInstall.downloading",
            )}{" "}
            {formatDownloadBytes(progress.downloadedBytes)}
            {" / "}
            {formatDownloadBytes(progress.totalBytes || null)}
            {!interrupted && ` · ${formatDownloadBytes(task.bytesPerSecond)}/s`}
          </span>
        </span>
        {interrupted && (
          <button
            type="button"
            className="mp-agent-update"
            disabled={task.resuming || task.stopping}
            onClick={() => void updates.resumeDownload(app)}
          >
            {t("agentInstall.resumeDownload")}
          </button>
        )}
        <button
          type="button"
          className="mp-agent-update"
          disabled={task.stopping}
          onClick={() => void updates.stopDownload(app)}
        >
          {t(
            task.stopping
              ? "agentInstall.stopping"
              : "agentInstall.stopDownload",
          )}
        </button>
      </>
    );
  }
  return (
    <button
      type="button"
      className="mp-agent-update"
      title={t(
        repair
          ? "agentInstall.repairConsent"
          : updates.canInstallCli(app)
            ? "agentInstall.cliHint"
            : desktop
              ? "agentInstall.desktopHint"
              : "agentInstall.websiteHint",
      )}
      disabled={disabled || installing}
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
            : !installing
              ? "agentInstall.install"
              : progress?.stage === "verifying"
                ? "agentInstall.verifying"
                : "agentInstall.installing",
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
    app !== "codex" && app !== "hermes" && desktop?.source === "desktop"
      ? desktop.version
      : null;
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
          disabled={disabled || updates.isBusy(app)}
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
  hideConfirmation = false,
}: {
  updates: Updates;
  name: (app: AppId) => string;
  disabled: boolean;
  hideConfirmation?: boolean;
}) {
  const { t } = useTranslation();
  const { progress, active } = updates;
  const results = updates.results.filter(
    (result) => result.outcome !== "deferred",
  );
  const onlyDeferred = updates.results.length > 0 && results.length === 0;
  const changes = results
    .map((r) =>
      t(
        `agentUpdates.${r.outcome === "failed" && updateFailureReason(t, r.failureReason) ? "failedReason" : r.outcome}`,
        {
          app: name(r.app),
          from: r.from,
          to: r.to,
          reason: updateFailureReason(t, r.failureReason),
        },
      ),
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
  const { updateBusy } = updates;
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
      {!hideConfirmation && (
        <AgentUpdateConfirmation updates={updates} name={name} />
      )}
    </>
  );
}

export function AgentUpdateConfirmation({
  updates,
  name,
}: {
  updates: Updates;
  name: (app: AppId) => string;
}) {
  const { t } = useTranslation();
  return (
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
          <Button onClick={updates.confirm}>{t("agentUpdates.confirm")}</Button>
        </>
      }
    />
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
  const installer =
    target && !target.repair && !cli
      ? updates.desktopInstaller(target.app)
      : null;
  const sizeMb = installer
    ? `${Math.max(1, Math.round(installer.sizeBytes / (1024 * 1024)))} MB`
    : "";
  return (
    <AppDialog
      open={!!target}
      onOpenChange={(open) => {
        if (!open) updates.cancelInstall();
      }}
      title={t(
        target?.repair ? "agentInstall.repairTitle" : "agentInstall.title",
        { app: target ? name(target.app) : "" },
      )}
      description={
        target?.repair
          ? t("agentInstall.repairConsent")
          : cli
            ? t("agentInstall.consent")
            : installer && target
              ? t("agentInstall.desktopConsent", {
                  app: name(target.app),
                  version: installer.version,
                  size: sizeMb,
                })
              : t("agentInstall.websiteHint")
      }
      footer={
        <>
          <Button variant="outline" onClick={updates.cancelInstall}>
            {t("common.cancel")}
          </Button>
          {installer && (
            <Button
              variant="outline"
              onClick={() => void updates.openInstallWebsite()}
            >
              {t("agentInstall.openWebsite")}
            </Button>
          )}
          <Button onClick={() => void updates.confirmInstall()}>
            {t(
              target?.repair
                ? "agentInstall.repairNow"
                : cli
                  ? "agentInstall.confirm"
                  : installer
                    ? "agentInstall.installDesktop"
                    : "agentInstall.openWebsite",
            )}
          </Button>
        </>
      }
    />
  );
}
