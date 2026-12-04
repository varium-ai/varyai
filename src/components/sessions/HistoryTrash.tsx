import { useEffect, useState } from "react";
import {
  useMutation,
  useQueries,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import {
  gatewayTrashApi,
  type GatewayHistoryRef,
} from "@/lib/sessions/gatewayTrash";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { formatRelativeTime } from "./utils";
import {
  historyTrashApi,
  type HistoryAccess,
  type HistoryRef,
  type HistoryTrashEntry,
} from "@/lib/api/sessions";
import {
  agentName,
  basename,
  historyError,
  historyKey,
} from "./historyDisplay";

export function byAgent(refs: HistoryRef[]) {
  return Array.from(new Set(refs.map((r) => r.agent))).map((agent) => ({
    agent,
    refs: refs.filter((r) => r.agent === agent),
  }));
}
type BinEntry =
  | ({ kind: "native" } & HistoryTrashEntry)
  | { kind: "gateway"; reference: GatewayHistoryRef; deletedAt: number };

const DAY_MS = 86_400_000;
const RETENTION_MS = 7 * DAY_MS;

const nowAtSecond = () => Math.floor(Date.now() / 1000) * 1000;

function trashTimeLabel(movedAt: number, now: number, t: TFunction) {
  const remaining = RETENTION_MS - Math.max(0, now - movedAt);
  if (remaining <= 0) return t("sessionHistory.cleanup.expired");
  const days = Math.floor(remaining / DAY_MS);
  return t("sessionHistory.cleanup.movedAndRemaining", {
    ago: formatRelativeTime(movedAt, t, now),
    remaining: days
      ? t("sessionHistory.cleanup.daysLeft", { count: days })
      : t("sessionHistory.cleanup.lessThanDayLeft"),
  });
}
type Change =
  | { kind: "move"; refs: HistoryRef[]; gateway: GatewayHistoryRef[] }
  | { kind: "restore"; entry: BinEntry }
  | { kind: "clear" };
export function useHistoryTrash(stores: HistoryAccess[]) {
  const client = useQueryClient();
  const granted = stores.filter((s) => s.granted);
  const queries = useQueries({
    queries: granted.map((s) => ({
      queryKey: ["native-history-trash", s.agent, s.scope],
      queryFn: () => historyTrashApi.list(s.agent),
      retry: false,
      gcTime: 0,
    })),
  });
  const gateway = useQuery({
    queryKey: ["gateway-history-trash"],
    queryFn: gatewayTrashApi.list,
    retry: false,
    gcTime: 0,
  });
  const data = queries.flatMap((q) => (q.data && !q.isError ? [q.data] : []));
  const gatewayBin = gateway.isError ? undefined : gateway.data;
  const change = useMutation({
    mutationFn: async (op: Change) => {
      if (op.kind === "restore") {
        return op.entry.kind === "gateway"
          ? gatewayTrashApi.restore(op.entry.reference)
          : historyTrashApi.restore(op.entry.reference);
      }
      const jobs =
        op.kind === "move"
          ? byAgent(op.refs).map((g) => historyTrashApi.move(g.agent, g.refs))
          : granted
              .filter((_, i) => (queries[i].data?.expiredCount ?? 0) > 0)
              .map((s) => historyTrashApi.clearExpired(s.agent));
      if (op.kind === "move" && op.gateway.length)
        jobs.push(gatewayTrashApi.move(op.gateway));
      if (op.kind === "clear" && gatewayBin?.expiredCount)
        jobs.push(gatewayTrashApi.clearExpired());
      const results = await Promise.allSettled(jobs);
      for (const result of results)
        if (result.status === "rejected") throw result.reason;
    },
    onSettled: async (_result, _error, op) => {
      const native =
        op.kind === "clear" ||
        (op.kind === "move" ? op.refs.length > 0 : op.entry.kind === "native");
      const observation =
        op.kind === "clear" ||
        (op.kind === "move"
          ? op.gateway.length > 0
          : op.entry.kind === "gateway");
      const keys = [
        ...(native ? ["native-history-trash", "native-history"] : []),
        ...(observation
          ? ["gateway-history-trash", "history-route-observations"]
          : []),
      ];
      await Promise.all(
        keys.map((key) => client.invalidateQueries({ queryKey: [key] })),
      );
    },
  });
  const entries: BinEntry[] = [
    ...data.flatMap((x) =>
      x.entries.map((e) => ({ ...e, kind: "native" as const })),
    ),
    ...(gatewayBin?.entries ?? []).map(
      ({ agent, key, updated, deletedAt }) => ({
        kind: "gateway" as const,
        reference: { agent, key, updated },
        deletedAt,
      }),
    ),
  ];
  entries.sort((a, b) => b.deletedAt - a.deletedAt);
  const readError = queries.find((q) => q.isError)?.error ?? gateway.error;
  const pending = gateway.isPending || queries.some((q) => q.isPending);
  return {
    entries,
    hidden: new Set(
      queries.flatMap((q, i) =>
        (q.isError ? [] : (q.data?.hiddenMatchKeys ?? [])).map((key) =>
          historyKey({ agent: granted[i].agent, key }),
        ),
      ),
    ),
    expired: data.reduce(
      (n, d) => n + d.expiredCount,
      gatewayBin?.expiredCount ?? 0,
    ),
    count: readError || pending ? "…" : entries.length,
    error: readError ?? change.error,
    pending,
    change,
    refresh: () =>
      Promise.all(
        ["native-history-trash", "gateway-history-trash"].map((key) =>
          client.invalidateQueries({ queryKey: [key] }),
        ),
      ),
  };
}

export function HistoryTrashView({
  entries,
  expired,
  busy,
  loading,
  error,
  onBack,
  onRestore,
  onClear,
  onRetry,
}: {
  entries: BinEntry[];
  expired: number;
  busy: boolean;
  loading: boolean;
  error: unknown;
  onBack: () => void;
  onRestore: (entry: BinEntry) => void;
  onClear: () => void;
  onRetry: () => void;
}) {
  const { t, i18n } = useTranslation();
  const [now, setNow] = useState(nowAtSecond);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(nowAtSecond()), 60_000);
    return () => window.clearInterval(timer);
  }, []);
  return (
    <>
      <header className="history-toolbar">
        <h1>{t("sessionHistory.cleanup.binTitle")}</h1>
        <span className="history-count">
          {t("sessionHistory.cleanup.retention")}
        </span>
        <button className="history-control history-return" onClick={onBack}>
          {t("sessionHistory.cleanup.back")}
        </button>
      </header>
      <section className="history-trash-view">
        <div className="history-trash-head">
          <div>
            <h2>{t("sessionHistory.cleanup.recent")}</h2>
            <p>{t("sessionHistory.cleanup.restoreHint")}</p>
          </div>
          <button
            className="history-control"
            disabled={busy || !expired}
            onClick={onClear}
          >
            {t("sessionHistory.cleanup.clearExpired")}
          </button>
        </div>
        {error ? (
          <div role="alert">
            {t(historyError(error))}{" "}
            <button className="history-control" onClick={onRetry}>
              {t("common.retry")}
            </button>
          </div>
        ) : null}
        <ul>
          {entries.map((e) => (
            <li key={e.kind + "/" + historyKey(e.reference)}>
              <div>
                <small className="history-trash-meta">
                  <span
                    className={
                      e.kind === "gateway"
                        ? "history-trash-label-gateway"
                        : "history-trash-label-project"
                    }
                  >
                    {e.kind === "gateway"
                      ? t("sessionHistory.gateway")
                      : e.project
                        ? t("sessionHistory.cleanup.projectLabel", {
                            name: basename(e.project),
                          })
                        : t("sessionHistory.unfiled")}
                  </span>
                  <span className="history-trash-label-agent">
                    {agentName(t, e.reference.agent)}
                  </span>
                  <time
                    dateTime={new Date(e.deletedAt * 1000).toISOString()}
                    title={new Date(e.deletedAt * 1000).toLocaleString(
                      i18n.language,
                    )}
                  >
                    {trashTimeLabel(e.deletedAt * 1000, now, t)}
                  </time>
                </small>
                <h3>
                  {e.kind === "gateway"
                    ? t("sessionHistory.cleanup.gatewayRecord", {
                        agent: agentName(t, e.reference.agent),
                        date: new Date(e.reference.updated).toLocaleString(
                          i18n.language,
                        ),
                      })
                    : (e.title ?? t("sessionHistory.untitled"))}
                </h3>
              </div>
              <button
                className="history-control"
                disabled={busy || now >= e.deletedAt * 1000 + RETENTION_MS}
                onClick={() => onRestore(e)}
              >
                {t(
                  e.kind === "gateway"
                    ? "sessionHistory.cleanup.restoreGateway"
                    : "sessionHistory.cleanup.restore",
                )}
              </button>
            </li>
          ))}
        </ul>
        {!entries.length && !error && (
          <p role="status">
            {t(loading ? "common.loading" : "sessionHistory.cleanup.empty")}
          </p>
        )}
        <p className="history-notice">
          {t("sessionHistory.cleanup.indexOnly")}
        </p>
      </section>
    </>
  );
}
