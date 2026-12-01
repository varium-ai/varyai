import { useState } from "react";
import { useInfiniteQuery, useMutation, useQuery } from "@tanstack/react-query";
import {
  ArrowLeftRight,
  Clipboard,
  Folder,
  Play,
  RefreshCw,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import {
  nativeHistoryApi,
  type HistoryAccess,
  type HistoryAgent,
  type HistoryRow,
} from "@/lib/api/sessions";

const names = { codex: "Codex", claude: "Claude Code" };
function errorKey(e: unknown) {
  const key = String(e);
  return /^sessionHistory\.[a-zA-Z]+$/.test(key)
    ? key
    : "sessionHistory.readFailed";
}
function useRows(store: HistoryAccess | undefined, agent: HistoryAgent) {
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

export function NativeHistoryBrowser({ stores }: { stores: HistoryAccess[] }) {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");
  const [project, setProject] = useState<string | null>(null);
  const [agent, setAgent] = useState("");
  const [key, setKey] = useState("");
  const codex = useRows(
    stores.find((s) => s.agent === "codex"),
    "codex",
  );
  const claude = useRows(
    stores.find((s) => s.agent === "claude"),
    "claude",
  );
  const queries = [codex, claude].filter((_, i) =>
    stores.some((s) => s.agent === (i === 0 ? "codex" : "claude") && s.granted),
  );
  const pages = queries.flatMap((q) =>
    q.isError ? [] : (q.data?.pages ?? []),
  );
  const rows = Array.from(
    new Map(
      pages.flatMap((p) => p.rows).map((r) => [r.reference.key, r]),
    ).values(),
  ).sort((a, b) => b.updated - a.updated);
  const projects = Array.from(
    new Set(rows.map((r) => r.project).filter((p): p is string => !!p)),
  ).sort();
  const visible = rows.filter(
    (r) =>
      (!agent || agent === r.reference.agent) &&
      (!project || r.project === project) &&
      `${r.title} ${r.project ?? ""}`
        .toLowerCase()
        .includes(search.toLowerCase()),
  );
  const selected = visible.find((r) => r.reference.key === key);
  const observations = useQuery({
    queryKey: ["history-route-observations"],
    queryFn: nativeHistoryApi.observations,
    retry: false,
    gcTime: 0,
  });
  const observed = new Set(observations.data?.map((o) => o.key));
  const local = new Set(rows.map((r) => r.matchKey));
  const gateway = (observations.data ?? []).filter(
    (o) =>
      !local.has(o.key) &&
      !project &&
      (!agent || agent === o.agent) &&
      `${names[o.agent]} ${o.model}`
        .toLowerCase()
        .includes(search.toLowerCase()),
  );
  if (!queries.length && !observations.data?.length) return null;
  return (
    <div className="space-y-3 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <Input
          aria-label={t("sessionHistory.search")}
          placeholder={t("sessionHistory.search")}
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          className="max-w-sm"
        />
        <select
          className="rounded-md border border-border bg-card p-1.5"
          value={agent}
          aria-label="Agent"
          onChange={(e) => setAgent(e.target.value)}
        >
          <option value="">{t("sessionHistory.allAgents")}</option>
          {stores
            .filter(
              (s) =>
                s.granted ||
                observations.data?.some((o) => o.agent === s.agent),
            )
            .map((s) => (
              <option key={s.agent} value={s.agent}>
                {names[s.agent]}
              </option>
            ))}
        </select>
        <Button
          variant="ghost"
          title={t("sessionHistory.refresh")}
          aria-label={t("sessionHistory.refresh")}
          onClick={() => {
            queries.forEach((q) => void q.refetch());
            void observations.refetch();
          }}
        >
          <RefreshCw size={16} />
        </Button>
      </div>
      {queries.some((q) => q.isLoading) && (
        <p role="status">{t("common.loading")}</p>
      )}
      {queries
        .filter((q) => q.isError)
        .map((q, i) => (
          <p key={i} role="alert">
            {t(errorKey(q.error))}
          </p>
        ))}
      {pages.some((p) => p.partial) && (
        <p className="text-xs text-muted-foreground">
          {t("sessionHistory.partialList")}
        </p>
      )}
      <div className="grid min-h-72 grid-cols-1 divide-border overflow-hidden rounded-md border border-border md:grid-cols-[minmax(110px,0.7fr)_minmax(165px,1fr)_minmax(240px,2fr)] md:divide-x">
        <div className="min-w-0 space-y-1 bg-muted/40 p-2">
          <h2 className="p-1 font-medium">{t("sessionHistory.projects")}</h2>
          {[null, ...projects].map((p) => (
            <button
              key={p ?? "all"}
              title={p ?? undefined}
              aria-pressed={project === p}
              onClick={() => setProject(p)}
              className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left aria-pressed:bg-primary/10 aria-pressed:text-primary"
            >
              <Folder size={14} className="shrink-0" />
              <span className="truncate">
                {p?.split(/[\\/]/).filter(Boolean).at(-1) ||
                  p ||
                  t("sessionHistory.allProjects")}
              </span>
            </button>
          ))}
        </div>
        <div className="min-w-0 space-y-1 p-2">
          <h2 className="p-1 font-medium">
            {t("workspaceNav.sessions")} · {visible.length}
          </h2>
          {visible.map((r) => (
            <button
              key={r.reference.key}
              aria-pressed={selected === r}
              onClick={() => setKey(r.reference.key)}
              className="block w-full rounded border border-transparent px-2 py-2 text-left hover:bg-muted aria-pressed:border-primary/40 aria-pressed:bg-primary/10"
            >
              <span className="line-clamp-2 break-words">{r.title}</span>
              <small className="text-muted-foreground">
                {names[r.reference.agent]} ·{" "}
                {new Date(r.updated * 1000).toLocaleDateString()}{" "}
                {r.archived ? t("sessionHistory.archived") : ""}
                {r.matchKey && observed.has(r.matchKey)
                  ? ` · ${t("sessionHistory.observed")}`
                  : ""}
              </small>
            </button>
          ))}
          {!visible.length && pages.length > 0 && (
            <p className="p-2 text-muted-foreground">
              {t("sessionHistory.empty")}
            </p>
          )}
          {gateway.map((o) => (
            <div
              key={o.key}
              className="space-y-1 border-t border-border px-2 py-2 text-xs"
            >
              <p>
                {names[o.agent]} · {o.model}
              </p>
              <p className="text-muted-foreground">
                {t("sessionHistory.metadataOnly")} ·{" "}
                {new Date(o.updated).toLocaleDateString()}
              </p>
            </div>
          ))}
          {queries.some((q) => q.hasNextPage) && (
            <Button
              variant="ghost"
              disabled={queries.some((q) => q.isFetching)}
              onClick={() =>
                queries.forEach((q) => {
                  if (q.hasNextPage) void q.fetchNextPage();
                })
              }
            >
              {t("sessionHistory.more")}
            </Button>
          )}
        </div>
        <div className="min-w-0 p-3">
          {selected ? (
            <Transcript
              key={selected.reference.key}
              row={selected}
              stores={stores}
            />
          ) : (
            <p className="text-muted-foreground">{t("sessionHistory.pick")}</p>
          )}
        </div>
      </div>
    </div>
  );
}

function Transcript({
  row,
  stores,
}: {
  row: HistoryRow;
  stores: HistoryAccess[];
}) {
  const { t } = useTranslation();
  const [confirm, setConfirm] = useState(false);
  const [copyFailed, setCopyFailed] = useState(false);
  const detail = useInfiniteQuery({
    queryKey: ["native-history-detail", row.reference.key],
    queryFn: ({ pageParam }) => nativeHistoryApi.read(row.reference, pageParam),
    initialPageParam: 0,
    getNextPageParam: (p) => p.next,
    retry: false,
    gcTime: 0,
  });
  const first = detail.data?.pages[0];
  const changed = detail.data?.pages.some(
    (p) => p.revision !== first?.revision,
  );
  const agent = row.reference.agent;
  const other = agent === "codex" ? "claude" : "codex";
  const target = stores.find((s) => s.agent === other);
  const action = useMutation({
    mutationFn: async ({ to, open }: { to: HistoryAgent; open: boolean }) => {
      const scope = stores.find((s) => s.agent === to)?.scope;
      if (!scope || !first) throw "sessionHistory.changed";
      return nativeHistoryApi.act({
        reference: row.reference,
        target: to,
        revision: first.revision,
        targetScope: scope,
        open,
      });
    },
    onSuccess: (r, input) => {
      setConfirm(false);
      setCopyFailed(false);
      if (!input.open)
        void Promise.resolve()
          .then(() => navigator.clipboard.writeText(r.command))
          .catch(() => setCopyFailed(true));
    },
  });
  if (detail.isError)
    return (
      <p role="alert">
        {t(errorKey(detail.error))}{" "}
        <Button variant="ghost" onClick={() => void detail.refetch()}>
          {t("common.retry")}
        </Button>
      </p>
    );
  if (!first) return <p role="status">{t("common.loading")}</p>;
  const disabled = action.isPending || !!changed;
  return (
    <article className="space-y-3">
      <h2 className="break-words font-semibold">{row.title}</h2>
      <p className="break-all text-xs text-muted-foreground">
        {names[agent]} · {t("sessionHistory.local")} · {first.project}
      </p>
      <div className="flex flex-wrap gap-1.5">
        <Button
          size="sm"
          variant="outline"
          disabled={disabled}
          onClick={() => action.mutate({ to: agent, open: true })}
        >
          <Play size={14} />
          {t("sessionHistory.open")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={disabled}
          onClick={() => action.mutate({ to: agent, open: false })}
        >
          <Clipboard size={14} />
          {t("sessionHistory.copyCommand")}
        </Button>
        <Button
          size="sm"
          disabled={disabled || !first.complete || !target?.scope}
          onClick={() => {
            action.reset();
            setConfirm(true);
          }}
        >
          <ArrowLeftRight size={14} />
          {t("sessionHistory.switchAgent", { agent: names[other] })}
        </Button>
      </div>
      {(!first.complete || changed || !target?.scope) && (
        <p className="text-xs text-muted-foreground">
          {t(
            changed
              ? "sessionHistory.changed"
              : !first.complete
                ? "sessionHistory.incomplete"
                : "sessionHistory.unavailable",
          )}
        </p>
      )}
      {action.isError && !confirm && (
        <p role="alert">{t(errorKey(action.error))}</p>
      )}
      {action.data && (
        <div className="space-y-1 rounded bg-muted p-2">
          <p role="status">
            {t(
              action.variables?.open
                ? action.data.opened
                  ? "sessionHistory.opened"
                  : "sessionHistory.openFailed"
                : copyFailed
                  ? "sessionHistory.manual"
                  : "sessionHistory.copied",
            )}
          </p>
          <code className="block select-all break-all text-xs">
            {action.data.command}
          </code>
        </div>
      )}
      {detail.data?.pages
        .filter((p) => p.revision === first.revision)
        .flatMap((p) => p.messages)
        .map((m, i) => (
          <div
            key={i}
            className={
              m.role === "user"
                ? "rounded bg-primary/10 p-2.5"
                : "border-t border-border py-2.5"
            }
          >
            <p className="mb-1 text-xs font-medium text-muted-foreground">
              {t(
                m.role === "user"
                  ? "sessionHistory.user"
                  : "sessionHistory.assistant",
              )}
            </p>
            <p className="whitespace-pre-wrap break-words">{m.text}</p>
            {m.images > 0 && (
              <small>{t("sessionHistory.images", { count: m.images })}</small>
            )}
          </div>
        ))}
      {detail.hasNextPage && !changed && (
        <Button
          variant="ghost"
          disabled={detail.isFetching}
          onClick={() => void detail.fetchNextPage()}
        >
          {t("sessionHistory.more")}
        </Button>
      )}
      <ConfirmDialog
        isOpen={confirm}
        title={t("sessionHistory.switchAgent", { agent: names[other] })}
        message={t("sessionHistory.disclosure", {
          agent: names[other],
          home: target?.home,
        })}
        confirmText={t("sessionHistory.createCopy")}
        checkboxLabel={t("sessionHistory.openAfter")}
        pending={action.isPending}
        variant="info"
        errorMessage={action.isError ? t(errorKey(action.error)) : undefined}
        onCancel={() => setConfirm(false)}
        onConfirm={(open) => action.mutate({ to: other, open })}
      />
    </article>
  );
}
