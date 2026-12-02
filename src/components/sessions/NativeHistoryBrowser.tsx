import { useEffect, useRef, useState } from "react";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import {
  Folder,
  MessageSquare,
  RefreshCw,
  Search,
  Zap,
  LockKeyhole,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import {
  nativeHistoryApi,
  type HistoryAccess,
  type HistoryAgent,
} from "@/lib/api/sessions";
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
  const [search, setSearch] = useState("");
  const [folderSearch, setFolderSearch] = useState("");
  const [project, setProject] = useState<ProjectFilter>({ kind: "all" });
  const [agent, setAgent] = useState<HistoryAgent | null>(null);
  const [key, setKey] = useState("");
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
  const gateway = (observations.data ?? []).filter((o) => !local.has(o.key));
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
      matches(`${r.title} ${r.project ?? ""}`),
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
            onChange={(e) => setSearch(e.target.value)}
          />
        </label>
        <button
          className="history-control"
          title={t("sessionHistory.refresh")}
          aria-label={t("sessionHistory.refresh")}
          onClick={() => {
            queries.forEach((q) => void q.refetch());
            void observations.refetch();
          }}
        >
          <RefreshCw size={14} />
        </button>
        {onPermissions && (
          <button
            className="history-control"
            aria-haspopup="dialog"
            onClick={onPermissions}
          >
            {t("sessionHistory.permissions")}
          </button>
        )}
      </header>
      <div className="history-columns">
        <section
          className="history-projects"
          aria-label={t("sessionHistory.projects")}
        >
          <div className="history-kicker">
            <h2>{t("sessionHistory.projects")}</h2>
            <span>{projects.size}</span>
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
            <h2>
              {projectLabel} · {visible.length + via.length}
              {more ? "+" : ""}
            </h2>
            {project.kind === "project" && (
              <p title={project.path}>{project.path}</p>
            )}
            <div className="history-chips">
              <button aria-pressed={!agent} onClick={() => setAgent(null)}>
                {t("sessionHistory.allAgents")}
              </button>
              {stores
                .filter(
                  (s) => s.granted || gateway.some((o) => o.agent === s.agent),
                )
                .map((s) => (
                  <button
                    key={s.agent}
                    onClick={() => setAgent(s.agent)}
                    aria-pressed={agent === s.agent}
                  >
                    {agentNames[s.agent]}
                  </button>
                ))}
            </div>
          </div>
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
              <button
                className="history-card"
                key={r.reference.key}
                aria-pressed={current === r}
                onClick={() => setKey(r.reference.key)}
              >
                <span className="history-card-top">
                  <i data-agent={r.reference.agent}>
                    {r.reference.agent === "codex" ? "X" : "C"}
                  </i>
                  <strong>{r.title}</strong>
                  <time dateTime={new Date(r.updated * 1000).toISOString()}>
                    {relativeTime(r.updated, i18n.language || "en")}
                  </time>
                </span>
                <span className="history-card-meta">
                  {agentNames[r.reference.agent]}
                  {route?.model && ` · ${route.model}`}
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
                {agentNames[o.agent]} · {o.model}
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
              stores={stores}
              route={
                current.matchKey ? observed.get(current.matchKey) : undefined
              }
            />
          ) : currentGateway ? (
            <div className="history-empty">
              <Zap />
              <h2>{currentGateway.model}</h2>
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
