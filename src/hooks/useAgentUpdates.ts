import { useEffect, useSyncExternalStore } from "react";
import {
  useQueries,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { settingsApi, type AgentVersion } from "@/lib/api/settings";
import { compareVersions, isUpdateAvailable } from "@/lib/version";
import type { AppId } from "@/lib/api";
import { proxyApi } from "@/lib/api/proxy";
import { updatePromptState } from "@/components/agents/updatePrompts";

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

type LifecycleState = {
  busy: boolean;
  reserved: AppId[];
  active: AppId[];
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
  installing: AppId | null;
  installResult: {
    app: AppId;
    outcome:
      | "installed"
      | "repaired"
      | "repairFailed"
      | "failed"
      | "missingNode"
      | "unverified"
      | "checkFailed"
      | "alreadyInstalled"
      | "websiteOpened";
  } | null;
};
function createLifecycleStore() {
  let state: LifecycleState = {
    busy: false,
    reserved: [],
    active: [],
    progress: { index: 0, total: 0 },
    pending: null,
    results: [],
    deferred: [],
    barShown: false,
    installTarget: null,
    installing: null,
    installResult: null,
  };
  const listeners = new Set<() => void>();
  return {
    locked: { current: false },
    executing: { current: false },
    snapshot: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    set: <K extends keyof LifecycleState>(key: K, value: LifecycleState[K]) => {
      state = { ...state, [key]: value };
      listeners.forEach((listener) => listener());
    },
  };
}
// Keep tasks and their guards alive when the workspace page unmounts.
const lifecycleStores = new WeakMap<
  QueryClient,
  ReturnType<typeof createLifecycleStore>
>();

export function useAgentUpdates(installed: AppId[]) {
  const client = useQueryClient();
  let existingStore = lifecycleStores.get(client);
  if (!existingStore) {
    existingStore = createLifecycleStore();
    lifecycleStores.set(client, existingStore);
  }
  const store = existingStore;
  const state = useSyncExternalStore(store.subscribe, store.snapshot);
  const { locked, executing } = store;
  const {
    busy,
    active,
    progress,
    pending,
    results,
    deferred,
    barShown,
    installTarget,
    installing,
    installResult,
  } = state;
  const setBusy = (value: LifecycleState["busy"]) => store.set("busy", value);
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
  const setInstalling = (value: LifecycleState["installing"]) =>
    store.set("installing", value);
  const setInstallResult = (value: LifecycleState["installResult"]) =>
    store.set("installResult", value);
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
  const updatable = installed.filter((app) => {
    const info = desktop.data?.[app];
    return cliTools[app]
      ? isUpdateAvailable(cli.get(app)?.version, cli.get(app)?.latest_version)
      : info?.supported &&
          info.installed &&
          info.source === "desktop" &&
          isUpdateAvailable(info.version, info.latest_version);
  });

  function release(selected: AppId[]) {
    store.set(
      "reserved",
      store.snapshot().reserved.filter((app) => !selected.includes(app)),
    );
    setActive(store.snapshot().active.filter((app) => !selected.includes(app)));
    const current = store.snapshot();
    setBusy(
      current.reserved.length > 0 ||
        !!current.installTarget ||
        !!current.installing,
    );
  }
  function unlock() {
    locked.current = false;
    release([]);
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
        await new Promise((resolve) => setTimeout(resolve, 1000));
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
      client.setQueryData<Record<string, AgentVersion>>(
        desktopKey,
        (current) => {
          const next = { ...current };
          if (fresh) next[app] = fresh;
          else delete next[app];
          return next;
        },
      );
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
          try {
            if (tool) {
              await settingsApi.runToolLifecycleAction([tool], "update");
            } else {
              await settingsApi.updateDesktopAgent(app);
            }
          } catch (cause) {
            failed = true;
            // Only known desktop error codes are safe to show; CLI output stays private.
            if (!tool && typeof cause === "string") {
              failureReason = desktopUpdateFailures.get(cause);
            } else if (
              tool &&
              typeof cause === "string" &&
              cause.includes("from untrusted tap ")
            ) {
              failureReason = "homebrewTrust";
            }
          }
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
    if (locked.current || store.snapshot().busy) return;
    const pending = store
      .snapshot()
      .results.filter((result) => result.outcome === "unverified");
    if (!pending.length) return;
    const selected = pending.map((result) => result.app);
    store.set("reserved", [...store.snapshot().reserved, ...selected]);
    setBusy(true);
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
    if (store.snapshot().busy) return;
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
    if (locked.current) return;
    const selected = [...new Set(requested)].filter(
      (app) =>
        updatable.includes(app) && !store.snapshot().reserved.includes(app),
    );
    if (!selected.length) return;
    // Reserve synchronously so duplicate clicks cannot race preflight or execution.
    const previous = store.snapshot();
    store.set(
      "deferred",
      previous.deferred.filter((app) => !selected.includes(app)),
    );
    store.set("reserved", [...previous.reserved, ...selected]);
    setBusy(true);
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
    if (store.snapshot().busy) return;
    locked.current = true;
    setBusy(true);
    setInstallResult(null);
    setInstallTarget({ app, website, repair });
  }
  const canInstallCli = (app: AppId) => !!cliTools[app] && app !== "codex";
  async function confirmInstall() {
    if (!installTarget || executing.current) return;
    executing.current = true;
    const { app, website, repair } = installTarget;
    const tool = cliTools[app];
    setInstallTarget(null);
    setInstalling(app);
    try {
      if (!tool || (!repair && !canInstallCli(app))) {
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
        client.setQueryData(["agent-installations"], present);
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
      let failed = false;
      let missingNode = false;
      try {
        await settingsApi.runToolLifecycleAction(
          [tool],
          repair ? "repair" : "install",
        );
      } catch (cause) {
        failed = true;
        const message =
          typeof cause === "string"
            ? cause
            : cause instanceof Error
              ? cause.message
              : "";
        if (message.includes("missing_node_npm")) {
          missingNode = true;
        }
      }
      // An exit code alone is not evidence that the selected CLI is usable.
      const [presence, versions] = await Promise.allSettled([
        proxyApi.getAgentInstallations(),
        settingsApi.getToolVersions([tool]),
      ]);
      if (presence.status === "fulfilled")
        client.setQueryData(["agent-installations"], presence.value);
      const version =
        versions.status === "fulfilled"
          ? versions.value.find((v) => v.name === tool)
          : null;
      client.setQueryData(cliKey(tool), version ?? null);
      const verified =
        presence.status === "fulfilled" &&
        presence.value[app] &&
        !!version?.version &&
        !version.installed_but_broken;
      setInstallResult({
        app,
        // Codex's backend confirms the exact entry; the refresh may see a
        // different PATH or only a shared desktop presence record.
        outcome: repair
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
      });
    } finally {
      executing.current = false;
      setInstalling(null);
      unlock();
    }
  }
  return {
    cli,
    desktop: desktop.data,
    updatable,
    busy,
    isBusy: (app: AppId | null) => {
      const state = store.snapshot();
      return (
        app !== null &&
        (state.reserved.includes(app) ||
          state.installTarget?.app === app ||
          state.installing === app)
      );
    },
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
    installing,
    installResult,
    requestInstall,
    confirmInstall,
    canInstallCli,
    cancelInstall: () => {
      if (executing.current) return;
      setInstallTarget(null);
      unlock();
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
