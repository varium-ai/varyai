import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { useIsFetching, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import {
  APP_ICON_NAME,
  MANAGED_APP_IDS,
  getWorkspaceAgentLabel,
} from "@/config/appConfig";
import { AGENT_WEBSITES } from "@/config/agentWebsites";
import { useAgentInstallations } from "@/hooks/useAgentInstallations";
import { useAgentUpdates } from "@/hooks/useAgentUpdates";
import type { AppId } from "@/lib/api";
import { settingsApi } from "@/lib/api/settings";
import { isMac, isWindows } from "@/lib/platform";
import { isUpdateAvailable } from "@/lib/version";
import { formatDownloadBytes } from "@/lib/downloadProgress";
import { ProviderIcon } from "@/components/ProviderIcon";
import { Button } from "@/components/ui/button";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { AgentUpdateConfirmation } from "./AgentUpdates";
import { updateFailureReason } from "./updateFailure";
import "./agent-update-panel.css";

type Updates = ReturnType<typeof useAgentUpdates>;
type Platform = "macos" | "windows" | "linux";
type UpdateEntry = {
  app: AppId;
  kind: "cli" | "desktop";
  version: string | null;
  latest: string | null;
  automatic: boolean;
};

export function getAgentUpdateEntries(
  installed: AppId[],
  updates: Updates,
  platform: Platform,
): UpdateEntry[] {
  return MANAGED_APP_IDS.filter((app) => installed.includes(app)).flatMap(
    (app) => {
      const cli = updates.cli.get(app);
      const desktop = updates.desktop?.[app];
      const cliUpgrade = isUpdateAvailable(cli?.version, cli?.latest_version);
      const desktopUpgrade =
        desktop?.supported &&
        desktop.installed &&
        desktop.source === "desktop" &&
        isUpdateAvailable(desktop.version, desktop.latest_version);
      const running =
        updates.active.includes(app) ||
        updates.deferred.includes(app) ||
        updates.isBusy(app);
      const result = [...updates.results]
        .reverse()
        .find((result) => result.app === app);
      if (!cliUpgrade && !desktopUpgrade && !running && !result) return [];
      const kind =
        cliUpgrade || (!desktopUpgrade && !!cli?.version) ? "cli" : "desktop";
      const automatic =
        updates.updatable.includes(app) &&
        (kind === "cli" ||
          (app !== "hermes" &&
            app !== "codex" &&
            (platform === "macos" ||
              (platform === "windows" && app === "claude-desktop"))));
      return [
        {
          app,
          kind,
          version:
            kind === "cli"
              ? (cli?.version ?? null)
              : (desktop?.version ?? null),
          latest:
            kind === "cli"
              ? (cli?.latest_version ?? null)
              : (desktop?.latest_version ?? null),
          automatic,
        },
      ];
    },
  );
}

function UpdateSymbol({ busy = false }: { busy?: boolean }) {
  return (
    <svg
      aria-hidden="true"
      width="16"
      height="16"
      viewBox="0 0 24 24"
      fill="none"
      className={busy ? "agent-update-symbol-busy" : undefined}
    >
      <path
        d="M12 3v12m-4-4 4 4 4-4M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

export function AgentUpdatesFooter({
  disabled = false,
}: {
  disabled?: boolean;
}) {
  const installations = useAgentInstallations();
  const client = useQueryClient();
  const installed = MANAGED_APP_IDS.filter(
    (app) => installations.data?.[app] === true,
  );
  const updates = useAgentUpdates(installed, () => {});
  const versionCheckFailed =
    client.getQueryCache().findAll({
      predicate: (query) =>
        ["agent-cli-version", "agent-desktop-versions"].includes(
          String(query.queryKey[0]),
        ) && query.state.status === "error",
    }).length > 0;
  return (
    <AgentUpdatePanel
      installed={installed}
      updates={updates}
      platform={isMac() ? "macos" : isWindows() ? "windows" : "linux"}
      detectionFailed={installations.isError || versionCheckFailed}
      detectionPending={installations.isPending}
      disabled={disabled}
    />
  );
}

export function AgentUpdatePanel({
  installed,
  updates,
  platform,
  detectionFailed = false,
  detectionPending = false,
  disabled = false,
}: {
  installed: AppId[];
  updates: Updates;
  platform: Platform;
  detectionFailed?: boolean;
  detectionPending?: boolean;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const fetching =
    useIsFetching({
      predicate: (query) =>
        ["agent-cli-version", "agent-desktop-versions"].includes(
          String(query.queryKey[0]),
        ),
    }) > 0;
  const titleId = useId();
  const [open, setOpen] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [refreshFailed, setRefreshFailed] = useState(false);
  const name = (app: AppId) => getWorkspaceAgentLabel(t, app);
  const entries = getAgentUpdateEntries(installed, updates, platform);
  const automatic = entries
    .filter(
      (entry) =>
        entry.automatic && isUpdateAvailable(entry.version, entry.latest),
    )
    .map((entry) => entry.app);
  const count = entries.filter((entry) =>
    isUpdateAvailable(entry.version, entry.latest),
  ).length;
  const busy = updates.updateBusy;
  async function refresh() {
    if (refreshing || busy) return;
    setRefreshing(true);
    setRefreshFailed(false);
    try {
      await Promise.all(
        [
          "agent-installations",
          "agent-cli-version",
          "agent-desktop-versions",
        ].map((key) =>
          client.refetchQueries({ queryKey: [key] }, { throwOnError: true }),
        ),
      );
    } catch {
      setRefreshFailed(true);
    } finally {
      setRefreshing(false);
    }
  }
  async function openWebsite(app: AppId) {
    const website = AGENT_WEBSITES[app];
    if (!website) return;
    try {
      await settingsApi.openExternal(website);
    } catch {
      toast.error(t("agentUpdates.panel.openFailed"));
    }
  }
  return (
    <>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger asChild>
          <button
            type="button"
            className="agent-updates-footer-trigger"
            aria-label={t("agentUpdates.panel.trigger", { count })}
            aria-busy={busy}
          >
            <UpdateSymbol busy={busy} />
            <span className="tabular-nums">
              {busy ? updates.active.length || count : count}
            </span>
          </button>
        </PopoverTrigger>
        <PopoverContent
          side="top"
          align="end"
          sideOffset={10}
          collisionPadding={12}
          aria-labelledby={titleId}
          className="agent-updates-popover"
        >
          <header className="agent-updates-panel-heading">
            <h2 id={titleId}>{t("agentUpdates.panel.title")}</h2>
            <span>{t("agentUpdates.panel.local")}</span>
            <button
              type="button"
              className="agent-updates-panel-dismiss"
              aria-label={t("common.close")}
              onClick={() => setOpen(false)}
            >
              <svg
                aria-hidden="true"
                width="16"
                height="16"
                viewBox="0 0 24 24"
              >
                <path
                  d="m6 6 12 12M18 6 6 18"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinecap="round"
                />
              </svg>
            </button>
          </header>
          {(detectionFailed || refreshFailed) && (
            <p role="alert" className="agent-updates-panel-message">
              {t("agentUpdates.panel.checkFailed")}
            </p>
          )}
          <ul className="agent-updates-panel-list">
            {entries.map((entry) => {
              const result = [...updates.results]
                .reverse()
                .find((result) => result.app === entry.app);
              const pending = updates.isBusy(entry.app);
              const progress = updates.updateProgress?.[entry.app];
              const total =
                progress?.totalBytes && progress.totalBytes > 0
                  ? progress.totalBytes
                  : null;
              const percent =
                progress && total
                  ? Math.min(
                      100,
                      Math.floor((progress.downloadedBytes / total) * 100),
                    )
                  : null;
              const waiting = updates.deferred.includes(entry.app);
              const newer = isUpdateAvailable(entry.version, entry.latest);
              const resultMessage =
                result &&
                t(
                  updateFailureReason(t, result.failureReason) &&
                    result.outcome === "failed"
                    ? "agentUpdates.failedReason"
                    : `agentUpdates.${result.outcome}`,
                  {
                    app: name(entry.app),
                    from: result.from ?? "—",
                    to: result.to ?? "—",
                    reason: updateFailureReason(t, result.failureReason),
                  },
                );
              return (
                <li key={entry.app} className="agent-updates-panel-row">
                  <ProviderIcon
                    icon={APP_ICON_NAME[entry.app]}
                    name={name(entry.app)}
                    size={24}
                  />
                  <div className="agent-updates-panel-name">
                    <span>
                      {name(entry.app)}
                      {entry.kind === "cli" && <small>CLI</small>}
                    </span>
                    {(result || pending || waiting) && (
                      <p role="status">
                        {pending
                          ? t(
                              updates.pending?.apps.includes(entry.app)
                                ? "agentUpdates.awaitingConfirmation"
                                : progress
                                  ? `agentUpdates.stages.${progress.stage}`
                                  : "agentUpdates.updating",
                            )
                          : waiting
                            ? t("agentUpdates.waitingForExit")
                            : resultMessage}
                        {pending && progress?.stage === "downloading" && (
                          <>
                            {" "}
                            · {percent !== null && `${percent}% · `}
                            {formatDownloadBytes(progress.downloadedBytes)}
                            {total && ` / ${formatDownloadBytes(total)}`}
                          </>
                        )}
                      </p>
                    )}
                    {pending && progress && (
                      <progress
                        className="agent-update-progress"
                        aria-label={t(`agentUpdates.stages.${progress.stage}`)}
                        {...(progress.stage === "downloading" && total
                          ? {
                              value: Math.min(progress.downloadedBytes, total),
                              max: total,
                            }
                          : {})}
                      />
                    )}
                  </div>
                  {newer && (
                    <span
                      className="agent-updates-panel-version"
                      title={entry.version ?? undefined}
                    >
                      → {entry.latest}
                    </span>
                  )}
                  {entry.automatic || pending ? (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={pending || disabled || detectionFailed}
                      aria-busy={pending}
                      onClick={() => void updates.start([entry.app])}
                    >
                      {t(
                        pending
                          ? "agentUpdates.updating"
                          : "agentUpdates.panel.update",
                      )}
                    </Button>
                  ) : newer ? (
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => void openWebsite(entry.app)}
                    >
                      {t("agentUpdates.panel.open")}
                    </Button>
                  ) : null}
                </li>
              );
            })}
          </ul>
          {!entries.length && !detectionFailed && !refreshFailed && (
            <p role="status" className="agent-updates-panel-empty">
              {t(
                detectionPending || refreshing || fetching
                  ? "agentUpdates.panel.checking"
                  : "agentUpdates.panel.empty",
              )}
            </p>
          )}
          <footer className="agent-updates-panel-footer">
            <Button
              variant="ghost"
              size="sm"
              disabled={refreshing || busy}
              onClick={() => void refresh()}
            >
              {t(
                refreshing
                  ? "agentUpdates.panel.checking"
                  : "agentUpdates.recheck",
              )}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => setOpen(false)}>
              {t("common.close")}
            </Button>
            <Button
              size="sm"
              disabled={
                !automatic.length || updates.busy || disabled || detectionFailed
              }
              onClick={() => void updates.start(automatic)}
            >
              {t(busy ? "agentUpdates.updating" : "agentUpdates.panel.all", {
                count: automatic.length,
              })}
            </Button>
          </footer>
        </PopoverContent>
      </Popover>
      <AgentUpdateConfirmation updates={updates} name={name} />
    </>
  );
}
