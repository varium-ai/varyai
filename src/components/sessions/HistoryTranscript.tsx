import { HistoryMarkdown } from "./HistoryMarkdown";
import { HistoryHighlight } from "./HistoryHighlight";
import { copyPendingText, copyText } from "@/lib/clipboard";
import { HistorySource } from "./HistorySource";
import { HistoryExport } from "./HistoryExport";
import { useEffect, useRef, useState } from "react";
import { useMutation, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ChevronDown, Ellipsis } from "lucide-react";
import {
  HistoryResumePopover,
  type ResumeAction,
} from "./HistoryResumePopover";
import {
  DropdownMenu,
  DropdownMenuTrigger,
  DropdownMenuContent,
  DropdownMenuItem,
} from "@/components/ui/dropdown-menu";
import {
  nativeHistoryApi,
  canContinueHistory,
  type HistoryAccess,
  type HistoryTargetAgent,
  type HistoryDetail,
  type HistoryRow,
  type HistoryRoute,
} from "@/lib/api/sessions";
import {
  agentName,
  basename,
  historyError,
  historyTitle,
} from "./historyDisplay";

type Message = HistoryDetail["messages"][number];
function Text({ text, term }: { text: string; term?: string }) {
  return (
    <>
      {text.split(/(```[^\n]*\n[\s\S]*?(?:\n```|$))/g).map((part, i) =>
        part.startsWith("```") ? (
          <pre key={i}>
            <code>
              <HistoryHighlight
                text={part.replace(/^```[^\n]*\n|\n```$/g, "")}
                term={term}
              />
            </code>
          </pre>
        ) : (
          part && (
            <p key={i}>
              <HistoryHighlight text={part} term={term} />
            </p>
          )
        ),
      )}
    </>
  );
}
function timeline(messages: Message[]) {
  const turns: Message[][] = [];
  let hasUser = false;
  for (const m of messages) {
    if (!turns.length || (hasUser && m.role === "user")) turns.push([]);
    if (m.role === "user") hasUser = true;
    turns[turns.length - 1].push(m);
  }
  return turns;
}
function isTool(m: Message) {
  return (
    m.role === "assistant" &&
    /^\[Historical tool (call|result|error): [^\n]*\]\n/.test(m.text)
  );
}
function Turn({
  messages,
  index,
  markdown,
  model,
  term,
}: {
  messages: Message[];
  index: number;
  markdown: boolean;
  model: string;
  term?: string;
}) {
  const { t } = useTranslation();
  const groups: Message[][] = [];
  for (const m of messages) {
    const last = groups.at(-1);
    if (isTool(m) && last && isTool(last[0])) last.push(m);
    else groups.push([m]);
  }
  return (
    <>
      {groups.map((g, i) => {
        const m = g[0];
        return isTool(m) ? (
          <details className="history-steps" key={i}>
            <summary>
              <ChevronDown size={14} />
              {t("sessionHistory.toolRecords", { count: g.length })}
            </summary>
            {g.map((v, n) => (
              <pre key={n}>
                <HistoryHighlight text={v.text} term={term} />
              </pre>
            ))}
          </details>
        ) : (
          <div
            key={i}
            className={`history-message ${m.role === "user" ? "history-user" : "history-answer"}`}
          >
            <small>
              {m.role === "user"
                ? t("sessionHistory.userTurn", { turn: index + 1 })
                : model}
            </small>
            {markdown && m.role === "assistant" ? (
              <HistoryMarkdown text={m.text} term={term} />
            ) : (
              <Text text={m.text} term={term} />
            )}
            {m.images > 0 && (
              <small>{t("sessionHistory.images", { count: m.images })}</small>
            )}
          </div>
        );
      })}
    </>
  );
}

interface TranscriptProps {
  term?: string;
  onTrash: () => void;
  onRefresh: () => void;
  trashBusy: boolean;
  row: HistoryRow;
  route?: HistoryRoute;
}

