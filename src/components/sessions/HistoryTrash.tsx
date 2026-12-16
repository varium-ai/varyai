import { useEffect, useId, useRef, useState } from "react";
import {
  useMutation,
  useMutationState,
  useQueries,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import {
  gatewayTrashApi,
  type GatewayHistoryRef,
} from "@/lib/sessions/gatewayTrash";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { cleanupLabel } from "./historyCleanup";
import { formatRelativeTime } from "./utils";
import {
  historyTrashApi,
  nativeHistoryApi,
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

type Change =
  | { kind: "move"; refs: HistoryRef[]; gateway: GatewayHistoryRef[] }
  | { kind: "restore"; entry: BinEntry }
  | { kind: "purge"; entries: BinEntry[] };

function trashEntryKey(entry: BinEntry) {
  return JSON.stringify([
    entry.kind,
    entry.reference.agent,
    entry.reference.key,
    entry.kind === "gateway" ? entry.reference.updated : null,
  ]);
}

export function useHistoryTrash(stores: HistoryAccess[]) {
  const client = useQueryClient();
  const { t } = useTranslation();
  const mutationKey = ["history-trash-change", useId()];
  const [entryErrors, setEntryErrors] = useState(new Map<string, unknown>());
  const pendingChanges = useMutationState({
    filters: { mutationKey, exact: true, status: "pending" },
    select: (mutation) => mutation.state.variables as Change,
  });
  const busyEntries = new Set(
    pendingChanges.flatMap((op) =>
      op.kind === "move"
        ? []
        : (op.kind === "restore" ? [op.entry] : op.entries).map(trashEntryKey),
    ),
  );
  const granted = stores.filter((s) => s.granted);
  const scope = JSON.stringify(granted.map((s) => [s.agent, s.scope]));
  const currentScope = useRef(scope);
  currentScope.current = scope;
  const [removed, setRemoved] = useState<{ scope: string; keys: Set<string> }>({
    scope,
    keys: new Set(),
  });
  const removeSuccessful = (refs: HistoryRef[]) => {
    if (currentScope.current !== scope) return;
    setRemoved((previous) => ({
      scope,
      keys: new Set([
        ...(previous.scope === scope ? previous.keys : []),
        ...refs.map(historyKey),
      ]),
    }));
    for (const ref of refs) {
      const storeScope = granted.find(
        (store) => store.agent === ref.agent,
      )?.scope;
      void client.cancelQueries({
        predicate: (query) =>
          query.queryKey[0] === "native-history-detail" &&
          query.queryKey[1] === ref.agent &&
          query.queryKey[2] === storeScope &&
          query.queryKey[3] === ref.key,
      });
    }
  };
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
    mutationKey,
    mutationFn: async (op: Change) => {
      if (op.kind === "restore") {
        if (op.entry.kind === "gateway")
          return gatewayTrashApi.restore(op.entry.reference);
        await historyTrashApi.restore(op.entry.reference);
        const restored = historyKey(
          op.entry.nativeReference ?? op.entry.reference,
        );
        setRemoved((previous) => {
          if (currentScope.current !== scope || previous.scope !== scope)
            return previous;
          const keys = new Set(previous.keys);
          keys.delete(restored);
          return { scope, keys };
        });
        return;
      }
      const jobs =
        op.kind === "move"
          ? byAgent(op.refs).map(async (g) => {
              await historyTrashApi.move(g.agent, g.refs);
              removeSuccessful(g.refs);
            })
          : op.entries.map(async (entry) => {
              if (entry.kind === "gateway")
                return gatewayTrashApi.purge(entry.reference);
              const { agent, key } = entry.reference;
              if (entry.workbuddyToken) {
                await historyTrashApi.purge(
                  entry.reference,
                  entry.workbuddyToken,
                );
              } else {
                await historyTrashApi.purge(entry.reference);
              }
              const store = granted.find((s) => s.agent === agent);
              if (store) {
                client.setQueryData<
                  Awaited<ReturnType<typeof historyTrashApi.list>>
                >(
                  ["native-history-trash", agent, store.scope],
                  (bin) =>
                    bin && {
                      ...bin,
                      entries: bin.entries.filter(
                        (item) => item.reference.key !== key,
                      ),
                    },
                );
              }
              if (
                entry.cleanupEffect === "nativeRecycle" ||
                entry.cleanupEffect === "workbuddyDeferred" ||
                entry.cleanupEffect === "nativeArchive"
              ) {
                if (entry.nativeReference)
                  removeSuccessful([entry.nativeReference]);
                toast.info(
                  t("sessionHistory.cleanup.sessionDeleted", {
                    agent: agentName(t, agent),
                  }),
                  {
                    id: "history-purge-" + agent,
                    duration: 10000,
                  },
                );
              }
            });
      if (op.kind === "move" && op.gateway.length) {
        jobs.push(
          gatewayTrashApi.move(op.gateway).then(() => {
            const moved = new Map(
              op.gateway.map((ref) => [historyKey(ref), ref.updated]),
            );
            client.setQueryData<
              Awaited<ReturnType<typeof nativeHistoryApi.observations>>
            >(["history-route-observations"], (rows) =>
              rows?.filter((row) => moved.get(historyKey(row)) !== row.updated),
            );
          }),
        );
      }
      const results = await Promise.allSettled(jobs);
      for (const result of results)
        if (result.status === "rejected") throw result.reason;
    },
    onMutate: (op) => {
      if (op.kind === "move") return;
      setEntryErrors((previous) => {
        const next = new Map(previous);
        for (const entry of op.kind === "restore" ? [op.entry] : op.entries)
          next.delete(trashEntryKey(entry));
        return next;
      });
    },
    onError: (error, op) => {
      if (op.kind === "move") return;
      setEntryErrors((previous) => {
        const next = new Map(previous);
        for (const entry of op.kind === "restore" ? [op.entry] : op.entries)
          next.set(trashEntryKey(entry), error);
        return next;
      });
    },
    onSettled: (_result, error, op) => {
      const agents = op.kind === "move" ? byAgent(op.refs) : [];
      const native =
        op.kind === "purge" ||
        (op.kind === "restore" && op.entry.kind === "native");
      const observation =
        op.kind === "purge" ||
        (op.kind === "move"
          ? op.gateway.length > 0
          : op.entry.kind === "gateway");
      const keys = [
        ...agents.flatMap(({ agent }) => [
          ["native-history-trash", agent],
          ["native-history", agent],
        ]),
        ...(native ? [["native-history-trash"], ["native-history"]] : []),
        ...(observation
          ? [["gateway-history-trash"], ["history-route-observations"]]
          : []),
      ];
      const refresh = Promise.all(
        keys.map((queryKey) => client.invalidateQueries({ queryKey })),
      );
      // A confirmed move already removed the rows. Only retries need reconciled selections.
      if (op.kind === "move" && !error) {
        void refresh.catch(() => undefined);
        return;
      }
      return refresh;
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
  const changeError = entries
    .map((entry) => entryErrors.get(trashEntryKey(entry)))
    .find(Boolean);
  const readError = queries.find((q) => q.isError)?.error ?? gateway.error;
  const pending = gateway.isPending || queries.some((q) => q.isPending);
  return {
    entries,
    removed: removed.scope === scope ? removed.keys : new Set<string>(),
    hidden: new Map(
      queries.flatMap((q, i) =>
        (q.isError ? [] : (q.data?.hiddenMatchKeys ?? [])).map(
          (key) =>
            [
              historyKey({ agent: granted[i].agent, key }),
              q.data?.hiddenThrough?.[key] ?? Infinity,
            ] as const,
        ),
      ),
    ),
    count: readError || pending ? "…" : entries.length,
    error:
      readError ??
      changeError ??
      (change.variables?.kind === "move" ? change.error : null),
    pending,
    busy: pendingChanges.length > 0,
    moving: pendingChanges.some((op) => op.kind === "move"),
    isEntryBusy: (entry: BinEntry) => busyEntries.has(trashEntryKey(entry)),
    change,
    refresh: () => {
      change.reset();
      setEntryErrors(new Map());
      return Promise.all(
        ["native-history-trash", "gateway-history-trash"].map((key) =>
          client.invalidateQueries({ queryKey: [key] }),
        ),
      );
    },
  };
}

export function HistoryTrashView({
  entries,
  busy,
  isEntryBusy = () => false,
  loading,
  error,
  onBack,
  onRestore,
  onPurge,
  onRetry,
}: {
  entries: BinEntry[];
  busy: boolean;
  isEntryBusy?: (entry: BinEntry) => boolean;
  loading: boolean;
  error: unknown;
  onBack: () => void;
  onRestore: (entry: BinEntry) => void;
  onPurge: (entries: BinEntry[]) => void;
  onRetry: () => void;
}) {
  const { t, i18n } = useTranslation();
  const [now, setNow] = useState(Date.now);
  const [selection, setSelection] = useState<BinEntry[]>([]);
  const varyOnly = selection.filter(
    (e) =>
      e.kind === "native" && (e.cleanupEffect ?? "varyOnly") === "varyOnly",
  ).length;
  const gatewayOnly = selection.filter((e) => e.kind === "gateway").length;
  const nativePurgeCount = selection.length - varyOnly - gatewayOnly;
  const purgeLabel = t(
    nativePurgeCount === 0
      ? "sessionHistory.cleanup.clearVary"
      : "sessionHistory.cleanup.purge",
  );
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 60_000);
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
            disabled={
              busy ||
              loading ||
              !!error ||
              !entries.some(
                (entry) =>
                  entry.kind === "gateway" ||
                  entry.cleanupEffect !== "unsupported",
              )
            }
            onClick={() =>
              setSelection(
                entries.filter(
                  (entry) =>
                    entry.kind === "gateway" ||
                    entry.cleanupEffect !== "unsupported",
                ),
              )
            }
          >
            {t("sessionHistory.cleanup.emptyBin")}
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
            <li key={trashEntryKey(e)} aria-busy={isEntryBusy(e) || undefined}>
              <div className="history-trash-content">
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
                    {formatRelativeTime(e.deletedAt * 1000, t, now)}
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
                <p>
                  {t(
                    e.kind === "gateway"
                      ? "sessionHistory.cleanup.gatewayOnly"
                      : (e.cleanupEffect ?? "varyOnly") === "varyOnly"
                        ? "sessionHistory.cleanup.nativeRetained"
                        : cleanupLabel(e.cleanupEffect ?? "varyOnly"),
                  )}
                </p>
              </div>
              <div className="history-trash-actions">
                <button
                  className="history-control"
                  disabled={isEntryBusy(e)}
                  onClick={() => onRestore(e)}
                >
                  {t(
                    e.kind === "gateway"
                      ? "sessionHistory.cleanup.restoreGateway"
                      : "sessionHistory.cleanup.restore",
                  )}
                </button>
                <button
                  className="history-control history-trash-danger"
                  title={
                    e.kind === "native" && e.cleanupEffect === "unsupported"
                      ? t(
                          e.reference.agent === "qoder"
                            ? "sessionHistory.qoderLegacyTrash"
                            : "sessionHistory.workbuddyLegacyTrash",
                        )
                      : undefined
                  }
                  disabled={
                    isEntryBusy(e) ||
                    (e.kind === "native" && e.cleanupEffect === "unsupported")
                  }
                  onClick={() => setSelection([e])}
                >
                  {t(
                    e.kind === "gateway" ||
                      (e.cleanupEffect ?? "varyOnly") === "varyOnly"
                      ? "sessionHistory.cleanup.clearVary"
                      : "sessionHistory.cleanup.purge",
                  )}
                </button>
              </div>
            </li>
          ))}
        </ul>
        {!entries.length && !error && (
          <p role="status">
            {t(loading ? "common.loading" : "sessionHistory.cleanup.empty")}
          </p>
        )}
        <ConfirmDialog
          isOpen={selection.length > 0}
          title={purgeLabel}
          message={[
            t(
              nativePurgeCount > 0
                ? "sessionHistory.cleanup.purgeConfirm"
                : "sessionHistory.cleanup.clearVaryConfirm",
              { count: nativePurgeCount || selection.length },
            ),
            nativePurgeCount > 0
              ? t("sessionHistory.cleanup.newSessionHint")
              : "",
            varyOnly
              ? t("sessionHistory.cleanup.varyOnlyPurge", { count: varyOnly })
              : "",
            gatewayOnly
              ? t("sessionHistory.cleanup.gatewaySelection", {
                  count: gatewayOnly,
                })
              : "",
          ]
            .filter(Boolean)
            .join(" ")}
          confirmText={purgeLabel}
          onCancel={() => setSelection([])}
          onConfirm={() => {
            onPurge(selection);
            setSelection([]);
          }}
        />
      </section>
    </>
  );
}
