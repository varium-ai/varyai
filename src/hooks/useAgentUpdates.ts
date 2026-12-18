import { useEffect, useSyncExternalStore } from "react";
import {
  useQueries,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import {
  settingsApi,
  type AgentVersion,
  type DesktopAgentInstallerInfo,
  type DesktopInstallProgress,
  type AgentUpdateProgress,
} from "@/lib/api/settings";
import { compareVersions, isUpdateAvailable } from "@/lib/version";
import type { AppId } from "@/lib/api";
import { proxyApi } from "@/lib/api/proxy";
import { updatePromptState } from "@/components/agents/updatePrompts";
import { trackDownloadSpeed } from "@/lib/downloadProgress";
import { parseLifecycleError } from "@/lib/installFailure";

const cliTools: Partial<Record<AppId, string>> = {
  claude: "claude",
  codex: "codex",
  gemini: "gemini",
  grokbuild: "grok",
  opencode: "opencode",
  openclaw: "openclaw",
  hermes: "hermes",
  pi: "pi",
  qwen: "qwen",
};
const desktopUpdateFailures = new Map([
  ["unavailable", "download"],
  ["download", "download"],
  ["checksum", "verification"],
  ["identity", "verification"],
  ["signature", "verification"],
  ["architecture", "verification"],
  ["archive", "archive"],
  ["running", "running"],
  ["replace", "replace"],
  ["restore", "restore"],
  ["changed", "changed"],
  ["unsupported", "unsupported"],
  ["notInstalled", "notInstalled"],
]);
export type AgentUpdateResult = {
  app: AppId;
  from?: string | null;
  to?: string | null;
  outcome: "changed" | "failed" | "unverified" | "preflightFailed" | "deferred";
  failureReason?: string;
};
const cliKey = (tool: string) => ["agent-cli-version", tool];
const desktopKey = ["agent-desktop-versions"];
const desktopInstallerKey = ["agent-desktop-installers"];
const desktopInstallFailures = new Map([
  ["unavailable", "download"],
  ["download", "download"],
  ["checksum", "verification"],
  ["identity", "verification"],
  ["signature", "verification"],
  ["architecture", "verification"],
  ["archive", "archive"],
  ["alreadyInstalled", "alreadyInstalled"],
  ["install", "install"],
  ["unsupported", "unsupported"],
  ["failed", "install"],
]);

export type InstallResult = {
  app: AppId;
  outcome:
    | "installed"
    | "desktopInstalled"
    | "cancelled"
    | "repaired"
    | "repairFailed"
    | "failed"
    | "timedOut"
    | "missingNode"
    | "unverified"
    | "checkFailed"
    | "alreadyInstalled"
    | "websiteOpened";
  /** Classified reason from the native command or the desktop installer. */
  failureReason?: string;
};
type InstallTask = {
  attempt: symbol;
  /** CLI installs run an external installer; desktop installs download a package. */
  mode: "cli" | "desktop";
  progress: DesktopInstallProgress | null;
  bytesPerSecond: number;
  stopping: boolean;
  resuming?: boolean;
};
type LifecycleState = {
  reserved: AppId[];
  active: AppId[];
  updateProgress: Partial<Record<AppId, AgentUpdateProgress>>;
  progress: { index: number; total: number };
  pending: {
    apps: AppId[];
    ambiguous: AppId[];
  } | null;
  results: AgentUpdateResult[];
  deferred: AppId[];
  barShown: boolean;
  installTarget: {
    app: AppId;
    website: string;
    repair: boolean;
  } | null;
  installTasks: Partial<Record<AppId, InstallTask>>;
};
function aggregateBusy(state: LifecycleState) {
  return (
    state.reserved.length > 0 ||
    !!state.installTarget ||
    Object.keys(state.installTasks).length > 0
  );
}
function createLifecycleStore() {
  let state: LifecycleState = {
    reserved: [],
    active: [],
    updateProgress: {},
    progress: { index: 0, total: 0 },
    pending: null,
    results: [],
    deferred: [],
    barShown: false,
    installTarget: null,
    installTasks: {},
  };
  const listeners = new Set<() => void>();
  function patch(changes: Partial<LifecycleState>) {
    state = { ...state, ...changes };
    listeners.forEach((listener) => listener());
  }
  return {
    patch,
    snapshot: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    set: <K extends keyof LifecycleState>(key: K, value: LifecycleState[K]) => {
      patch({ [key]: value });
    },
  };
}
// Keep tasks and their guards alive when the workspace page unmounts.
const lifecycleStores = new WeakMap<
  QueryClient,
  ReturnType<typeof createLifecycleStore>
>();

export function useAgentUpdates(
  installed: AppId[],
  onInstallResult: (result: InstallResult) => void,
) {
  const client = useQueryClient();
  let existingStore = lifecycleStores.get(client);
  if (!existingStore) {
    existingStore = createLifecycleStore();
    lifecycleStores.set(client, existingStore);
  }
  const store = existingStore;
  const state = useSyncExternalStore(store.subscribe, store.snapshot);
  const {
    active,
    progress,
    pending,
    results,
    deferred,
    barShown,
    installTarget,
    installTasks,
  } = state;
  function isBusy(app: AppId | null) {
    const current = store.snapshot();
    return (
      app !== null &&
      (current.reserved.includes(app) ||
        current.installTarget?.app === app ||
        !!current.installTasks[app])
    );
  }
  const setActive = (value: LifecycleState["active"]) =>
    store.set("active", value);
  const setProgress = (value: LifecycleState["progress"]) =>
    store.set("progress", value);
  const setPending = (value: LifecycleState["pending"]) =>
    store.set("pending", value);
  const setResults = (value: LifecycleState["results"]) =>
    store.set("results", value);
  const setBarShown = (value: LifecycleState["barShown"]) =>
    store.set("barShown", value);
  const setInstallTarget = (value: LifecycleState["installTarget"]) =>
    store.set("installTarget", value);
  const apps = installed.filter((app) => !!cliTools[app]);
  // WSL and the desktop app have separate presence signals from the Codex CLI.
  if (!apps.includes("codex")) apps.push("codex");
  const queries = useQueries({
    queries: apps.map((app) => ({
      queryKey: cliKey(cliTools[app]!),
      queryFn: async () =>
        (await settingsApi.getToolVersions([cliTools[app]!])).find(
          (v) => v.name === cliTools[app],
        ) ?? null,
      staleTime: 300_000,
      retry: false,
      refetchOnWindowFocus: false,
    })),
  });
  const cli = new Map(apps.map((app, i) => [app, queries[i].data]));
  const desktop = useQuery({
    queryKey: desktopKey,
    queryFn: settingsApi.getAgentVersions,
    staleTime: 300_000,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const desktopInstallers = useQuery({
    queryKey: desktopInstallerKey,
    queryFn: async () =>
      (await settingsApi.getDesktopAgentInstallers?.()) ?? {},
    staleTime: 300_000,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const updatable = installed.filter((app) => {
    const info = desktop.data?.[app];
    // Bundled Desktop owns its runtime and updater; never update it through PATH CLI.
    if (app === "hermes" && info?.source === "desktop") return false;
    return cliTools[app]
      ? isUpdateAvailable(cli.get(app)?.version, cli.get(app)?.latest_version)
      : info?.supported &&
          info.installed &&
          info.source === "desktop" &&
          isUpdateAvailable(info.version, info.latest_version);
  });

  function release(selected: AppId[]) {
    const progress = { ...store.snapshot().updateProgress };
    for (const app of selected) delete progress[app];
    store.set("updateProgress", progress);
    store.set(
      "reserved",
      store.snapshot().reserved.filter((app) => !selected.includes(app)),
    );
    setActive(store.snapshot().active.filter((app) => !selected.includes(app)));
  }
  function record(completed: AgentUpdateResult[]) {
    const waiting = new Set(store.snapshot().deferred);
    for (const result of completed) {
      if (result.outcome === "deferred") waiting.add(result.app);
      else waiting.delete(result.app);
    }
    store.set("deferred", [...waiting]);
    setResults([...store.snapshot().results, ...completed]);
    setProgress({
      ...store.snapshot().progress,
      index: store.snapshot().results.length,
    });
  }
  async function observeUpdatedVersion(
    app: AppId,
    from: string | null | undefined,
    failed = false,
  ) {
    const tool = cliTools[app];
    let to: string | null | undefined;
    if (tool) {
      for (let attempt = 0; attempt < 3; attempt++) {
        try {
          const fresh = (await settingsApi.getToolVersions([tool])).find(
            (v) => v.name === tool,
          );
          client.setQueryData(cliKey(tool), fresh ?? null);
          to = fresh?.version;
        } catch {
          // Never retain a stale version as evidence that the upgrade succeeded.
          client.setQueryData(cliKey(tool), null);
        }
        if (
          (to && from && compareVersions(to, from) > 0) ||
          failed ||
          attempt === 2
        )
          break;
        // A just-updated CLI can temporarily fail its first startup probe.
        // Retry only observation, never the update command itself.
        await new Promise((resolve) =>
          setTimeout(resolve, import.meta.env.VITEST ? 0 : 1000),
        );
      }
    } else {
      let fresh: AgentVersion | undefined;
      try {
        fresh = (await settingsApi.getAgentVersions())[app];
        if (fresh?.supported && fresh.installed && fresh.source === "desktop") {
          to = fresh.version;
        }
      } catch {
        // A failed post-update probe must clear the selected app's stale snapshot.
      }
      mergeObservation<AgentVersion>(desktopKey, app, fresh);
    }

    return to;
  }

  async function execute(selected: AppId[]) {
    try {
      setActive([...store.snapshot().active, ...selected]);
      await Promise.allSettled(
        selected.map(async (app) => {
          const tool = cliTools[app];
          const from = tool
            ? cli.get(app)?.version
            : desktop.data?.[app]?.version;
          let failed = false;
          let failureReason: string | undefined;
          let receiving = true;
          const report = (progress: AgentUpdateProgress) => {
            if (receiving && store.snapshot().reserved.includes(app))
              store.set("updateProgress", {
                ...store.snapshot().updateProgress,
                [app]: progress,
              });
          };
          try {
            if (tool) {
              report({
                stage: "running",
                downloadedBytes: 0,
                totalBytes: null,
              });
              await settingsApi.runToolLifecycleAction([tool], "update");
            } else {
              report({
                stage: "checking",
                downloadedBytes: 0,
                totalBytes: null,
              });
              await settingsApi.updateDesktopAgent(app, report);
            }
          } catch (cause) {
            failed = true;
            // Only known codes are safe to show; installer output stays private.
            if (!tool && typeof cause === "string") {
              failureReason = desktopUpdateFailures.get(cause);
            } else if (tool) {
              const failure = parseLifecycleError(cause);
              failureReason =
                failure.stop === "cancelled"
                  ? "cancelled"
                  : failure.stop === "timeout"
                    ? "timeout"
                    : cause === "missing_node_npm"
                      ? "missingNode"
                      : failure.failureReason;
            }
          }
          receiving = false;
          store.set("updateProgress", {
            ...store.snapshot().updateProgress,
            [app]: {
              stage: "confirming",
              downloadedBytes: 0,
              totalBytes: null,
            },
          });
          const to = await observeUpdatedVersion(app, from, failed);
          const verified = !!to && !!from && compareVersions(to, from) > 0;
          record([
            {
              app,
              from,
              to,
              outcome:
                failureReason === "running"
                  ? "deferred"
                  : failed
                    ? "failed"
                    : verified
                      ? "changed"
                      : "unverified",
              failureReason,
            },
          ]);
          release([app]);
        }),
      );
    } finally {
      void client.invalidateQueries({ queryKey: ["agent-installations"] });
    }
  }
  async function recheck() {
    if (aggregateBusy(store.snapshot())) return;
    const pending = store
      .snapshot()
      .results.filter((result) => result.outcome === "unverified");
    if (!pending.length) return;
    const selected = pending.map((result) => result.app);
    store.set("reserved", [...store.snapshot().reserved, ...selected]);
    try {
      const observed = await Promise.all(
        pending.map(async (result) => {
          const to = await observeUpdatedVersion(result.app, result.from);
          return {
            ...result,
            to,
            outcome:
              to && result.from && compareVersions(to, result.from) > 0
                ? ("changed" as const)
                : ("unverified" as const),
          };
        }),
      );
      store.set(
        "results",
        store
          .snapshot()
          .results.map(
            (result) =>
              observed.find((next) => next.app === result.app) ?? result,
          ),
      );
    } finally {
      release(selected);
    }
  }

  useEffect(() => {
    if (store.snapshot().reserved.length) return;
    let changed = false;
    const next = store.snapshot().results.map((result) => {
      if (result.outcome !== "unverified" || !result.from) return result;
      const info = desktop.data?.[result.app];
      const query = queries[apps.indexOf(result.app)];
      const to = cliTools[result.app]
        ? !query?.isError && cli.get(result.app)?.version
        : !desktop.isError &&
          info?.supported &&
          info.installed &&
          info.source === "desktop" &&
          info.version;
      if (!to || compareVersions(to, result.from) <= 0) return result;
      changed = true;
      return { ...result, to, outcome: "changed" as const };
    });
    if (changed) store.set("results", next);
  });

  async function start(requested: AppId[]) {
    if (requested.length > 1 && aggregateBusy(store.snapshot())) return;
    const selected = [...new Set(requested)].filter(
      (app) => updatable.includes(app) && !isBusy(app),
    );
    if (!selected.length) return;
    // Reserve synchronously so duplicate clicks cannot race preflight or execution.
    const previous = store.snapshot();
    store.set(
      "deferred",
      previous.deferred.filter((app) => !selected.includes(app)),
    );
    store.set("reserved", [...previous.reserved, ...selected]);
    store.set("updateProgress", {
      ...previous.updateProgress,
      ...Object.fromEntries(
        selected.map((app) => [
          app,
          { stage: "checking", downloadedBytes: 0, totalBytes: null },
        ]),
      ),
    });
    setBarShown(true);
    if (!previous.reserved.length) setResults([]);
    setProgress({
      index: previous.reserved.length ? previous.progress.index : 0,
      total:
        (previous.reserved.length ? previous.progress.total : 0) +
        selected.length,
    });
    try {
      const selectedCli = selected.filter((app) => !!cliTools[app]);
      const plans = selectedCli.length
        ? await settingsApi.probeToolInstallations(
            selectedCli.map((app) => cliTools[app]!),
          )
        : [];
      const ambiguous = selectedCli.filter((app) => {
        const plan = plans.find((p) => p.tool === cliTools[app]);
        return !plan || plan.needs_confirmation || !plan.anchored;
      });
      if (ambiguous.length) {
        const waiting = store.snapshot().pending;
        setPending({
          apps: [...(waiting?.apps ?? []), ...selected],
          ambiguous: [...(waiting?.ambiguous ?? []), ...ambiguous],
        });
        return;
      }
    } catch {
      record(selected.map((app) => ({ app, outcome: "preflightFailed" })));
      release(selected);
      return;
    }
    await execute(selected);
  }
  function requestInstall(app: AppId, website: string, repair = false) {
    const current = store.snapshot();
    if (current.installTarget || isBusy(app)) return;
    setInstallTarget({ app, website, repair });
  }
  function takeInstallTarget() {
    const { installTarget: target, installTasks } = store.snapshot();
    // Do not let a late event from a dismissed dialog confirm a new target.
    if (!target || target !== installTarget) return null;
    const attempt = Symbol(target.app);
    const desktop = !target.repair && canInstallDesktop(target.app);
    store.patch({
      installTarget: null,
      installTasks: {
        ...installTasks,
        [target.app]: {
          attempt,
          mode: desktop ? "desktop" : "cli",
          progress: null,
          bytesPerSecond: 0,
          stopping: false,
        },
      },
    });
    return { ...target, attempt };
  }
  function updateTask(
    app: AppId,
    attempt: symbol,
    changes: Partial<Omit<InstallTask, "attempt">>,
  ) {
    const tasks = store.snapshot().installTasks;
    const task = tasks[app];
    if (task?.attempt === attempt)
      store.set("installTasks", { ...tasks, [app]: { ...task, ...changes } });
  }
  async function stopDownload(app: AppId) {
    const task = store.snapshot().installTasks[app];
    if (
      !task ||
      task.attempt !== installTasks[app]?.attempt ||
      task.stopping ||
      (task.progress?.stage !== "downloading" &&
        task.progress?.stage !== "interrupted")
    )
      return;
    updateTask(app, task.attempt, { stopping: true });
    try {
      if (await settingsApi.cancelDesktopAgentInstall(app)) return;
    } catch {
      // A rejected IPC request does not mean the download was cancelled.
    }
    updateTask(app, task.attempt, { stopping: false });
  }
  /** Stop an external CLI installer. These have no progress channel, so the only
   *  completion signal is the cancelled result of the pending lifecycle call. */
  async function stopCliInstall(app: AppId) {
    const task = store.snapshot().installTasks[app];
    if (
      !task ||
      task.mode !== "cli" ||
      task.attempt !== installTasks[app]?.attempt ||
      task.stopping
    )
      return;
    updateTask(app, task.attempt, { stopping: true });
    const tool = cliTools[app];
    try {
      if (tool && (await settingsApi.cancelToolLifecycleAction([tool]))) return;
    } catch {
      // A rejected IPC request does not mean the installer was stopped.
    }
    updateTask(app, task.attempt, { stopping: false });
  }
  function finishInstall(attempt: symbol, result: InstallResult) {
    const { installTasks } = store.snapshot();
    if (installTasks[result.app]?.attempt !== attempt) return;
    const tasks = { ...installTasks };
    delete tasks[result.app];
    store.set("installTasks", tasks);
    onInstallResult(result);
  }
  async function resumeDownload(app: AppId) {
    const task = store.snapshot().installTasks[app];
    if (
      !task ||
      task.attempt !== installTasks[app]?.attempt ||
      task.stopping ||
      task.resuming ||
      task.progress?.stage !== "interrupted"
    )
      return;
    updateTask(app, task.attempt, { resuming: true });
    try {
      if (await settingsApi.resumeDesktopAgentInstall(app)) return;
    } catch {
      // Leave the retained download available for another attempt.
    }
    updateTask(app, task.attempt, { resuming: false });
  }
  const canInstallCli = (app: AppId) =>
    !!cliTools[app] && app !== "codex" && app !== "hermes";
  const desktopInstaller = (app: AppId): DesktopAgentInstallerInfo | null =>
    app === "hermes" ? null : (desktopInstallers.data?.[app] ?? null);
  const canInstallDesktop = (app: AppId) =>
    app !== "hermes" && !canInstallCli(app) && !!desktopInstaller(app);
  // Native probes return all apps. Concurrent rows may have newer observations
  // in the cache, so publish only the entry this operation is verifying.
  function mergeObservation<T>(
    key: string[],
    app: AppId,
    entry: T | undefined,
  ) {
    client.setQueryData<Record<string, T>>(key, (current) => {
      const next = { ...current };
      if (entry !== undefined) next[app] = entry;
      else delete next[app];
      return next;
    });
  }
  async function openInstallWebsite() {
    const target = takeInstallTarget();
    if (!target) return;
    const { app, website, attempt } = target;
    try {
      await settingsApi.openExternal(website);
      finishInstall(attempt, { app, outcome: "websiteOpened" });
    } catch {
      finishInstall(attempt, { app, outcome: "failed" });
    }
  }
  async function confirmInstall() {
    const target = takeInstallTarget();
    if (!target) return;
    const { app, website, repair, attempt } = target;
    const tool = cliTools[app];
    const desktopInstall = !repair && canInstallDesktop(app);
    const setInstallResult = (result: InstallResult) =>
      finishInstall(attempt, result);
    try {
      if ((!tool || (!repair && !canInstallCli(app))) && !desktopInstall) {
        try {
          await settingsApi.openExternal(website);
          setInstallResult({ app, outcome: "websiteOpened" });
        } catch {
          setInstallResult({ app, outcome: "failed" });
        }
        return;
      }
      let present: Record<string, boolean>;
      try {
        present = await proxyApi.getAgentInstallations();
        mergeObservation(["agent-installations"], app, present[app]);
        if (typeof present[app] !== "boolean")
          throw new Error("Unknown installation state");
      } catch {
        setInstallResult({ app, outcome: "checkFailed" });
        return;
      }
      if (present[app] && !repair) {
        setInstallResult({ app, outcome: "alreadyInstalled" });
        return;
      }
      if (desktopInstall) {
        let failed = false;
        let failureReason: string | undefined;
        let alreadyInstalled = false;
        let receivingProgress = true;
        let meter: ReturnType<typeof trackDownloadSpeed> | undefined;
        try {
          await settingsApi.installDesktopAgent(app, (progress) => {
            if (!receivingProgress) return;
            if (progress.stage === "downloading") {
              meter ??= trackDownloadSpeed((bytesPerSecond) =>
                updateTask(app, attempt, { bytesPerSecond }),
              );
              meter.record(progress.downloadedBytes);
            } else {
              meter?.stop();
              meter = undefined;
            }
            updateTask(app, attempt, {
              progress,
              resuming: false,
              ...(progress.stage === "interrupted" && { bytesPerSecond: 0 }),
            });
          });
        } catch (cause) {
          if (cause === "cancelled") {
            setInstallResult({ app, outcome: "cancelled" });
            return;
          }
          if (cause === "alreadyInstalled") {
            alreadyInstalled = true;
          } else {
            failed = true;
            if (typeof cause === "string") {
              failureReason = desktopInstallFailures.get(cause);
            }
          }
        } finally {
          receivingProgress = false;
          meter?.stop();
          updateTask(app, attempt, { progress: null, stopping: false });
        }
        const [presence, desktopVersions] = await Promise.allSettled([
          proxyApi.getAgentInstallations(),
          settingsApi.getAgentVersions(),
        ]);
        if (presence.status === "fulfilled")
          mergeObservation(["agent-installations"], app, presence.value[app]);
        if (desktopVersions.status === "fulfilled")
          mergeObservation(desktopKey, app, desktopVersions.value[app]);
        setInstallResult({
          app,
          outcome: alreadyInstalled
            ? "alreadyInstalled"
            : failed
              ? "failed"
              : presence.status === "fulfilled" && presence.value[app]
                ? "desktopInstalled"
                : "unverified",
          failureReason,
        });
        return;
      }
      let failed = false;
      let missingNode = false;
      let cancelled = false;
      let timedOut = false;
      let failureReason: string | undefined;
      try {
        await settingsApi.runToolLifecycleAction(
          [tool!],
          repair ? "repair" : "install",
        );
      } catch (cause) {
        const failure = parseLifecycleError(cause);
        if (failure.stop === "cancelled") {
          cancelled = true;
        } else if (failure.stop === "timeout") {
          timedOut = true;
        } else if (
          typeof cause === "string" &&
          cause.includes("missing_node_npm")
        ) {
          missingNode = true;
        } else {
          failed = true;
          failureReason = failure.failureReason;
        }
      }
      // An exit code alone is not evidence that the selected CLI is usable.
      const [presence, versions] = await Promise.allSettled([
        proxyApi.getAgentInstallations(),
        settingsApi.getToolVersions([tool!]),
      ]);
      if (presence.status === "fulfilled")
        mergeObservation(["agent-installations"], app, presence.value[app]);
      const version =
        versions.status === "fulfilled"
          ? versions.value.find((v) => v.name === tool)
          : null;
      client.setQueryData(cliKey(tool!), version ?? null);
      const verified =
        presence.status === "fulfilled" &&
        presence.value[app] &&
        !!version?.version &&
        !version.installed_but_broken;
      setInstallResult({
        app,
        // Codex's backend confirms the exact entry; the refresh may see a
        // different PATH or only a shared desktop presence record.
        outcome: cancelled
          ? "cancelled"
          : timedOut
            ? "timedOut"
            : repair
              ? failed
                ? "repairFailed"
                : "repaired"
              : missingNode
                ? "missingNode"
                : failed
                  ? "failed"
                  : verified || app === "codex"
                    ? "installed"
                    : "unverified",
        failureReason,
      });
    } catch {
      setInstallResult({ app, outcome: "failed" });
    }
  }
  return {
    cli,
    updateProgress: state.updateProgress,
    desktop: desktop.data,
    updatable,
    busy: aggregateBusy(state),
    updateBusy: state.reserved.length > 0,
    isBusy,
    active,
    progress,
    pending,
    results,
    deferred,
    // Update availability is not surfaced in the UI while the prompts stay
    // hidden; the bar only reports progress and results for update runs.
    showBar: barShown || (updatePromptState.visible && updatable.length >= 2),
    start,
    recheck,
    installTarget,
    installTasks,
    stopDownload,
    stopCliInstall,
    resumeDownload,
    requestInstall,
    confirmInstall,
    openInstallWebsite,
    canInstallCli,
    canInstallDesktop,
    desktopInstaller,
    cancelInstall: () => {
      if (store.snapshot().installTarget === installTarget)
        setInstallTarget(null);
    },
    confirm: () => {
      const waiting = store.snapshot().pending;
      setPending(null);
      if (waiting) void execute(waiting.apps);
    },
    cancel: () => {
      const waiting = store.snapshot().pending;
      setPending(null);
      if (waiting) {
        setProgress({
          ...store.snapshot().progress,
          total: store.snapshot().progress.total - waiting.apps.length,
        });
        release(waiting.apps);
      }
    },
  };
}
