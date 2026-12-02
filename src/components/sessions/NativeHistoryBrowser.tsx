import { useEffect, useRef, useState } from "react";
import {
  useInfiniteQuery,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import {
  Folder,
  MessageSquare,
  Search,
  Zap,
  LockKeyhole,
  RefreshCw,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import {
  nativeHistoryApi,
  historyTrashApi,
  type HistoryRef,
  type HistoryAccess,
  type HistoryAgent,
} from "@/lib/api/sessions";
import { isMac } from "@/lib/platform";
import { byAgent, useHistoryTrash, HistoryTrashView } from "./HistoryTrash";
import { HistoryTranscript } from "./HistoryTranscript";

import { agentNames, basename, historyError } from "./historyDisplay";
function useRows(agent: HistoryAgent, stores: HistoryAccess[]) {
  const store = stores.find((s) => s.agent === agent);
  return useInfiniteQuery({
    queryKey: ["native-history", agent, store?.scope],
    enabled: !!store?.granted,
    queryFn: ({ pageParam }) => nativeHistoryApi.list(agent, pageParam),
    initialPageParam: 0,
    getNextPageParam: (p) => p.next,
    gcTime: 0,
    retry: false,
  });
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
type ProjectFilter =
  | { kind: "all" | "unfiled" | "gateway" }
  | { kind: "project"; path: string };

export function NativeHistoryBrowser({
  stores,
  onPermissions,
  accessStatus = "ready",
}: {
  stores: HistoryAccess[];
  onPermissions?: () => void;
  accessStatus?: "ready" | "loading" | "error";
}) {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const [refreshing, setRefreshing] = useState(false);
  const [search, setSearch] = useState("");
  const [folderSearch, setFolderSearch] = useState("");
  const [project, setProject] = useState<ProjectFilter>({ kind: "all" });
  const [agent, setAgent] = useState<HistoryAgent | null>(null);
  const [key, setKey] = useState("");
  const trash = useHistoryTrash(stores);
  const [bin, setBin] = useState(false);
  const [cleaning, setCleaning] = useState(false);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [scanning, setScanning] = useState(false);
  const [scanError, setScanError] = useState<unknown>();
  const selectionVersion = useRef(0);
  function resetSelection() {
    selectionVersion.current++;
    setScanning(false);
    setScanError(null);
    setChecked(new Set());
  }
  const input = useRef<HTMLInputElement>(null);
  const codex = useRows("codex", stores),
    claude = useRows("claude", stores);
  const queries = [codex, claude].filter((_, i) =>
    stores.some((s) => s.granted && s.agent === (i === 0 ? "codex" : "claude")),
  );
  const pages = queries.flatMap((q) =>
    q.isError ? [] : (q.data?.pages ?? []),
  );
  const rows = Array.from(
    new Map(
      pages.flatMap((p) => p.rows).map((r) => [r.reference.key, r]),
    ).values(),
  ).sort((a, b) => b.updated - a.updated);
  const observations = useQuery({
    queryKey: ["history-route-observations"],
    queryFn: nativeHistoryApi.observations,
    retry: false,
    gcTime: 0,
  });
  const observed = new Map(observations.data?.map((o) => [o.key, o]));
  const local = new Set(rows.map((r) => r.matchKey));
  const gateway = (observations.data ?? []).filter(
    (o) => !local.has(o.key) && !trash.hidden.has(o.key),
  );
  const projects = new Map<string, number>();
  for (const r of rows) {
    if (r.project) projects.set(r.project, (projects.get(r.project) ?? 0) + 1);
  }
  const matches = (value: string) =>
    value.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase());
  const visible = rows.filter(
    (r) =>
      (project.kind === "all" ||
        (project.kind === "project"
          ? r.project === project.path
          : project.kind === "unfiled" && !r.project)) &&
      (!agent || agent === r.reference.agent) &&
      matches(`${r.title ?? t("sessionHistory.untitled")} ${r.project ?? ""}`),
  );
  const via =
    project.kind === "all" || project.kind === "gateway"
      ? gateway.filter(
          (o) =>
            (!agent || agent === o.agent) &&
            matches(`${agentNames[o.agent]} ${o.model}`),
        )
      : [];
  const currentGateway =
    via.find((o) => o.key === key) ?? (!visible.length ? via[0] : undefined);
  const current = currentGateway
    ? undefined
    : (visible.find((r) => r.reference.key === key) ?? visible[0]);
  const total = rows.length + gateway.length,
    more = queries.some((q) => q.hasNextPage);
  const unfiled = rows.filter((r) => !r.project).length;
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
  function folder(value: ProjectFilter, label: string, count: number) {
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
          resetSelection();
          setCleaning(false);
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
  const status =
    accessStatus === "loading" || queries.some((q) => q.isLoading)
      ? "common.loading"
      : accessStatus === "error"
        ? "sessionHistory.error"
        : !queries.length && !gateway.length
          ? "sessionHistory.accessNeeded"
          : "sessionHistory.empty";
  const selected = visible
    .filter((r) => checked.has(r.reference.key))
    .map((r) => r.reference);
  const busy = trash.change.isPending;
  function endCleanup() {
    resetSelection();
    setCleaning(false);
  }
  function startCleanup() {
    if (cleaning) {
      endCleanup();
      return;
    }
    const anchor = current ?? visible[0];
    if (project.kind === "all" && anchor) {
      setProject(
        anchor.project
          ? { kind: "project", path: anchor.project }
          : { kind: "unfiled" },
      );
    }
    resetSelection();
    setCleaning(true);
  }
  async function chooseShort() {
    const version = ++selectionVersion.current;
    setScanning(true);
    setScanError(null);
    try {
      const sets = await Promise.all(
        byAgent(visible.map((r) => r.reference)).map((g) =>
          historyTrashApi.short(g.agent, g.refs),
        ),
      );
      if (selectionVersion.current === version)
        setChecked(new Set(sets.flat().map((r) => r.key)));
    } catch (e) {
      if (selectionVersion.current === version) setScanError(e);
    } finally {
      if (selectionVersion.current === version) setScanning(false);
    }
  }
  function move(refs: HistoryRef[]) {
    trash.change.mutate({ kind: "move", refs }, { onSuccess: resetSelection });
  }
  async function refresh() {
    if (refreshing) return;
    setRefreshing(true);
    setKey(current?.reference.key ?? currentGateway?.key ?? "");
    try {
      await Promise.all([
        ...queries.map((query) => query.refetch()),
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
        expired={trash.expired}
        loading={trash.pending}
        error={trash.error}
        busy={busy}
        onBack={() => setBin(false)}
        onRestore={(ref) => trash.change.mutate({ kind: "restore", ref })}
        onClear={() => trash.change.mutate({ kind: "clear" })}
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
            projects: projects.size,
            total: `${total}${more ? "+" : ""}`,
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
            countLabel:
              trash.pending || trash.error ? "…" : trash.entries.length,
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
              onClick={onPermissions}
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
                number: projects.size,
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
          {folder({ kind: "all" }, t("sessionHistory.allProjects"), total)}
          <h3>{t("sessionHistory.projectList")}</h3>
          {Array.from(projects)
            .filter(([p]) =>
              p.toLowerCase().includes(folderSearch.trim().toLowerCase()),
            )
            .map(([p, n]) =>
              folder({ kind: "project", path: p }, basename(p), n),
            )}
          {(unfiled > 0 || gateway.length > 0) && (
            <h3>{t("sessionHistory.otherSources")}</h3>
          )}
          {unfiled > 0 &&
            folder({ kind: "unfiled" }, t("sessionHistory.unfiled"), unfiled)}
          {gateway.length > 0 &&
            folder(
              { kind: "gateway" },
              t("sessionHistory.gateway"),
              gateway.length,
            )}
        </section>
        <section
          className="history-list"
          aria-label={t("workspaceNav.sessions")}
        >
          <div className="history-list-header">
            <div className="history-project-heading">
              <div>
                <h2>
                  {projectLabel} ·{" "}
                  {t("sessionHistory.cleanup.rowCount", {
                    number: `${visible.length + via.length}${more ? "+" : ""}`,
                  })}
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
                <button
                  className="history-control"
                  disabled={busy || (!cleaning && !visible.length)}
                  aria-pressed={cleaning}
                  onClick={startCleanup}
                >
                  {t("sessionHistory.cleanup.start")}
                </button>
              </div>
            </div>
            <div className="history-chips">
              <button
                aria-pressed={!agent}
                onClick={() => {
                  resetSelection();
                  setAgent(null);
                }}
              >
                {t("sessionHistory.allAgents")}
              </button>
              {stores
                .filter(
                  (s) => s.granted || gateway.some((o) => o.agent === s.agent),
                )
                .map((s) => (
                  <button
                    key={s.agent}
                    onClick={() => {
                      resetSelection();
                      setAgent(s.agent);
                    }}
                    aria-pressed={agent === s.agent}
                  >
                    {agentNames[s.agent]}
                  </button>
                ))}
            </div>
          </div>
          {cleaning && (
            <div className="history-clean-bar">
              <p aria-live="polite">
                {t("sessionHistory.cleanup.selection", {
                  project: projectLabel,
                  number: selected.length,
                })}
              </p>
              <div>
                <button
                  className="history-control history-trash-danger"
                  disabled={busy || scanning || !selected.length}
                  onClick={() => move(selected)}
                >
                  {t("sessionHistory.cleanup.moveCount", {
                    number: selected.length,
                  })}
                </button>
                <button
                  className="history-control"
                  disabled={busy || scanning || !visible.length}
                  onClick={() => void chooseShort()}
                >
                  {t(
                    scanning
                      ? "common.loading"
                      : "sessionHistory.cleanup.short",
                  )}
                </button>
              </div>
            </div>
          )}
          {scanError || trash.change.error ? (
            <p className="history-notice" role="alert">
              {t(historyError(scanError ?? trash.change.error))}
            </p>
          ) : null}
          {queries
            .filter((q) => q.isError)
            .map((q, i) => (
              <p className="history-notice" role="alert" key={i}>
                {t(historyError(q.error))}
              </p>
            ))}
          {pages.some((p) => p.partial) && (
            <p className="history-notice">{t("sessionHistory.partialList")}</p>
          )}
          {visible.map((r) => {
            const route = r.matchKey ? observed.get(r.matchKey) : null;
            return (
              <div
                key={r.reference.key}
                className={cleaning ? "history-check-row" : undefined}
              >
                {cleaning && (
                  <input
                    type="checkbox"
                    disabled={busy || scanning}
                    aria-label={r.title ?? t("sessionHistory.untitled")}
                    checked={checked.has(r.reference.key)}
                    onChange={(e) => {
                      const next = new Set(checked);
                      if (e.target.checked) next.add(r.reference.key);
                      else next.delete(r.reference.key);
                      setChecked(next);
                    }}
                  />
                )}
                <button
                  className="history-card"
                  aria-pressed={current === r}
                  onClick={() => setKey(r.reference.key)}
                >
                  <span className="history-card-top">
                    <i data-agent={r.reference.agent}>
                      {r.reference.agent === "codex" ? "X" : "C"}
                    </i>
                    <strong>{r.title ?? t("sessionHistory.untitled")}</strong>
                    <time dateTime={new Date(r.updated * 1000).toISOString()}>
                      {relativeTime(r.updated, i18n.language || "en")}
                    </time>
                  </span>
                  <span className="history-card-meta">
                    <span
                      className="history-card-model"
                      title={route?.model || undefined}
                    >
                      {agentNames[r.reference.agent]}
                      {route?.model && ` · ${route.model}`}
                    </span>
                    <small>
                      {r.archived
                        ? t("sessionHistory.archived")
                        : t(
                            route
                              ? "sessionHistory.observed"
                              : "sessionHistory.local",
                          )}
                    </small>
                  </span>
                </button>
              </div>
            );
          })}
          {via.map((o) => (
            <button
              key={o.key}
              className="history-card"
              onClick={() => setKey(o.key)}
              aria-pressed={currentGateway === o}
            >
              <strong>
                {agentNames[o.agent]}
                {o.model && ` · ${o.model}`}
              </strong>
              <span className="history-card-meta">
                {t("sessionHistory.metadataOnly")}
              </span>
            </button>
          ))}
          {!visible.length && !via.length && (
            <p className="history-notice" role="status">
              {t(status)}
            </p>
          )}
          {more && (
            <button
              className="history-more"
              disabled={queries.some((q) => q.isFetching)}
              onClick={() =>
                queries.forEach((q) => {
                  if (q.hasNextPage) void q.fetchNextPage();
                })
              }
            >
              {t("sessionHistory.more")}
            </button>
          )}
        </section>
        <section
          className="history-detail"
          aria-label={t("sessionHistory.details")}
        >
          {current ? (
            <HistoryTranscript
              key={current.reference.key}
              row={current}
              onTrash={() => move([current.reference])}
              onRefresh={refresh}
              trashBusy={busy}
              stores={stores}
              route={
                current.matchKey ? observed.get(current.matchKey) : undefined
              }
            />
          ) : currentGateway ? (
            <div className="history-empty">
              <Zap />
              <h2>
                {currentGateway.model || agentNames[currentGateway.agent]}
              </h2>
              <p>{t("sessionHistory.metadataOnly")}</p>
              <small>
                {agentNames[currentGateway.agent]} ·{" "}
                {new Date(currentGateway.updated).toLocaleString(i18n.language)}
              </small>
            </div>
          ) : (
            <div className="history-empty">
              {queries.length ? <MessageSquare /> : <LockKeyhole />}
              <h2>{t(queries.length ? "sessionHistory.pick" : status)}</h2>
              {!queries.length &&
                onPermissions &&
                accessStatus !== "loading" && (
                  <button className="history-primary" onClick={onPermissions}>
                    {t("sessionHistory.manageAccess")}
                  </button>
                )}
            </div>
          )}
        </section>
      </div>
    </>
  );
}