export function HistoryTranscript({
  stores,
  ...props
}: TranscriptProps & { stores: HistoryAccess[] }) {
  const { t } = useTranslation();
  const store = stores.find(
    (s) => s.agent === props.row.reference.agent && s.granted,
  );
  if (!store)
    return (
      <p className="history-notice" role="status">
        {t("sessionHistory.denied")}
      </p>
    );
  return (
    <GrantedTranscript
      key={JSON.stringify([store.agent, store.scope, props.row.reference.key])}
      {...props}
      store={store}
    />
  );
}

function GrantedTranscript({
  row,
  term,
  store,
  route,
  onTrash,
  onRefresh,
  trashBusy,
}: TranscriptProps & { store: HistoryAccess }) {
  const { t } = useTranslation();
  const [inspect, setInspect] = useState(false);
  const [selectedTerminal, setTerminal] = useState<string>();
  const [selectedTarget, setTarget] = useState<HistoryTargetAgent>();
  const [expanded, setExpanded] = useState(false);
  const article = useRef<HTMLElement>(null);
  const located = useRef<string | undefined>(undefined);
  const convertedCopy = useMutation({
    mutationFn: ({ write }: { write: Promise<void>; to: HistoryTargetAgent }) =>
      write,
    onSuccess: (_, { to }) => {
      toast.success(
        t("sessionHistory.convertedCommandCopied", { agent: agentName(t, to) }),
        { duration: 6000, closeButton: true },
      );
    },
  });
  const copyFailed = convertedCopy.isError;
  const detail = useInfiniteQuery({
    queryKey: [
      "native-history-detail",
      store.agent,
      store.scope,
      row.reference.key,
    ],
    queryFn: ({ pageParam }) => nativeHistoryApi.read(row.reference, pageParam),
    initialPageParam: 0,
    getNextPageParam: (p) => p.next,
    retry: false,
    gcTime: 0,
  });
  const account = useMutation({
    mutationFn: () => nativeHistoryApi.readDoubaoAccount(row.reference),
    onError: (e) => toast.error(t(historyError(e))),
    gcTime: 0,
  });
  const first = detail.data?.pages[0],
    changed = detail.data?.pages.some((p) => p.revision !== first?.revision);
  const { fetchNextPage, hasNextPage, isFetching, isError } = detail;
  const query = term?.trim().toLowerCase();
  useEffect(() => {
    if (!query) {
      located.current = undefined;
      return;
    }
    if (located.current === query) return;
    located.current = undefined;
    const hit =
      article.current?.querySelector<HTMLElement>(
        ".history-message mark, .history-steps mark",
      ) ?? article.current?.querySelector<HTMLElement>("h2 mark");
    if (hit) {
      const disclosure = hit.closest("details");
      if (disclosure) disclosure.open = true;
      hit.scrollIntoView?.({ block: "center" });
      located.current = query;
    }
  }, [query, detail.data, account.data]);
  const needsSearchPage =
    !!query &&
    !!first &&
    !account.data &&
    !changed &&
    !isError &&
    hasNextPage &&
    ![historyTitle(t, row), row.project ?? ""].some((text) =>
      text.toLowerCase().includes(query),
    ) &&
    !detail.data?.pages.some((page) =>
      page.messages.some((message) =>
        message.text.toLowerCase().includes(query),
      ),
    );
  useEffect(() => {
    if (needsSearchPage && !isFetching) void fetchNextPage();
  }, [needsSearchPage, isFetching, fetchNextPage]);
  const staleSelection = !!changed && !first?.continuationRevision;
  const continuationRevision = first?.continuationRevision ?? first?.revision;
  const agent = row.reference.agent;
  const launchable = canContinueHistory(agent);
  const legacyNative = agent === "codex" || agent === "claude";
  const targets = (first?.targets ?? []).filter(
    (entry) => entry.agent !== agent && canContinueHistory(entry.agent),
  );
  const target =
    targets.find((entry) => entry.agent === selectedTarget) ?? targets[0];
  const sourceScope =
    first?.originalScope ?? (legacyNative ? store.scope : undefined);
  const desktopAvailable =
    agent === "codex" && !!first?.desktopAvailable && !!sourceScope;
  const preview = useQuery({
    queryKey: [
      "native-history-command",
      agent,
      row.reference.key,
      continuationRevision,
      sourceScope,
    ],
    queryFn: () =>
      nativeHistoryApi.resumeCommand(
        row.reference,
        continuationRevision!,
        sourceScope!,
      ),
    enabled:
      launchable &&
      inspect &&
      !!first?.commandPreview &&
      !!sourceScope &&
      !staleSelection,
    retry: false,
    staleTime: Infinity,
    gcTime: 0,
  });
  const terminal =
    selectedTerminal && first?.terminals.includes(selectedTerminal)
      ? selectedTerminal
      : first?.terminals[0];
  const copy = useMutation({
    mutationFn: async () => {
      const { data: command } = await preview.refetch({
        throwOnError: true,
        cancelRefetch: false,
      });
      if (!command) throw "sessionHistory.originalCommandUnavailable";
      try {
        await copyText(command);
      } catch {
        throw "sessionHistory.copyCommandFailed";
      }
    },
  });
  const { isSuccess: copied, reset: resetCopy, submittedAt } = copy;
  useEffect(() => {
    if (!copied) return;
    const timeout = window.setTimeout(resetCopy, 3000);
    return () => window.clearTimeout(timeout);
  }, [copied, submittedAt, resetCopy]);
  const action = useMutation({
    mutationFn: async ({
      to,
      open,
      launcher,
      desktop,
      allowPartial,
    }: {
      to: HistoryTargetAgent;
      open: boolean;
      launcher?: string;
      desktop?: boolean;
      allowPartial?: boolean;
    }) => {
      const scope =
        to === agent ? sourceScope : targets.find((s) => s.agent === to)?.scope;
      if (!launchable || !scope || !first || staleSelection)
        throw "sessionHistory.changed";
      return nativeHistoryApi.act({
        reference: row.reference,
        target: to,
        revision: continuationRevision ?? first.revision,
        targetScope: scope,
        open,
        ...(allowPartial ? { allowPartial: true } : {}),
        ...(launcher ? { terminal: launcher } : {}),
        ...(desktop ? { desktop: true } : {}),
      });
    },
    onError: (error, input) => {
      toast.error(t(historyError(error)));
      if (input.desktop) void detail.refetch();
    },
    onSuccess: (r, input) => {
      if (input.open && !r.opened) {
        void detail.refetch();
        return;
      }
      if (input.to === agent) {
        toast.success(
          t(
            input.open
              ? input.desktop
                ? "sessionHistory.desktopOpened"
                : "sessionHistory.opened"
              : "sessionHistory.copied",
          ),
        );
      } else if (input.open) {
        toast.success(
          t("sessionHistory.convertedOpened", {
            agent: agentName(t, input.to),
          }),
        );
      }
    },
  });
  if (detail.isError)
    return (
      <p className="history-notice" role="alert">
        {t(historyError(detail.error))}{" "}
        <button
          className="history-control"
          onClick={() => void detail.refetch()}
        >
          {t("common.retry")}
        </button>
      </p>
    );
  if (!first)
    return (
      <p className="history-notice" role="status">
        {t("common.loading")}
      </p>
    );
  const disabled =
    action.isPending || convertedCopy.isPending || staleSelection;
  const messages =
    account.data ??
    detail.data?.pages
      .filter((p) => p.revision === first.revision)
      .flatMap((p) => p.messages) ??
    [];
  const turns = timeline(messages);
  const visibleCount = messages.filter((m) => m.role === "user").length;
  const confirmedCount = account.data ? visibleCount : first.turnCount;
  const uncertain =
    first.turnCount === null || detail.hasNextPage || !first.complete;
  const offset = expanded || query ? 0 : Math.max(0, turns.length - 1);
  const receipt = action.data;
  const receiptInput = action.variables;
  const openFailed = receiptInput?.open && receipt?.opened === false;
  const command =
    preview.data ||
    (action.variables?.to === agent && receipt?.command) ||
    (preview.isError
      ? t(historyError(preview.error))
      : (first.commandPreview ??
        t(
          first.project
            ? "sessionHistory.originalCommandUnavailable"
            : "sessionHistory.projectMissing",
        )));
  const canResume = !!first.commandPreview && !!sourceScope && !preview.isError;
  const unavailable =
    first.handoffUnavailable ??
    (!first.project
      ? "sessionHistory.projectMissing"
      : !target
        ? "sessionHistory.noTargets"
        : undefined);
  const popover = {
    agent: agentName(t, agent),
    other: target ? agentName(t, target.agent) : "",
    targetHome: target?.home,
    confirmationKey: [
      row.reference.key,
      continuationRevision,
      target?.agent,
      target?.scope,
    ].join("/"),
    targetCliAvailable: target?.cliAvailable ?? false,
    targetPicker: targets.length > 1 && (
      <select
        aria-label={t("sessionHistory.targetAgent")}
        value={target?.agent}
        onChange={(event) =>
          setTarget(
            targets.find((entry) => entry.agent === event.target.value)?.agent,
          )
        }
      >
        {targets.map((entry) => (
          <option key={entry.agent} value={entry.agent}>
            {agentName(t, entry.agent)}
          </option>
        ))}
      </select>
    ),
    project: first.project,
    command,
    terminals: first.terminals,
    terminal: terminal ?? "",
    desktopAvailable,
    disabled,
    canResume,
    copied,
    copyPending: copy.isPending,
    copyError: copy.isError ? t(historyError(copy.error)) : undefined,
    switchUnavailable: unavailable ? t(unavailable) : undefined,
    partial: !first.complete,
    onTerminalChange: setTerminal,
    onAction: (method: ResumeAction) => {
      if (method === "copy") {
        if (canResume && !disabled && !copy.isPending) copy.mutate();
        return;
      }
      const handoff = method === "handoffCopy" || method === "handoffTerminal";
      const openTerminal =
        method === "terminal" || method === "handoffTerminal";
      if (disabled || !launchable || (handoff && !target)) return;
      const input = {
        to: handoff && target ? target.agent : agent,
        allowPartial: handoff && !first.complete,
        open: openTerminal || method === "original",
        launcher: openTerminal ? terminal : undefined,
        desktop: method === "original" && desktopAvailable,
      };
      if (method === "handoffCopy") {
        const created = action.mutateAsync(input);
        const write = copyPendingText(
          created.then((receipt) => receipt.command),
        );
        // A saved copy can still be resumed from its receipt if the clipboard fails.
        return convertedCopy
          .mutateAsync({ write, to: input.to })
          .catch(() => created);
      }
      convertedCopy.reset();
      if (method === "handoffTerminal") return action.mutateAsync(input);
      action.mutate(input);
    },
    onInspect: () => {
      setInspect(true);
      if (preview.isError) void preview.refetch();
    },
  };
  return (
    <article ref={article} className="history-article">
      <div className="history-detail-title">
        <div>
          <h2>
            <HistoryHighlight text={historyTitle(t, row)} term={term} />
          </h2>
          <p>
            {agentName(t, agent)}
            {first.project && ` · ${basename(first.project)}`}
            {(turns.length > 0 || confirmedCount != null) && (
              <>
                {" "}
                ·{" "}
                {t("sessionHistory.turnCount", {
                  count: confirmedCount ?? visibleCount,
                  number:
                    confirmedCount ??
                    (uncertain ? `${visibleCount}+` : visibleCount),
                })}
              </>
            )}
          </p>
        </div>
        <div className="history-detail-actions">
          {launchable && (
            <>
              {(agent !== "claude" ||
                turns.length > 0 ||
                detail.hasNextPage) && <HistoryResumePopover {...popover} />}
              <HistoryExport
                row={row}
                revision={first.revision}
                disabled={!!changed}
              />
            </>
          )}
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <button
                className="history-control"
                aria-label={t("sessionHistory.cleanup.more")}
              >
                <Ellipsis size={15} />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onSelect={onRefresh}>
                {t("sessionHistory.refresh")}
              </DropdownMenuItem>
              {row.trashable !== false && (
                <DropdownMenuItem
                  disabled={disabled || !!changed || trashBusy}
                  onSelect={onTrash}
                >
                  {t("sessionHistory.cleanup.moveOne")}
                </DropdownMenuItem>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>
      {receipt &&
        receiptInput &&
        !convertedCopy.isPending &&
        (copyFailed || openFailed) && (
          <div
            role="status"
            className="history-notice"
            data-tone={openFailed ? "error" : "warning"}
          >
            {t(
              copyFailed
                ? "sessionHistory.manual"
                : "sessionHistory.openFailed",
            )}
            {copyFailed && (
              <button
                className="history-control"
                onClick={() =>
                  convertedCopy.mutate({
                    write: copyPendingText(Promise.resolve(receipt.command)),
                    to: receiptInput.to,
                  })
                }
              >
                {t("sessionHistory.copyCommand")}
              </button>
            )}
            <pre>{receipt.command}</pre>
          </div>
        )}
      <HistorySource row={row} route={route} project={first.project} />
      {agent === "doubaowork" && /^\d{1,32}$/.test(row.nativeId) && (
        <div className="history-detail-actions">
          <button
            className="history-control"
            disabled={account.isPending}
            onClick={() => account.mutate()}
          >
            {t(
              account.isPending
                ? "common.loading"
                : account.data
                  ? "sessionHistory.doubaoRefreshAccount"
                  : "sessionHistory.doubaoReadAccount",
            )}
          </button>
          <button
            className="history-control"
            onClick={() => {
              void copyText(`doubao --resume ${row.nativeId}`).then(
                () => toast.success(t("sessionHistory.doubaoResumeCopied")),
                () => toast.error(t("sessionHistory.copyCommandFailed")),
              );
            }}
          >
            {t("sessionHistory.doubaoCopyResume")}
          </button>
        </div>
      )}
      {((!account.data && !first.complete && turns.length > 0) ||
        (!account.data && agent === "doubaowork") ||
        changed) && (
        <p className="history-notice" data-tone="warning">
          {t(
            changed
              ? staleSelection
                ? "sessionHistory.changed"
                : "sessionHistory.newerMessages"
              : agent === "doubaowork"
                ? turns.length
                  ? "sessionHistory.doubaoTaskHistory"
                  : "sessionHistory.doubaoNoLocalTranscript"
                : "sessionHistory.partialTranscript",
          )}
        </p>
      )}
      {!turns.length && !detail.hasNextPage && (
        <p className="history-notice">
          {t("sessionHistory.noReadableMessages")}
        </p>
      )}
      {turns.length > 1 && !query && (
        <button
          className="history-more"
          aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)}
        >
          {expanded
            ? t("sessionHistory.hideEarlier")
            : t("sessionHistory.earlier", { count: turns.length - 1 })}
        </button>
      )}
      {turns.slice(offset).map((msgs, i) => (
        <Turn
          markdown={agent === "doubaowork"}
          key={i + offset}
          messages={msgs}
          term={term}
          index={i + offset}
          model={agentName(t, agent)}
        />
      ))}
      {!account.data && detail.hasNextPage && !changed && (
        <button
          className="history-more"
          disabled={detail.isFetching}
          onClick={() => {
            setExpanded(true);
            void detail.fetchNextPage();
          }}
        >
          {t(
            detail.isFetchingNextPage
              ? "common.loading"
              : "sessionHistory.more",
          )}
        </button>
      )}
    </article>
  );
}
