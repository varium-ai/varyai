import { useMutation, useQueries, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  historyTrashApi,
  type HistoryAccess,
  type HistoryRef,
  type HistoryTrashEntry,
} from "@/lib/api/sessions";
import { agentNames, basename, historyError } from "./historyDisplay";

export function byAgent(refs: HistoryRef[]) {
  return (["codex", "claude"] as const)
    .map((agent) => ({ agent, refs: refs.filter((r) => r.agent === agent) }))
    .filter((group) => group.refs.length);
}
type Change =
  | { kind: "move"; refs: HistoryRef[] }
  | { kind: "restore"; ref: HistoryRef }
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
  const data = queries.flatMap((q) => (q.data && !q.isError ? [q.data] : []));
  const change = useMutation({
    mutationFn: async (op: Change) => {
      if (op.kind === "restore") return historyTrashApi.restore(op.ref);
      const jobs =
        op.kind === "move"
          ? byAgent(op.refs).map((g) => historyTrashApi.move(g.agent, g.refs))
          : granted
              .filter((_, i) => (queries[i].data?.expiredCount ?? 0) > 0)
              .map((s) => historyTrashApi.clearExpired(s.agent));
      const results = await Promise.allSettled(jobs);
      for (const result of results)
        if (result.status === "rejected") throw result.reason;
    },
    onSettled: async () => {
      await client.invalidateQueries({ queryKey: ["native-history-trash"] });
      await client.invalidateQueries({ queryKey: ["native-history"] });
    },
  });
  const entries = data
    .flatMap((x) => x.entries)
    .sort((a, b) => b.deletedAt - a.deletedAt);
  return {
    entries,
    hidden: new Set(data.flatMap((d) => d.hiddenMatchKeys)),
    expired: data.reduce((n, d) => n + d.expiredCount, 0),
    error: queries.find((q) => q.isError)?.error ?? change.error,
    pending: queries.some((q) => q.isPending),
    change,
    refresh: () =>
      client.invalidateQueries({ queryKey: ["native-history-trash"] }),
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
  entries: HistoryTrashEntry[];
  expired: number;
  busy: boolean;
  loading: boolean;
  error: unknown;
  onBack: () => void;
  onRestore: (ref: HistoryRef) => void;
  onClear: () => void;
  onRetry: () => void;
}) {
  const { t, i18n } = useTranslation();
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
            <li key={e.reference.key}>
              <div>
                <small>
                  {e.project
                    ? basename(e.project)
                    : t("sessionHistory.unfiled")}{" "}
                  · {agentNames[e.reference.agent]} ·{" "}
                  {new Date(e.deletedAt * 1000).toLocaleDateString(
                    i18n.language,
                  )}
                </small>
                <h3>{e.title ?? t("sessionHistory.untitled")}</h3>
              </div>
              <button
                className="history-control"
                disabled={busy}
                onClick={() => onRestore(e.reference)}
              >
                {t("sessionHistory.cleanup.restore")}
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
