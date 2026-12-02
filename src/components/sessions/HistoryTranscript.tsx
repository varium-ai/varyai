import { HistoryExport } from "./HistoryExport";
import { useState } from "react";
import { useMutation, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ChevronDown, Ellipsis, Terminal, Zap } from "lucide-react";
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
  type HistoryAccess,
  type HistoryAgent,
  type HistoryDetail,
  type HistoryRow,
} from "@/lib/api/sessions";
import { agentNames, basename, historyError } from "./historyDisplay";

type Message = HistoryDetail["messages"][number];
function Text({ text }: { text: string }) {
  return (
    <>
      {text.split(/(```[^\n]*\n[\s\S]*?(?:\n```|$))/g).map((part, i) =>
        part.startsWith("```") ? (
          <pre key={i}>
            <code>{part.replace(/^```[^\n]*\n|\n```$/g, "")}</code>
          </pre>
        ) : (
          part && <p key={i}>{part}</p>
        ),
      )}
    </>
  );
}
function timeline(messages: Message[]) {
  const turns: Message[][] = [];
  for (const m of messages) {
    if (m.role === "user" || !turns.length) turns.push([]);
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
  model,
}: {
  messages: Message[];
  index: number;
  model: string;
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
              <pre key={n}>{v.text}</pre>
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
            <Text text={m.text} />
            {m.images > 0 && (
              <small>{t("sessionHistory.images", { count: m.images })}</small>
            )}
          </div>
        );
      })}
    </>
  );
}

