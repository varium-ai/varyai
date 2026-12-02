import { useState } from "react";
import { useMutation, useInfiniteQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ArrowLeftRight,
  ChevronDown,
  Clipboard,
  Play,
  Terminal,
  Zap,
} from "lucide-react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
  DropdownMenuItem,
} from "@/components/ui/dropdown-menu";
import { ConfirmDialog } from "@/components/ConfirmDialog";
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
}: {
  row: HistoryRow;
  stores: HistoryAccess[];
  route?: { model: string };
}) {
  const { t } = useTranslation();
  const [confirm, setConfirm] = useState(false);
  const [menu, setMenu] = useState(false);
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
  const originalCommand =
    action.variables?.to === agent ? receipt?.command : undefined;
  const resume = (open: boolean) => action.mutate({ to: agent, open });
  return (
    <article className="history-article">
      <div className="history-detail-title">
        <div>
          <h2>{row.title}</h2>
          <p>
            {agentNames[agent]}
            {first.project && ` · ${basename(first.project)}`} ·{" "}
            {t("sessionHistory.turnCount", {
              count: turns.length,
              number: `${turns.length}${detail.hasNextPage ? "+" : ""}`,
            })}
          </p>
        </div>
        <DropdownMenu open={menu} onOpenChange={setMenu}>
          <DropdownMenuTrigger asChild>
            <button className="history-primary" disabled={disabled}>
              <Play size={13} fill="currentColor" />
              {t("sessionHistory.continue")}
              <ChevronDown size={12} />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={() => resume(true)}>
              <Terminal size={14} />
              {t("sessionHistory.open")}
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => resume(false)}>
              <Clipboard size={14} />
              {t("sessionHistory.copyCommand")}
            </DropdownMenuItem>
            <DropdownMenuItem
              disabled={!first.complete || !target?.scope}
              onSelect={() => {
                action.reset();
                setConfirm(true);
              }}
            >
              <ArrowLeftRight size={14} />
              {t("sessionHistory.switchAgent", { agent: agentNames[other] })}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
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
      <div className="history-command">
        <Terminal size={14} />
        <code title={originalCommand}>
          {originalCommand ??
            `${agent} ${agent === "codex" ? "resume" : "--resume"} ${row.nativeId}`}
        </code>
        <button
          className="history-control"
          aria-label={t("sessionHistory.copyCommand")}
          disabled={disabled}
          onClick={() => resume(false)}
        >
          {t("sessionHistory.copy")}
        </button>
        <button
          className="history-primary"
          disabled={disabled}
          onClick={() => resume(true)}
        >
          {t("sessionHistory.open")}
        </button>
      </div>
      {receipt && (
        <div role="status" className="history-notice">
          {t(
            action.variables?.open
              ? receipt.opened
                ? "sessionHistory.opened"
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
      {action.isError && !confirm && (
        <p role="alert" className="history-notice">
          {t(historyError(action.error))}
        </p>
      )}
      <ConfirmDialog
        isOpen={confirm}
        title={t("sessionHistory.switchAgent", { agent: agentNames[other] })}
        message={t("sessionHistory.disclosure", {
          agent: agentNames[other],
          home: target?.home,
        })}
        confirmText={t("sessionHistory.createCopy")}
        checkboxLabel={t("sessionHistory.openAfter")}
        pending={action.isPending}
        variant="info"
        errorMessage={
          action.isError ? t(historyError(action.error)) : undefined
        }
        onCancel={() => setConfirm(false)}
        onConfirm={(open) => action.mutate({ to: other, open })}
      />
    </article>
  );
}
