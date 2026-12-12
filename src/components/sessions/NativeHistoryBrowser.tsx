import { listen } from "@tauri-apps/api/event";
import { HistoryHighlight } from "./HistoryHighlight";
import { useCallback, useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Folder,
  MessageSquare,
  Search,
  Zap,
  Trash2,
  LockKeyhole,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { cleanupEffect, cleanupLabel } from "./historyCleanup";
import { useTranslation } from "react-i18next";
import {
  nativeHistoryApi,
  historyTrashApi,
  type HistoryRef,
  type HistoryAccess,
  type HistoryAgent,
  type HistoryMetrics,
} from "@/lib/api/sessions";
import type { GatewayHistoryRef } from "@/lib/sessions/gatewayTrash";
import { useInstalledHistoryAgents } from "./useInstalledHistoryAgents";
import { isMac } from "@/lib/platform";
import { byAgent, useHistoryTrash, HistoryTrashView } from "./HistoryTrash";
import { HistoryAgentIcon } from "./HistoryAgentIcon";
import { HistoryAgentFilter } from "./HistoryAgentFilter";
import { HistorySource } from "./HistorySource";
import { HistoryTranscript } from "./HistoryTranscript";
import { HistoryScrollPane } from "./HistoryScrollPane";
import { HistoryListSkeleton } from "./HistoryListSkeleton";

import { useHistoryRows } from "./useHistoryRows";
import {
  agentName,
  basename,
  historyError,
  historyKey,
  historyModel,
  historyTitle,
} from "./historyDisplay";
function countLabel(count: number, incomplete: boolean) {
  return incomplete ? `${count}+` : String(count);
}

function gatewaySelectionKey(ref: GatewayHistoryRef) {
  return `gateway/${historyKey(ref)}/${ref.updated}`;
}

function relativeTime(seconds: number, locale: string) {
  const mins = Math.round((seconds - Date.now() / 1000) / 60);
  const fmt = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  return Math.abs(mins) < 60
    ? fmt.format(mins, "minute")
    : Math.abs(mins) < 1440
      ? fmt.format(Math.round(mins / 60), "hour")
      : fmt.format(Math.round(mins / 1440), "day");
}
function HistoryCardMetadata({
  agent,
  model,
  modelGateway,
  costUsd,
  costCredits,
  redactions,
  metrics,
  term,
}: {
  agent: HistoryAgent;
  model?: string | null;
  modelGateway?: string | null;
  costUsd?: string | null;
  costCredits?: string | null;
  redactions?: number;
  metrics?: HistoryMetrics;
  term?: string;
}) {
  const { t, i18n } = useTranslation();
  const label = [
    agentName(t, agent),
    model || t("sessionHistory.modelUnknown"),
    modelGateway && t("sessionHistory.modelGateway", { gateway: modelGateway }),
  ]
    .filter(Boolean)
    .join(" · ");
  const amount =
    costUsd && /^\d+(?:\.\d+)?$/.test(costUsd) ? Number(costUsd) : NaN;
  const priced = Number.isFinite(amount);
  const format = (n: number) =>
    n.toLocaleString(i18n.language || "en", {
      style: "currency",
      currency: "USD",
      currencyDisplay: "narrowSymbol",
      minimumFractionDigits: 2,
      maximumFractionDigits: 6,
    });
  const credits =
    costCredits && /^\d+(?:\.\d+)?$/.test(costCredits)
      ? t("sessionHistory.costCredits", { amount: costCredits })
      : undefined;
  const cost = priced
    ? amount > 0 && amount < 0.000001
      ? `<${format(0.000001)}`
      : format(amount)
    : undefined;
  const counters = [
    metrics?.inputTokens,
    metrics?.outputTokens,
    metrics?.cacheReadTokens,
    metrics?.cacheCreationTokens,
  ];
  const tokensKnown =
    counters.some((v) => v != null) &&
    counters.every((v) => v == null || (Number.isSafeInteger(v) && v >= 0));
  const totalTokens = counters.reduce<number>((sum, v) => sum + (v ?? 0), 0);
  const tokens =
    tokensKnown && Number.isSafeInteger(totalTokens) && totalTokens > 0
      ? t("sessionHistory.tokenCount", {
          amount: totalTokens.toLocaleString(i18n.language || "en"),
        })
      : undefined;
  const tokenDetail = counters
    .map((value, index) =>
      value == null
        ? null
        : t(
            [
              "sessionHistory.inputTokens",
              "sessionHistory.outputTokens",
              "sessionHistory.cacheReadTokens",
              "sessionHistory.cacheWriteTokens",
            ][index],
            { amount: value.toLocaleString(i18n.language || "en") },
          ),
    )
    .filter(Boolean)
    .join(" · ");
  return (
    <span className="history-card-meta">
      <span className="history-card-model" title={label}>
        <HistoryHighlight text={label} term={term} />
      </span>
      {(!!redactions || cost != null || credits != null || tokens != null) && (
        <span className="history-card-metrics">
          {cost != null && (
            <span
              className="history-card-cost"
              data-priced={priced || !!credits}
              title={
                priced
                  ? t("sessionHistory.costRecorded", { amount: costUsd })
                  : (credits ?? t("sessionHistory.costUnknown"))
              }
            >
              {cost}
            </span>
          )}
          {credits != null && (
            <span
              className="history-card-cost"
              data-priced="true"
              title={t("sessionHistory.creditsRecorded")}
            >
              {credits}
            </span>
          )}
          {tokens != null && (
            <span className="history-card-tokens" title={tokenDetail}>
              {tokens}
            </span>
          )}
          {!!redactions && (
            <span className="history-redactions">
              <ShieldCheck size={12} aria-hidden />
              {t("sessionHistory.redactionCount", { count: redactions })}
            </span>
          )}
        </span>
      )}
    </span>
  );
}
type ProjectFilter =
  | { kind: "all" | "unfiled" | "gateway" }
  | { kind: "project"; path: string };

type BrowserProps = {
  stores: HistoryAccess[];
  onPermissions?: (agent?: HistoryAgent) => void;
  accessStatus?: "ready" | "loading" | "error";
};

export function NativeHistoryBrowser({
  scopeKey,
  ...props
}: BrowserProps & { scopeKey?: string }) {
  const [agent, setAgent] = useState<HistoryAgent | null>(null);
  return (
    <HistoryBrowserContent
      key={scopeKey}
      {...props}
      agent={agent}
      setAgent={setAgent}
    />
  );
}

function HistoryBrowserContent({
  stores,
  onPermissions,
  accessStatus = "ready",
  agent,
  setAgent,
}: BrowserProps & {
  agent: HistoryAgent | null;
  setAgent: (agent: HistoryAgent | null) => void;
}) {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const [refreshing, setRefreshing] = useState(false);
  const [search, setSearch] = useState("");
  const [folderSearch, setFolderSearch] = useState("");
  const [project, setProject] = useState<ProjectFilter>({ kind: "all" });
  const [key, setKey] = useState("");
  const trash = useHistoryTrash(stores);
  const [moveSelection, setMoveSelection] = useState<{
    refs: HistoryRef[];
    gateway: GatewayHistoryRef[];
    unsupported: number;
  } | null>(null);
  const [bin, setBin] = useState(false);
  const [cleaning, setCleaning] = useState(false);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [scanning, setScanning] = useState(false);
  const [noShortMatches, setNoShortMatches] = useState(false);
  const [scanResult, setScanResult] = useState<{
    selected: number;
    skipped: number;
  } | null>(null);
  const [scanError, setScanError] = useState<unknown>();
  const selectionVersion = useRef(0);
  const resetSelection = useCallback(() => {
    selectionVersion.current++;
    setScanning(false);
    setScanError(null);
    setNoShortMatches(false);
    setScanResult(null);
    setChecked(new Set());
  }, []);
  const endCleanup = useCallback(() => {
    resetSelection();
    setMoveSelection(null);
    setCleaning(false);
  }, [resetSelection]);
  useEffect(endCleanup, [agent, endCleanup]);
  useEffect(() => {
    if (bin) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let unsubscribe: (() => void) | undefined;
    const refresh = () => {
      if (disposed || timer !== undefined) return;
      timer = setTimeout(() => {
        timer = undefined;
        if (disposed) return;
        for (const key of ["native-history", "history-route-observations"]) {
          void client
            .invalidateQueries({ queryKey: [key] }, { cancelRefetch: false })
            .catch(() => undefined);
        }
      }, 200);
    };
    void listen("security-audit-recorded", refresh)
      .then((off) => {
        if (disposed) off();
        else unsubscribe = off;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      if (timer !== undefined) clearTimeout(timer);
      unsubscribe?.();
    };
  }, [bin, client]);
  const input = useRef<HTMLInputElement>(null);
  const sources = useHistoryRows(stores);
  const term = search.trim().toLowerCase();
  const [debouncedTerm, setDebouncedTerm] = useState("");
  useEffect(() => {
    const timeout = window.setTimeout(() => setDebouncedTerm(term), 250);
    return () => window.clearTimeout(timeout);
  }, [term]);
  const searchActive = !!term && !bin && project.kind !== "gateway";
  const ready = searchActive && term === debouncedTerm;
  const query = ready
    ? {
        text: term,
        project:
          project.kind === "project"
            ? project.path
            : project.kind === "unfiled"
              ? ""
              : null,
      }
    : undefined;
  const searchSources = useHistoryRows(
    ready ? stores.filter((s) => !agent || agent === s.agent) : [],
    query,
  );
  useEffect(() => {
    for (const source of searchSources) {
      if (source.next !== null) source.loadMore();
    }
  }, [searchSources]);
  const searching =
    searchActive &&
    (term !== debouncedTerm ||
      searchSources.some((s) => s.pending || s.next !== null));
  const hits = searchSources.flatMap((s) => s.rows);
  const matched = new Set(hits.map((r) => historyKey(r.reference)));
  const rows = Array.from(
    new Map(
      [...sources.flatMap((s) => s.rows), ...hits].map((r) => [
        historyKey(r.reference),
        r,
      ]),
    ).values(),
  ).sort((a, b) => b.updated - a.updated);
  const observations = useQuery({
    queryKey: ["history-route-observations"],
    queryFn: nativeHistoryApi.observations,
    retry: false,
    gcTime: 0,
  });
  const observed = new Map(observations.data?.map((o) => [historyKey(o), o]));
  const local = new Set(
    rows.flatMap((r) =>
      r.matchKey
        ? [historyKey({ agent: r.reference.agent, key: r.matchKey })]
        : [],
    ),
  );
  const gateway = [...observed.values()].filter(
    (o) =>
      !local.has(historyKey(o)) &&
      o.updated > (trash.hidden.get(historyKey(o)) ?? -Infinity),
  );
  const installations = useInstalledHistoryAgents();
  const filterAgents = installations.data ?? [];
  useEffect(() => {
    if (agent && installations.data && !installations.data.includes(agent))
      setAgent(null);
  }, [agent, installations.data, setAgent]);
  const filteredRows = rows.filter(
    (r) => !agent || r.reference.agent === agent,
  );
  const filteredGateway = gateway.filter((o) => !agent || agent === o.agent);
  const filteredSources = sources.filter((s) => !agent || s.agent === agent);
  const projects = new Map<string, number>();
  for (const r of filteredRows) {
    if (r.project) projects.set(r.project, (projects.get(r.project) ?? 0) + 1);
  }
  const matches = (value: string) =>
    value.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase());
  const visible = filteredRows.filter(
    (r) =>
      (project.kind === "all" ||
        (project.kind === "project"
          ? r.project === project.path
          : project.kind === "unfiled" && !r.project)) &&
      (matched.has(historyKey(r.reference)) ||
        matches(historyTitle(t, r)) ||
        matches(r.project ?? "")),
  );
  const via =
    project.kind === "all" || project.kind === "gateway"
      ? filteredGateway.filter((o) =>
          matches(`${agentName(t, o.agent)} ${o.model}`),
        )
      : [];
  const currentGateway =
    via.find((o) => "gateway/" + historyKey(o) === key) ??
    (!visible.length ? via[0] : undefined);
  const current = currentGateway
    ? undefined
    : (visible.find((r) => historyKey(r.reference) === key) ?? visible[0]);
  const displayedKey = current
    ? historyKey(current.reference)
    : currentGateway
      ? "gateway/" + historyKey(currentGateway)
      : "";
  useEffect(() => {
    if (bin) return;
    const onFocus = () => {
      if (displayedKey) setKey(displayedKey);
      for (const queryKey of [
        "session-history-access",
        "native-history",
        "native-history-detail",
        "history-route-observations",
      ]) {
        void client.refetchQueries(
          { queryKey: [queryKey], type: "active" },
          { cancelRefetch: false },
        );
      }
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [bin, client, displayedKey]);
  const total = rows.length + gateway.length;
  const hasUnknownCount = (s: (typeof sources)[number]) =>
    s.next !== null || s.partial || s.pending || !!s.error;
  const more =
    !term &&
    project.kind !== "gateway" &&
    filteredSources.some((s) => s.next !== null);
  const localIncomplete = filteredSources.some(hasUnknownCount);
  const gatewayPending = observations.isLoading || observations.isError;
  const visibleIncomplete =
    (project.kind !== "gateway" &&
      (term
        ? searching || searchSources.some((s) => s.partial || !!s.error)
        : localIncomplete)) ||
    ((project.kind === "all" || project.kind === "gateway") && gatewayPending);
  const unfiled = filteredRows.filter((r) => !r.project).length;
  const projectLabel =
    project.kind === "project"
      ? basename(project.path)
      : t(
          project.kind === "unfiled"
            ? "sessionHistory.unfiled"
            : project.kind === "gateway"
              ? "sessionHistory.gateway"
              : "sessionHistory.allProjects",
        );
  useEffect(() => {
    const focus = (e: KeyboardEvent) => {
      if (
        (e.metaKey || e.ctrlKey) &&
        e.key.toLowerCase() === "f" &&
        !document.querySelector('[role="dialog"]')
      ) {
        e.preventDefault();
        input.current?.focus();
      }
    };
    window.addEventListener("keydown", focus);
    return () => window.removeEventListener("keydown", focus);
  }, []);
  function folder(value: ProjectFilter, label: string, count: string | number) {
    const active =
      project.kind === value.kind &&
      (value.kind !== "project" ||
        (project.kind === "project" && project.path === value.path));
    const Icon =
      value.kind === "project"
        ? Folder
        : value.kind === "gateway"
          ? Zap
          : MessageSquare;
    return (
      <button
        type="button"
        key={value.kind === "project" ? value.path : value.kind}
        title={value.kind === "project" ? value.path : label}
        aria-pressed={active}
        className="history-folder"
        onClick={() => {
          endCleanup();
          setProject(value);
          setKey("");
        }}
      >
        <Icon size={14} />
        <span>{label}</span>
        <small>{count}</small>
      </button>
    );
  }
  const selectedStore = stores.find((s) => s.agent === agent);
  const paused = stores[0]?.globalEnabled === false;
  const needsGrant = !paused && selectedStore?.scope && !selectedStore.granted;
  const availableStores = stores.filter((s) => !agent || s.agent === agent);
  const listLoading =
    accessStatus === "loading" ||
    searching ||
    filteredSources.some((s) => s.pending) ||
    observations.isLoading;
  let status = term ? "sessionHistory.searchEmpty" : "sessionHistory.empty";
  if (listLoading) {
    status = "common.loading";
  } else if (accessStatus === "error") {
    status = "sessionHistory.error";
  } else if (
    [...filteredSources, ...searchSources].some((s) => s.error) ||
    observations.isError
  ) {
    status = "sessionHistory.readFailed";
  } else if (!filteredSources.length && !filteredGateway.length) {
    status = paused
      ? "sessionHistory.localAccess.paused"
      : availableStores.length && availableStores.every((s) => !s.home)
        ? "sessionHistory.unavailable"
        : "sessionHistory.accessNeeded";
  }
  const trashable = visible.filter((r) => cleanupEffect(r) !== "unsupported");
  const unsupportedCount = visible.length - trashable.length;
  const selected = trashable
    .filter((r) => checked.has(historyKey(r.reference)))
    .map((r) => r.reference);
  const selectedGateway = via
    .filter((o) => checked.has(gatewaySelectionKey(o)))
    .map(({ agent, key, updated }) => ({ agent, key, updated }));
  const selectedCount = selected.length + selectedGateway.length;
  const selectedVaryOnly = trashable.filter(
    (r) =>
      checked.has(historyKey(r.reference)) && cleanupEffect(r) === "varyOnly",
  ).length;
  function toggle(key: string, selected: boolean) {
    setChecked((prev) => {
      const next = new Set(prev);
      if (selected) next.add(key);
      else next.delete(key);
      return next;
    });
  }
  const busy = trash.change.isPending;
  function startCleanup() {
    if (cleaning) {
      endCleanup();
      return;
    }
    resetSelection();
    setCleaning(true);
  }
  async function chooseShort() {
    const version = ++selectionVersion.current;
    setScanning(true);
    setScanError(null);
    setNoShortMatches(false);
    setScanResult(null);
    try {
      const sets = await Promise.allSettled(
        byAgent(trashable.map((r) => r.reference)).map((g) =>
          historyTrashApi.short(g.agent, g.refs),
        ),
      );
      if (selectionVersion.current === version) {
        const matches = new Set(
          sets.flatMap((s) =>
            s.status === "fulfilled"
              ? (Array.isArray(s.value) ? s.value : s.value.matches).map(
                  historyKey,
                )
              : [],
          ),
        );
        for (const row of via) matches.add(gatewaySelectionKey(row));
        const failed = sets.find((s) => s.status === "rejected");
        if (failed) setScanError(failed.reason ?? "sessionHistory.readFailed");
        setChecked(matches);
        setScanResult({
          selected: matches.size,
          skipped: sets.reduce(
            (count, result) =>
              count +
              (result.status === "fulfilled" && !Array.isArray(result.value)
                ? result.value.skippedUnverified
                : 0),
            0,
          ),
        });
        setNoShortMatches(!failed && matches.size === 0);
      }
    } catch (e) {
      if (selectionVersion.current === version) setScanError(e);
    } finally {
      if (selectionVersion.current === version) setScanning(false);
    }
  }
  function move(
    refs: HistoryRef[],
    gateway: GatewayHistoryRef[] = [],
    unsupported = 0,
  ) {
    if (refs.length || gateway.length) {
      trash.change.reset();
      setMoveSelection({ refs, gateway, unsupported });
      return;
    }
    applyMove(refs, gateway);
  }
  function applyMove(refs: HistoryRef[], gateway: GatewayHistoryRef[]) {
    trash.change.mutate(
      { kind: "move", refs, gateway },
      {
        onSuccess: () => {
          resetSelection();
          setMoveSelection(null);
        },
      },
    );
  }
  const moveError = moveSelection ? trash.change.error : null;
  const retrySelection =
    moveSelection && moveError
      ? {
          unsupported: moveSelection.unsupported,
          refs: moveSelection.refs.filter((ref) =>
            trashable.some(
              (row) => historyKey(row.reference) === historyKey(ref),
            ),
          ),
          gateway: moveSelection.gateway.filter((ref) =>
            via.some(
              (row) => gatewaySelectionKey(row) === gatewaySelectionKey(ref),
            ),
          ),
        }
      : moveSelection;
  const moveCount =
    (retrySelection?.refs.length ?? 0) + (retrySelection?.gateway.length ?? 0);
  const moveVaryOnly = (retrySelection?.refs ?? []).filter((ref) =>
    visible.some(
      (r) =>
        historyKey(r.reference) === historyKey(ref) &&
        cleanupEffect(r) === "varyOnly",
    ),
  ).length;
  function cleanupNotice(
    varyOnly: number,
    gateway: number,
    unsupported = unsupportedCount,
  ) {
    return [
      varyOnly
        ? t("sessionHistory.cleanup.varyOnlySelection", { count: varyOnly })
        : "",
      gateway
        ? t("sessionHistory.cleanup.gatewaySelection", { count: gateway })
        : "",
      unsupported
        ? t("sessionHistory.cleanup.unsupportedSelection", {
            count: unsupported,
          })
        : "",
    ]
      .filter(Boolean)
      .join(" ");
  }
  function closeMove() {
    trash.change.reset();
    setMoveSelection(null);
  }
  async function refresh() {
    if (refreshing) return;
    setRefreshing(true);
    setKey(displayedKey);
    try {
      await Promise.all([
        installations.refetch(),
        client.refetchQueries({
          queryKey: ["session-history-access"],
          type: "active",
        }),
        client.refetchQueries({ queryKey: ["native-history"], type: "active" }),
        observations.refetch(),
        trash.refresh(),
        client.refetchQueries({
          queryKey: ["native-history-detail"],
          type: "active",
        }),
      ]);
    } finally {
      setRefreshing(false);
    }
  }
  if (bin)
    return (
      <HistoryTrashView
        entries={trash.entries}
        loading={trash.pending}
        error={trash.error}
        busy={busy}
        onBack={() => setBin(false)}
        onRestore={(entry) => trash.change.mutate({ kind: "restore", entry })}
        onPurge={(entries) => trash.change.mutate({ kind: "purge", entries })}
        onRetry={() => {
          trash.change.reset();
          void trash.refresh();
        }}
      />
    );
  return (
    <>
      <header className="history-toolbar">
        <h1>{t("workspaceNav.sessions")}</h1>
        <span className="history-count">
          {t("sessionHistory.inventory", {
            projects: countLabel(
              new Set(rows.map((r) => r.project).filter(Boolean)).size,
              sources.some(hasUnknownCount),
            ),
            total: countLabel(
              total,
              sources.some(hasUnknownCount) || gatewayPending,
            ),
          })}
        </span>
        <label className="history-search history-global-search">
          <Search />
          <input
            ref={input}
            aria-label={t("sessionHistory.search")}
            placeholder={t("sessionHistory.search")}
            value={search}
            onChange={(e) => {
              resetSelection();
              setSearch(e.target.value);
            }}
          />
          <kbd aria-hidden="true">{isMac() ? "⌘F" : "Ctrl F"}</kbd>
        </label>
        <button
          className="history-control"
          onClick={() => {
            endCleanup();
            trash.change.reset();
            void trash.refresh();
            setBin(true);
          }}
        >
          {t("sessionHistory.cleanup.binButton", {
            countLabel: trash.count,
          })}
        </button>
        {cleaning ? (
          <button className="history-control" onClick={endCleanup}>
            {t("sessionHistory.cleanup.exit")}
          </button>
        ) : (
          onPermissions && (
            <button
              className="history-control"
              aria-haspopup="dialog"
              onClick={() => onPermissions?.()}
            >
              {t("sessionHistory.permissions")}
            </button>
          )
        )}
      </header>
      <div className="history-columns">
        <section
          className="history-projects"
          aria-label={t("sessionHistory.projects")}
        >
          <div className="history-kicker">
            <h2>{t("sessionHistory.projects")}</h2>
            <span>
              {t("sessionHistory.cleanup.projectCount", {
                number: countLabel(projects.size, localIncomplete),
              })}
            </span>
          </div>
          <label className="history-search">
            <Search />
            <input
              aria-label={t("sessionHistory.filterProjects")}
              placeholder={t("sessionHistory.filterProjects")}
              value={folderSearch}
              onChange={(e) => setFolderSearch(e.target.value)}
            />
          </label>
          {folder(
            { kind: "all" },
            t("sessionHistory.allProjects"),
            countLabel(
              filteredRows.length + filteredGateway.length,
              localIncomplete || gatewayPending,
            ),
          )}
          <HistoryAgentFilter
            agents={filterAgents}
            disabled={accessStatus === "loading" || installations.isPending}
            value={agent}
            onChange={(next) => {
              if (
                next &&
                project.kind === "project" &&
                !rows.some(
                  (r) =>
                    r.reference.agent === next && r.project === project.path,
                )
              ) {
                setProject({ kind: "all" });
              }
              setAgent(next);
            }}
          />
          <h3>{t("sessionHistory.projectList")}</h3>
          <div className="history-project-content" tabIndex={0}>
            {Array.from(projects)
              .filter(([p]) =>
                p.toLowerCase().includes(folderSearch.trim().toLowerCase()),
              )
              .map(([p, n]) =>
                folder(
                  { kind: "project", path: p },
                  basename(p),
                  countLabel(n, localIncomplete),
                ),
              )}
            {(unfiled > 0 || filteredGateway.length > 0) && (
              <h3>{t("sessionHistory.otherSources")}</h3>
            )}
            {unfiled > 0 &&
              folder(
                { kind: "unfiled" },
                t("sessionHistory.unfiled"),
                countLabel(unfiled, localIncomplete),
              )}
            {filteredGateway.length > 0 &&
              folder(
                { kind: "gateway" },
                t("sessionHistory.gateway"),
                filteredGateway.length,
              )}
          </div>
        </section>
        <section className="history-list history-fixed-pane">
          <div className="history-list-header">
            <div className="history-project-heading">
              <div>
                <h2>
                  <span title={projectLabel}>{projectLabel}</span>
                  <span>
                    ·{" "}
                    {t("sessionHistory.cleanup.rowCount", {
                      number: countLabel(
                        visible.length + via.length,
                        visibleIncomplete,
                      ),
                    })}
                  </span>
                </h2>
                {project.kind === "project" && (
                  <p title={project.path}>{project.path}</p>
                )}
              </div>
              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  className="history-control"
                  aria-label={t("sessionHistory.refresh")}
                  title={t("sessionHistory.refresh")}
                  aria-busy={refreshing}
                  disabled={refreshing}
                  onClick={() => void refresh()}
                >
                  <RefreshCw
                    size={13}
                    aria-hidden="true"
                    className={
                      refreshing ? "motion-safe:animate-spin" : undefined
                    }
                  />
                  {t("common.refresh")}
                </button>
                {(cleaning || visible.length > 0 || via.length > 0) && (
                  <button
                    className="history-control"
                    disabled={busy}
                    aria-pressed={cleaning}
                    onClick={startCleanup}
                  >
                    {t("sessionHistory.cleanup.start")}
                  </button>
                )}
              </div>
            </div>
          </div>
          {needsGrant && onPermissions && (
            <div className="history-notice">
              <p>
                {t("sessionHistory.agentAccessNeeded", {
                  agent: agentName(t, selectedStore.agent),
                })}
              </p>
              <button
                type="button"
                className="history-control"
                aria-haspopup="dialog"
                onClick={() => onPermissions(selectedStore.agent)}
              >
                {t(
                  selectedStore.hasSavedGrant
                    ? "sessionHistory.manageAccess"
                    : "sessionHistory.allow",
                )}
              </button>
            </div>
          )}
          {cleaning && (
            <div className="history-clean-bar">
              <p aria-live="polite">
                {t("sessionHistory.cleanup.selection", {
                  project: projectLabel,
                  number: selectedCount,
                })}
              </p>
              <div>
                <button
                  className="history-control history-trash-danger"
                  disabled={busy || scanning || !selectedCount}
                  onClick={() =>
                    move(selected, selectedGateway, unsupportedCount)
                  }
                >
                  {t("sessionHistory.cleanup.moveCount", {
                    number: selectedCount,
                  })}
                </button>
                <button
                  className="history-control"
                  disabled={busy || (!scanning && !selectedCount)}
                  onClick={resetSelection}
                >
                  {t("sessionHistory.cleanup.clearSelection")}
                </button>
                {(trashable.length > 0 || via.length > 0) && (
                  <button
                    className="history-control"
                    disabled={busy || scanning}
                    onClick={() => void chooseShort()}
                  >
                    {t(
                      scanning
                        ? "common.loading"
                        : "sessionHistory.cleanup.short",
                    )}
                  </button>
                )}
              </div>
            </div>
          )}
          {cleaning &&
            cleanupNotice(selectedVaryOnly, selectedGateway.length) && (
              <p className="history-notice" aria-live="polite">
                {cleanupNotice(selectedVaryOnly, selectedGateway.length)}
              </p>
            )}
          {visible.length > 0 && trashable.length === 0 && (
            <p className="history-notice">{t("sessionHistory.readOnly")}</p>
          )}
          {cleaning && scanResult && !noShortMatches && (
            <p className="history-notice" role="status">
              {t("sessionHistory.cleanup.shortResult", {
                count: scanResult.selected,
              })}
              {scanResult.skipped > 0 && (
                <>
                  {" "}
                  {t("sessionHistory.cleanup.skippedUnverified", {
                    count: scanResult.skipped,
                  })}
                </>
              )}
            </p>
          )}
          {cleaning && noShortMatches && checked.size === 0 && (
            <p className="history-notice" role="status">
              {t("sessionHistory.cleanup.noShortMatches")}
              {scanResult && scanResult.skipped > 0 && (
                <>
                  {" "}
                  {t("sessionHistory.cleanup.skippedUnverified", {
                    count: scanResult.skipped,
                  })}
                </>
              )}
            </p>
          )}
          {scanError || (!moveSelection && trash.change.error) ? (
            <p className="history-notice" role="alert">
              {t(historyError(scanError ?? trash.change.error))}
            </p>
          ) : null}
          {(term ? searchSources : filteredSources)
            .filter((s) => s.error)
            .map((s) => (
              <p className="history-notice" role="alert" key={s.agent}>
                {agentName(t, s.agent)} · {t(historyError(s.error))}
              </p>
            ))}
          {observations.isError && (
            <p className="history-notice" role="alert">
              {t("sessionHistory.observationsFailed")}
            </p>
          )}
          {(term ? searchSources : filteredSources).some((s) => s.partial) && (
            <p className="history-notice">{t("sessionHistory.partialList")}</p>
          )}
          {searching && (
            <p className="history-notice" role="status">
              {t("sessionHistory.searching")}
            </p>
          )}
          <HistoryScrollPane kind="list">
            {listLoading && !visible.length && !via.length && (
              <HistoryListSkeleton />
            )}
            {visible.map((r) => {
              const route = r.matchKey
                ? observed.get(
                    historyKey({ agent: r.reference.agent, key: r.matchKey }),
                  )
                : null;
              const source = t(
                r.archived
                  ? "sessionHistory.archived"
                  : route
                    ? "sessionHistory.observed"
                    : "sessionHistory.local",
              );
              const model = historyModel(r, route);
              return (
                <div
                  key={historyKey(r.reference)}
                  className={cleaning ? "history-check-row" : undefined}
                >
                  {cleaning && (
                    <input
                      type="checkbox"
                      title={t(cleanupLabel(cleanupEffect(r)))}
                      disabled={
                        busy || scanning || cleanupEffect(r) === "unsupported"
                      }
                      aria-label={historyTitle(t, r)}
                      checked={checked.has(historyKey(r.reference))}
                      onChange={(e) =>
                        toggle(historyKey(r.reference), e.target.checked)
                      }
                    />
                  )}
                  <button
                    className="history-card"
                    aria-pressed={current === r}
                    onClick={() => setKey(historyKey(r.reference))}
                  >
                    <span className="history-card-top">
                      <HistoryAgentIcon
                        agent={r.reference.agent}
                        title={source}
                      />
                      <span className="sr-only">{source}</span>
                      <strong title={historyTitle(t, r)}>
                        <HistoryHighlight
                          text={historyTitle(t, r)}
                          term={term}
                        />
                      </strong>
                      {r.updated > 0 && (
                        <time
                          dateTime={new Date(r.updated * 1000).toISOString()}
                        >
                          {relativeTime(r.updated, i18n.language || "en")}
                        </time>
                      )}
                    </span>
                    {cleaning && (
                      <small className="block">
                        {t(cleanupLabel(cleanupEffect(r)))}
                      </small>
                    )}
                    {term && !matches(historyTitle(t, r)) && (
                      <span className="history-search-excerpt">
                        {r.project && matches(r.project) ? (
                          <HistoryHighlight text={r.project} term={term} />
                        ) : (
                          <>
                            {t("sessionHistory.bodyMatch")}{" "}
                            <mark>{search.trim()}</mark>
                          </>
                        )}
                      </span>
                    )}
                    <HistoryCardMetadata
                      term={term}
                      agent={r.reference.agent}
                      model={model.label}
                      modelGateway={
                        !model.provider ? r.modelGateway : undefined
                      }
                      costUsd={r.costUsd ?? route?.costUsd}
                      costCredits={r.costCredits}
                      metrics={
                        r.metrics?.inputTokens != null ||
                        r.metrics?.outputTokens != null
                          ? r.metrics
                          : route?.metrics
                      }
                      redactions={
                        r.metrics?.redactions || route?.metrics?.redactions
                      }
                    />
                  </button>
                </div>
              );
            })}
            {via.map((o) => (
              <div
                key={"gateway/" + historyKey(o)}
                className={
                  cleaning ? "history-check-row" : "flex items-center gap-1"
                }
              >
                {cleaning && (
                  <input
                    type="checkbox"
                    disabled={busy || scanning}
                    checked={checked.has(gatewaySelectionKey(o))}
                    aria-label={t("sessionHistory.cleanup.gatewayRecord", {
                      agent: agentName(t, o.agent),
                      date: new Date(o.updated).toLocaleString(i18n.language),
                    })}
                    onChange={(e) =>
                      toggle(gatewaySelectionKey(o), e.target.checked)
                    }
                  />
                )}
                <button
                  className="history-card min-w-0 flex-1"
                  onClick={() => setKey("gateway/" + historyKey(o))}
                  aria-pressed={currentGateway === o}
                >
                  <span className="history-card-top">
                    <HistoryAgentIcon agent={o.agent} />
                    <strong>{t("sessionHistory.metadataOnly")}</strong>
                    <time
                      dateTime={new Date(o.updated).toISOString()}
                      title={new Date(o.updated).toLocaleString(i18n.language)}
                    >
                      {relativeTime(o.updated / 1000, i18n.language || "en")}
                    </time>
                  </span>
                  <HistoryCardMetadata
                    agent={o.agent}
                    term={term}
                    model={historyModel(undefined, o).label}
                    costUsd={o.costUsd}
                    metrics={o.metrics}
                    redactions={o.metrics?.redactions}
                  />
                </button>
                {!cleaning && (
                  <button
                    type="button"
                    className="history-control"
                    title={t("sessionHistory.cleanup.moveOne")}
                    aria-label={t("sessionHistory.cleanup.moveOne")}
                    disabled={busy}
                    onClick={() =>
                      move(
                        [],
                        [{ agent: o.agent, key: o.key, updated: o.updated }],
                      )
                    }
                  >
                    <Trash2 size={14} aria-hidden />
                  </button>
                )}
              </div>
            ))}
            {!listLoading && !visible.length && !via.length && (
              <p className="history-notice" role="status">
                {t(status)}
              </p>
            )}
            {more && (
              <button
                className="history-more"
                disabled={filteredSources.some((s) => s.pending)}
                onClick={() => filteredSources.forEach((s) => s.loadMore())}
              >
                {t("sessionHistory.more")}
              </button>
            )}
          </HistoryScrollPane>
        </section>
        <section
          className="history-detail history-fixed-pane"
          aria-label={t("sessionHistory.details")}
        >
          {current ? (
            <HistoryTranscript
              key={historyKey(current.reference)}
              row={current}
              term={term}
              onTrash={() => move([current.reference])}
              onRefresh={refresh}
              trashBusy={busy}
              stores={stores}
              route={
                current.matchKey
                  ? observed.get(
                      historyKey({
                        agent: current.reference.agent,
                        key: current.matchKey,
                      }),
                    )
                  : undefined
              }
            />
          ) : currentGateway ? (
            <div className="history-empty">
              <Zap />
              <h2>
                {historyModel(undefined, currentGateway).label ||
                  agentName(t, currentGateway.agent)}
              </h2>
              <HistorySource route={currentGateway} />
              <p>{t("sessionHistory.metadataOnly")}</p>
              <small>
                {agentName(t, currentGateway.agent)} ·{" "}
                {t("sessionHistory.turnCount", { count: 0, number: 0 })} ·{" "}
                {new Date(currentGateway.updated).toLocaleString(i18n.language)}
              </small>
            </div>
          ) : (
            <div className="history-empty">
              {sources.length ? <MessageSquare /> : <LockKeyhole />}
              <h2>{t(status)}</h2>
              {status === "sessionHistory.accessNeeded" &&
                !needsGrant &&
                onPermissions &&
                accessStatus !== "loading" && (
                  <button
                    className="history-primary"
                    onClick={() => onPermissions?.()}
                  >
                    {t("sessionHistory.manageAccess")}
                  </button>
                )}
            </div>
          )}
        </section>
      </div>
      <ConfirmDialog
        isOpen={moveSelection !== null}
        title={t("sessionHistory.cleanup.moveOne")}
        message={
          moveCount
            ? [
                t("sessionHistory.cleanup.moveConfirm", { count: moveCount }),
                cleanupNotice(
                  moveVaryOnly,
                  retrySelection?.gateway.length ?? 0,
                  retrySelection?.unsupported ?? 0,
                ),
              ]
                .filter(Boolean)
                .join(" ")
            : ""
        }
        pending={busy && moveSelection !== null}
        errorMessage={moveError ? t(historyError(moveError)) : undefined}
        confirmText={
          moveError ? t(moveCount ? "common.retry" : "common.close") : undefined
        }
        onCancel={closeMove}
        onConfirm={() => {
          if (!retrySelection || busy) return;
          if (!moveCount) {
            closeMove();
            return;
          }
          setMoveSelection(retrySelection);
          applyMove(retrySelection.refs, retrySelection.gateway);
        }}
      />
    </>
  );
}
