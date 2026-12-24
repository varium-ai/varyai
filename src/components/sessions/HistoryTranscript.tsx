import {
  safeRasterImageUrls,
  safeTranscriptImageUrls,
  TranscriptImages,
} from "./TranscriptImages";
import { CopyButton } from "@/components/ui/copy-button";
import { HistoryRuntimeEvent } from "./HistoryRuntimeEvent";
import { HistoryMarkdown } from "./HistoryMarkdown";
import { HistoryTranscriptSkeleton } from "./HistoryTranscriptSkeleton";
import { HistoryScrollPane } from "./HistoryScrollPane";
import { SelectionCopyMenu } from "./SelectionCopyMenu";
import { HistoryHighlight } from "./HistoryHighlight";
import { copyPendingText, copyText } from "@/lib/clipboard";
import {
  reportFrontendDiagnostic,
  reportFrontendError,
} from "@/lib/frontendLogger";
import { HistorySource } from "./HistorySource";
import { HistoryStatus } from "./HistoryStatus";
import { HistoryExport } from "./HistoryExport";
import { Fragment, useEffect, useRef, useState } from "react";
import { useMutation, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ChevronDown, Ellipsis, Wrench } from "lucide-react";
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
  historyBodyReason,
  historyTitle,
} from "./historyDisplay";

type Message = HistoryDetail["messages"][number];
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
function MessageImages({ message }: { message: Message }) {
  const { t } = useTranslation();
  const allowSvg = message.role === "assistant";
  const urls = allowSvg
    ? safeTranscriptImageUrls(message.imageUrls ?? [])
    : safeRasterImageUrls(message.imageUrls ?? []);
  const widget = urls.length === 1 && urls[0].startsWith("data:image/svg+xml;");
  return (
    <>
      {!!urls.length && (
        <div className={widget ? "history-svg-preview" : undefined}>
          <TranscriptImages urls={urls} allowSvg={allowSvg} />
        </div>
      )}
      {message.images > urls.length && (
        <small className="history-image-unavailable">
          {t("sessionHistory.imagesUnavailable", {
            count: message.images - urls.length,
          })}
        </small>
      )}
    </>
  );
}

function Turn({
  messages,
  index,
  model,
  term,
}: {
  messages: Message[];
  index: number;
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
        const allowSvg = m.role === "assistant";
        return m.role === "error" || m.role === "system" ? (
          <HistoryRuntimeEvent
            key={i}
            role={m.role}
            text={m.text}
            term={term}
          />
        ) : isTool(m) ? (
          <Fragment key={i}>
            <details className="history-steps">
              <summary>
                <Wrench size={14} aria-hidden />
                {t("sessionHistory.toolRecords", { count: g.length })}
                <ChevronDown
                  size={14}
                  className="history-steps-chevron"
                  aria-hidden
                />
              </summary>
              {g.map((v, n) => (
                <pre key={n}>
                  <HistoryHighlight text={v.text} term={term} />
                </pre>
              ))}
            </details>
            {g.map((record, index) => (
              <MessageImages key={index} message={record} />
            ))}
          </Fragment>
        ) : (
          <div
            key={i}
            className={`history-message-row ${m.role === "user" ? "history-user-row" : "history-answer-row"}`}
          >
            <span className="sr-only">
              {m.role === "user"
                ? t("sessionHistory.userTurn", { turn: index + 1 })
                : model}
            </span>
            <div
              className={`history-message ${m.role === "user" ? "history-user" : "history-answer"}`}
            >
              <HistoryMarkdown text={m.text} term={term} assistant={allowSvg} />
              <MessageImages message={m} />
            </div>
          </div>
        );
      })}
    </>
  );
}

interface TranscriptProps {
  onEmpty?: () => void;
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
      <HistoryStatus title={t("sessionHistory.historyAccessTitle")}>
        {t("sessionHistory.denied")}
      </HistoryStatus>
    );
  return (
    <SelectionCopyMenu
      className="history-transcript-root"
      key={JSON.stringify([store.agent, store.scope, props.row.reference.key])}
    >
      <GrantedTranscript {...props} store={store} />
    </SelectionCopyMenu>
  );
}