export function HistoryTranscript({
  row,
  stores,
  route,
  onTrash,
  onRefresh,
  trashBusy,
}: {
  onTrash: () => void;
  onRefresh: () => void;
  trashBusy: boolean;
  row: HistoryRow;
  stores: HistoryAccess[];
  route?: { model: string };
}) {
  const { t } = useTranslation();
  const [inspect, setInspect] = useState(false);
  const [selectedTerminal, setTerminal] = useState<string>();
  const [expanded, setExpanded] = useState(false);
  const [copyFailed, setCopyFailed] = useState(false);
  const detail = useInfiniteQuery({
    queryKey: ["native-history-detail", row.reference.key],
    queryFn: ({ pageParam }) => nativeHistoryApi.read(row.reference, pageParam),
    initialPageParam: 0,
    getNextPageParam: (p) => p.next,
    retry: false,
    gcTime: 0,
  });
  const first = detail.data?.pages[0],
    changed = detail.data?.pages.some((p) => p.revision !== first?.revision);
  const agent = row.reference.agent,
    other = agent === "codex" ? "claude" : "codex",
    target = stores.find((s) => s.agent === other);
  const sourceScope = stores.find((s) => s.agent === agent)?.scope;
  const preview = useQuery({
    queryKey: [
      "native-history-command",
      row.reference.key,
      first?.revision,
      sourceScope,
    ],
    queryFn: () =>
      nativeHistoryApi.resumeCommand(
        row.reference,
        first!.revision,
        sourceScope!,
      ),
    enabled: inspect && !!first && !!sourceScope && !changed,
    retry: false,
    staleTime: Infinity,
    gcTime: 0,
  });
  const terminal =
    selectedTerminal && first?.terminals.includes(selectedTerminal)
      ? selectedTerminal
      : first?.terminals[0];
  const action = useMutation({
    mutationFn: async ({
      to,
      open,
      launcher,
      desktop,
    }: {
      to: HistoryAgent;
      open: boolean;
      launcher?: string;
      desktop?: boolean;
    }) => {
      const scope = stores.find((s) => s.agent === to)?.scope;
      if (!scope || !first) throw "sessionHistory.changed";
      return nativeHistoryApi.act({
        reference: row.reference,
        target: to,
        revision: first.revision,
        targetScope: scope,
        open,
        ...(launcher ? { terminal: launcher } : {}),
        ...(desktop ? { desktop: true } : {}),
      });
    },
    onError: (_error, input) => {
      if (input.desktop) void detail.refetch();
    },
    onSuccess: (r, input) => {
      setCopyFailed(false);
      if (input.open && !r.opened) void detail.refetch();
      if (!input.open)
        void Promise.resolve()
          .then(() => navigator.clipboard.writeText(r.command))
          .catch(() => setCopyFailed(true));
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
  const disabled = action.isPending || !!changed;
  const turns = timeline(
    detail.data?.pages
      .filter((p) => p.revision === first.revision)
      .flatMap((p) => p.messages) ?? [],
  );
  const offset = expanded ? 0 : Math.max(0, turns.length - 1);
  const receipt = action.data;
  const command =
    (action.variables?.to === agent && receipt?.command) ||
    preview.data ||
    (preview.isError
      ? t(historyError(preview.error))
      : (first.commandPreview ?? t("sessionHistory.projectMissing")));
  const canResume = !!first.commandPreview && !preview.isError;
  const canSwitch =
    first.complete && !!target?.scope && first.targetCliAvailable;
  const popover = {
    agent: agentNames[agent],
    other: agentNames[other],
    targetHome: target?.home,
    project: first.project,
    command,
    terminals: first.terminals,
    terminal: terminal ?? "",
    desktopAvailable: first.desktopAvailable,
    disabled,
    canResume,
    canSwitch,
    onTerminalChange: setTerminal,
    onAction: (method: ResumeAction) => {
      const handoff = method === "handoffCopy" || method === "handoffTerminal";
      const openTerminal =
        method === "terminal" || method === "handoffTerminal";
      action.mutate({
        to: handoff ? other : agent,
        open: openTerminal || method === "original",
        launcher: openTerminal ? terminal : undefined,
        desktop: method === "original" && first.desktopAvailable,
      });
    },
    onInspect: () => {
      setInspect(true);
      if (preview.isError) void preview.refetch();
    },
  };
  return (
    <article className="history-article">
      <div className="history-detail-title">
        <div>
          <h2>{row.title ?? t("sessionHistory.untitled")}</h2>
          <p>
            {agentNames[agent]}
            {first.project && ` · ${basename(first.project)}`} ·{" "}
            {t("sessionHistory.turnCount", {
              count: turns.length,
              number: `${turns.length}${detail.hasNextPage ? "+" : ""}`,
            })}
          </p>
        </div>
        <div className="history-detail-actions">
          <HistoryResumePopover {...popover} />
          <HistoryExport
            row={row}
            revision={first.revision}
            disabled={disabled}
          />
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
                disabled={disabled || trashBusy}
                onSelect={onTrash}
              >
                {t("sessionHistory.cleanup.moveOne")}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>
      {receipt && (
        <div role="status" className="history-notice">
          {t(
            action.variables?.open
              ? receipt.opened
                ? action.variables.desktop
                  ? "sessionHistory.desktopOpened"
                  : "sessionHistory.opened"
                : "sessionHistory.openFailed"
              : copyFailed
                ? "sessionHistory.manual"
                : "sessionHistory.copied",
          )}
          {(action.variables?.to !== agent ||
            copyFailed ||
            (action.variables?.open && !receipt.opened)) && (
            <pre>{receipt.command}</pre>
          )}
        </div>
      )}
      {action.isError && (
        <p role="alert" className="history-notice">
          {t(historyError(action.error))}
        </p>
      )}
      <div className="history-source">
        {route ? <Zap size={14} /> : <Terminal size={14} />}
        <span>
          {t(route ? "sessionHistory.observed" : "sessionHistory.local")}
          {route?.model && ` · ${route.model}`}
          {first.project && ` · ${first.project}`}
        </span>
      </div>
      {(!first.complete || changed || !target?.scope) && (
        <p className="history-notice">
          {t(
            changed
              ? "sessionHistory.changed"
              : !first.complete
                ? "sessionHistory.incomplete"
                : "sessionHistory.unavailable",
          )}
        </p>
      )}
      {turns.length > 1 && (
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
          key={i + offset}
          messages={msgs}
          index={i + offset}
          model={agentNames[agent]}
        />
      ))}
      {detail.hasNextPage && !changed && (
        <button
          className="history-more"
          disabled={detail.isFetching}
          onClick={() => void detail.fetchNextPage()}
        >
          {t("sessionHistory.more")}
        </button>
      )}
    </article>
  );
}