function GrantedTranscript({
  onEmpty,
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
  const [desktopRoundLimit, setDesktopRoundLimit] = useState(100);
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
  const detailKey = [
    "native-history-detail",
    store.agent,
    store.scope,
    row.reference.key,
  ] as const;
  const detail = useInfiniteQuery({
    queryKey: detailKey,
    queryFn: ({ pageParam }) => nativeHistoryApi.read(row.reference, pageParam),
    initialPageParam: 0,
    getNextPageParam: (p) => p.next,
    refetchInterval: (query) =>
      row.reference.agent === "bosagent" && !query.state.error
        ? (query.state.data?.pages.length ?? 1) > 1
          ? 30000
          : 5000
        : false,
    refetchIntervalInBackground: false,
    retry: false,
    gcTime: 0,
  });
  const account = useInfiniteQuery({
    queryKey: [...detailKey, "doubao-desktop-history"],
    queryFn: async ({ pageParam }) => {
      try {
        const page = await nativeHistoryApi.readDoubaoAccount(
          row.reference,
          pageParam,
        );
        reportFrontendDiagnostic(
          "info",
          "[DoubaoHistory] fetch page ok",
          JSON.stringify({
            nativeId: row.nativeId,
            cursor: pageParam,
            messages: page.messages.length,
            next: page.next,
            complete: page.complete,
            preserved: page.preserved,
          }),
        );
        return page;
      } catch (err) {
        reportFrontendError(
          "[DoubaoHistory] fetch page failed",
          err,
          JSON.stringify({ nativeId: row.nativeId, cursor: pageParam }),
        );
        throw err;
      }
    },
    initialPageParam: null as string | null,
    getNextPageParam: (page, pages) =>
      page.next && !pages.slice(0, -1).some((prior) => prior.next === page.next)
        ? page.next
        : undefined,
    enabled:
      row.reference.agent === "doubaowork" && /^\d{1,32}$/.test(row.nativeId),
    retry: false,
    gcTime: 0,
    staleTime: 0,
    refetchOnWindowFocus: false,
  });
  const desktopPages = account.data?.pages;
  const desktopMessages = desktopPages
    ? [...desktopPages].reverse().flatMap((page) => page.messages)
    : undefined;
  const desktopComplete =
    !!desktopPages?.at(-1)?.complete &&
    desktopPages.every((page) => page.preserved !== false);
  const first = detail.data?.pages[0],
    changed = detail.data?.pages.some((p) => p.revision !== first?.revision);
  const { fetchNextPage, hasNextPage, isFetching, isError } = detail;
  const desktopHistory =
    row.reference.agent === "doubaowork" && /^\d{1,32}$/.test(row.nativeId);
  useEffect(() => {
    if (
      !onEmpty ||
      !first ||
      changed ||
      isFetching ||
      isError ||
      hasNextPage ||
      detail.data?.pages.some((page) => page.messages.length > 0)
    )
      return;
    if (desktopHistory) {
      if (
        desktopComplete &&
        !account.isFetching &&
        !account.isError &&
        !account.hasNextPage &&
        desktopMessages?.length === 0
      ) {
        reportFrontendDiagnostic(
          "info",
          "[DoubaoHistory] hiding empty session",
          JSON.stringify({ nativeId: row.nativeId }),
        );
        onEmpty();
      } else {
        reportFrontendDiagnostic(
          "info",
          "[DoubaoHistory] empty check deferred",
          JSON.stringify({
            nativeId: row.nativeId,
            desktopComplete,
            isFetching: account.isFetching,
            isError: account.isError,
            hasNextPage: account.hasNextPage,
            desktopMessageCount: desktopMessages?.length ?? null,
          }),
        );
      }
    } else if (
      (first.complete && !first.bodyUnavailable) ||
      first.bodyUnavailable === "sessionHistory.bodyNoConversation"
    ) {
      onEmpty();
    }
  }, [
    onEmpty,
    first,
    changed,
    isFetching,
    isError,
    hasNextPage,
    detail.data,
    desktopHistory,
    desktopComplete,
    account.isFetching,
    account.isError,
    account.hasNextPage,
    desktopMessages,
  ]);
  const query = term?.trim().toLowerCase();
  useEffect(() => {
    if (
      desktopPages &&
      account.hasNextPage &&
      !account.isFetching &&
      !account.isError &&
      desktopPages.length < 1000 &&
      (desktopMessages?.filter((message) => message.role === "user").length ??
        0) < desktopRoundLimit
    )
      void account.fetchNextPage();
  }, [
    desktopPages,
    desktopMessages,
    desktopRoundLimit,
    account.hasNextPage,
    account.isFetching,
    account.isError,
    account.fetchNextPage,
  ]);
  useEffect(() => {
    if (
      query &&
      desktopPages &&
      account.hasNextPage &&
      !account.isFetching &&
      !account.isError &&
      desktopPages.length < 100 &&
      !desktopMessages?.some((message) =>
        message.text.toLowerCase().includes(query),
      )
    ) {
      void account.fetchNextPage();
    }
  }, [
    query,
    desktopPages,
    desktopMessages,
    account.hasNextPage,
    account.isFetching,
    account.isError,
    account.fetchNextPage,
  ]);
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
    const timeout = window.setTimeout(resetCopy, 2000);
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
      <HistoryStatus
        role="alert"
        title={t("sessionHistory.historyReadFailedTitle")}
        actions={
          <button
            className="history-control"
            onClick={() => void detail.refetch()}
          >
            {t("common.retry")}
          </button>
        }
      >
        {t(historyError(detail.error))}
      </HistoryStatus>
    );
  if (!first) return <HistoryTranscriptSkeleton row={row} term={term} />;
  const disabled =
    action.isPending || convertedCopy.isPending || staleSelection;
  const messages =
    (desktopMessages?.length ? desktopMessages : undefined) ??
    detail.data?.pages
      .filter((p) => p.revision === first.revision)
      .flatMap((p) => p.messages) ??
    [];
  const turns = timeline(messages);
  const hasVisibleTranscript = messages.some(
    (message) => message.text.trim().length > 0 || message.images > 0,
  );
  const localTranscript = !account.data && hasVisibleTranscript;
  const emptyTranscript =
    !hasVisibleTranscript &&
    !desktopHistory &&
    !detail.hasNextPage &&
    first.bodyUnavailable !== "sessionHistory.doubaoNoLocalTranscript";
  const bodyReason = historyBodyReason(first.bodyUnavailable);
  const partialTranscript =
    !desktopHistory &&
    hasVisibleTranscript &&
    (!first.complete || !!bodyReason);
  const groupedStatus =
    !desktopHistory && (emptyTranscript || partialTranscript || changed);
  const continuationNote = !launchable
    ? t("sessionHistory.continuationUnavailable", {
        agent: agentName(t, agent),
      })
    : undefined;
  const visibleCount = messages.filter((m) => m.role === "user").length;
  const confirmedCount = account.data
    ? desktopComplete
      ? visibleCount
      : null
    : first.turnCount;
  const uncertain = account.data
    ? !desktopComplete
    : first.turnCount === null || detail.hasNextPage || !first.complete;
  const offset = expanded || query ? 0 : Math.max(0, turns.length - 100);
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
        if (canResume && !disabled && !copy.isPending)
          return copy.mutateAsync();
        return Promise.reject(new Error("unavailable"));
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
        return convertedCopy.mutateAsync({ write, to: input.to });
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
              <DropdownMenuItem
                disabled={disabled || !!changed || trashBusy}
                title={t("sessionHistory.cleanup.recycleHint")}
                onSelect={onTrash}
              >
                {t("sessionHistory.cleanup.moveOne")}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>
      <HistorySource row={row} route={route} project={first.project} />
      <HistoryScrollPane sessionKey={row.reference.key}>
        {!launchable && !groupedStatus && !desktopHistory && (
          <p className="history-continuation-note">
            {t("sessionHistory.continuationUnavailable", {
              agent: agentName(t, agent),
            })}
          </p>
        )}
        {receipt &&
          receiptInput &&
          !convertedCopy.isPending &&
          (copyFailed || openFailed) && (
            <HistoryStatus
              role="status"
              tone={openFailed ? "error" : "warning"}
              title={t(
                copyFailed
                  ? "sessionHistory.manual"
                  : "sessionHistory.openFailed",
              )}
              actions={
                copyFailed && (
                  <CopyButton
                    className="history-control"
                    copyKey={receipt.command}
                    onCopy={() =>
                      convertedCopy.mutateAsync({
                        write: copyPendingText(
                          Promise.resolve(receipt.command),
                        ),
                        to: receiptInput.to,
                      })
                    }
                  >
                    {t("sessionHistory.copyCommand")}
                  </CopyButton>
                )
              }
            >
              <pre>{receipt.command}</pre>
            </HistoryStatus>
          )}
        {desktopHistory && (
          <HistoryStatus
            title={t(
              localTranscript
                ? "sessionHistory.desktopHistoryLocal"
                : account.isFetching
                  ? "sessionHistory.desktopHistoryLoading"
                  : account.isError && !hasVisibleTranscript
                    ? "sessionHistory.desktopHistoryUnavailable"
                    : "sessionHistory.desktopHistory",
            )}
            note={
              <>
                {changed && (
                  <span>
                    {t(
                      staleSelection
                        ? "sessionHistory.changed"
                        : "sessionHistory.newerMessages",
                    )}
                  </span>
                )}
                {account.isError && hasVisibleTranscript && (
                  <span>{t(historyError(account.error))}</span>
                )}
                {continuationNote && <span>{continuationNote}</span>}
              </>
            }
            actions={
              <button
                className="history-control"
                disabled={account.isFetching}
                onClick={() => void account.refetch()}
              >
                {t(
                  account.isFetching
                    ? "common.loading"
                    : account.data
                      ? "sessionHistory.doubaoRefreshAccount"
                      : hasVisibleTranscript
                        ? "sessionHistory.doubaoSyncFullHistory"
                        : "sessionHistory.doubaoReadAccount",
                )}
              </button>
            }
          >
            {t(
              account.isError && hasVisibleTranscript
                ? "sessionHistory.desktopHistorySyncUnavailable"
                : account.isError
                  ? historyError(account.error)
                  : account.data
                    ? desktopComplete
                      ? "sessionHistory.desktopHistoryLoaded"
                      : "sessionHistory.partialTranscript"
                    : localTranscript
                      ? "sessionHistory.doubaoTaskHistory"
                      : "sessionHistory.doubaoNoLocalTranscript",
            )}
          </HistoryStatus>
        )}
        {groupedStatus && (
          <HistoryStatus
            title={t(
              changed
                ? "sessionHistory.historyUpdatedTitle"
                : hasVisibleTranscript
                  ? "sessionHistory.availableTranscriptTitle"
                  : "sessionHistory.emptyTranscriptTitle",
            )}
            note={continuationNote}
          >
            {t(
              changed
                ? staleSelection
                  ? "sessionHistory.changed"
                  : "sessionHistory.newerMessages"
                : (bodyReason ??
                    (hasVisibleTranscript
                      ? "sessionHistory.partialTranscript"
                      : "sessionHistory.noReadableMessages")),
            )}
          </HistoryStatus>
        )}
        {account.data && account.hasNextPage && (
          <button
            className="history-more"
            disabled={account.isFetching}
            onClick={() => {
              reportFrontendDiagnostic(
                "info",
                "[DoubaoHistory] loadEarlier clicked",
                JSON.stringify({
                  nativeId: row.nativeId,
                  pages: desktopPages?.length ?? 0,
                  hasNextPage: account.hasNextPage,
                  isFetching: account.isFetching,
                  isError: account.isError,
                  desktopRoundLimit,
                }),
              );
              setExpanded(true);
              setDesktopRoundLimit((limit) => limit + 100);
              void account.fetchNextPage();
            }}
          >
            {t(
              account.isFetchingNextPage
                ? "common.loading"
                : account.isFetchNextPageError
                  ? "sessionHistory.retryEarlier"
                  : "sessionHistory.loadEarlier",
            )}
          </button>
        )}
        {turns.length > 100 && !query && (
          <button
            className="history-more"
            aria-expanded={expanded}
            onClick={() => setExpanded(!expanded)}
          >
            {expanded
              ? t("sessionHistory.hideEarlier")
              : t("sessionHistory.earlier", { count: turns.length - 100 })}
          </button>
        )}
        {turns.slice(offset).map((msgs, i) => (
          <Turn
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
      </HistoryScrollPane>
    </article>
  );
}
