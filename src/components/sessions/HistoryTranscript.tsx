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
import {
  useMutation,
  useInfiniteQuery,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  BookOpen,
  Brain,
  FilePenLine,
  ImageIcon,
  Search,
  Terminal,
  Clock,
  ChevronDown,
  Ellipsis,
  Wrench,
} from "lucide-react";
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
  type HistoryStep,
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
// A synchronized Doubao prompt may carry a count while only the local task
// retains the clipboard bytes. Require a single matching prompt on both sides.
function restoreLocalDetails(desktop: Message[], local: Message[]) {
  const saved = local.filter((message) => message.role === "user");
  const synced = desktop.filter((message) => message.role === "user");
  if (saved.length !== 1 || synced.length !== 1) return desktop;
  const [prompt] = synced;
  if (!prompt.text.trim() || prompt.text.trim() !== saved[0].text.trim())
    return desktop;
  const answers = local.filter((m) => m.role === "assistant");
  const restoreSteps =
    answers.length === 1 &&
    answers[0].steps?.length &&
    desktop.filter((m) => m.role === "assistant").length === 1;
  return desktop.map((message) => {
    if (
      message === prompt &&
      prompt.images &&
      !prompt.imageUrls?.length &&
      saved[0].imageUrls?.length === prompt.images
    )
      return { ...prompt, imageUrls: saved[0].imageUrls };
    if (
      restoreSteps &&
      message.role === "assistant" &&
      !message.steps?.length &&
      message.text.trim() &&
      message.text.trim() === answers[0].text.trim()
    )
      return { ...message, steps: answers[0].steps };
    return message;
  });
}

function matchesTranscript(message: Message, query: string) {
  if (message.text.toLowerCase().includes(query)) return true;
  return message.steps?.some((step) => {
    if (step.kind === "thinking" || step.kind === "elapsed") return false;
    if (step.kind === "fileRead")
      return step.file.toLowerCase().includes(query);
    if (step.kind === "toolCall" && step.detail?.toLowerCase().includes(query))
      return true;
    const value = step.kind === "progress" ? step.text : step.name;
    return value.toLowerCase().includes(query);
  });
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
type TranscriptItem = Message & {
  step?: HistoryStep;
  detail?: string;
  command?: string;
};
function isTool(m: TranscriptItem) {
  if (m.step) return true;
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

const activityKinds = {
  command: {
    icon: Terminal,
    label: "sessionHistory.stepCommand",
    summary: "sessionHistory.activityCommands",
  },
  read: {
    icon: BookOpen,
    label: "sessionHistory.stepRead",
    summary: "sessionHistory.activityReads",
  },
  write: {
    icon: FilePenLine,
    label: "sessionHistory.activityWrite",
    summary: "sessionHistory.activityWrites",
  },
  present: {
    icon: BookOpen,
    label: "sessionHistory.activityPresent",
    summary: "sessionHistory.activityPresented",
  },
  preview: {
    icon: ImageIcon,
    label: "sessionHistory.activityPreview",
    summary: "sessionHistory.activityPreviewed",
  },
  image: {
    icon: ImageIcon,
    label: "sessionHistory.activityImage",
    summary: "sessionHistory.activityViewedImages",
  },
  edit: {
    icon: FilePenLine,
    label: "sessionHistory.activityEdit",
    summary: "sessionHistory.activityEdited",
  },
  search: {
    icon: Search,
    label: "sessionHistory.activitySearch",
    summary: "sessionHistory.activitySearches",
  },
  webSearch: {
    icon: Search,
    label: "sessionHistory.activityWebSearch",
    summary: "sessionHistory.activityWebSearches",
  },
  toolSearch: {
    icon: Search,
    label: "sessionHistory.activityToolSearch",
    summary: "sessionHistory.activityToolSearches",
  },
  skill: {
    icon: Wrench,
    label: "sessionHistory.activitySkill",
    summary: "sessionHistory.activitySkills",
  },
  plan: {
    icon: FilePenLine,
    label: "sessionHistory.activityPlan",
    summary: "sessionHistory.activityPlans",
  },
} as const;

function activityKind(name: string) {
  switch (name.toLowerCase()) {
    case "bash":
    case "shell":
    case "terminal":
    case "exec_command":
    case "exec":
    case "run_command":
    case "run_shell_command":
    case "command_execution":
      return activityKinds.command;
    case "read":
    case "read_file":
    case "readfile":
    case "readmediafile":
      return activityKinds.read;
    case "viewimage":
    case "view_image":
      return activityKinds.image;
    case "mcp__cowork__screenshot_file_preview":
      return activityKinds.preview;
    case "present_files":
    case "mcp__cowork__present_files":
    case "mcp__workbuddy__present_files":
    case "proxy__present_files":
      return activityKinds.present;
    case "write":
    case "write_file":
    case "writefile":
      return activityKinds.write;
    case "edit":
    case "edit_file":
    case "replace":
    case "file_change":
      return activityKinds.edit;
    case "glob":
    case "grep":
    case "search":
      return activityKinds.search;
    case "toolsearch":
    case "tool_search":
      return activityKinds.toolSearch;
    case "websearch":
    case "web_search":
      return activityKinds.webSearch;
    case "skill":
      return activityKinds.skill;
    case "update_plan":
    case "todo_write":
    case "todowrite":
      return activityKinds.plan;
    default:
      return undefined;
  }
}

function ActivityGroup({
  items,
  term,
}: {
  items: TranscriptItem[];
  term?: string;
}) {
  const { t, i18n } = useTranslation();
  const elapsed = items.find((item) => item.step?.kind === "elapsed")?.step;
  const entries = items.filter(
    ({ step }) => step?.kind !== "elapsed" || items.length === 1,
  );
  const thinking = entries.some(({ step }) => step?.kind === "thinking");
  if (items.every(({ step }) => step?.kind === "thinking")) {
    return (
      <div className="history-step-label history-thinking">
        <Brain size={14} aria-hidden />
        {t("sessionHistory.thinkingStep")}
      </div>
    );
  }
  const tools = entries.flatMap(({ step }) =>
    step?.kind === "toolCall" || step?.kind === "toolResult" ? [step] : [],
  );
  const activity = new Set(
    entries.flatMap(({ step }) => {
      if (step?.kind === "fileRead" && !step.failed)
        return [activityKinds.read.summary];
      if (step?.kind !== "toolResult") return [];
      const kind = activityKind(step.name);
      if (step.failed && kind === activityKinds.webSearch)
        return ["sessionHistory.activityWebSearchFailed"];
      return kind && !step.failed ? [kind.summary] : [];
    }),
  );
  const heading = activity.size
    ? new Intl.ListFormat(i18n.resolvedLanguage ?? i18n.language ?? "en", {
        style: "long",
        type: "conjunction",
      }).format([...activity].map((key) => t(key)))
    : undefined;
  const summary = [];
  if (elapsed?.kind === "elapsed")
    summary.push(t("sessionHistory.stepElapsed", { seconds: elapsed.seconds }));
  if (thinking) summary.push(t("sessionHistory.thinkingStep"));
  if (heading && !elapsed) summary.push(heading);
  if (
    tools.length &&
    (!heading ||
      tools.some(
        (step) => step.kind === "toolCall" || !activityKind(step.name),
      ))
  ) {
    summary.push(t("sessionHistory.toolRecords", { count: tools.length }));
  }
  if (!summary.length) {
    summary.push(
      t(
        items.some((v) => v.step)
          ? "sessionHistory.stepRecords"
          : "sessionHistory.toolRecords",
        { count: entries.length },
      ),
    );
  }
  return (
    <details className="history-steps">
      <summary className="history-activity-summary">
        {elapsed ? (
          <Clock size={14} aria-hidden />
        ) : (
          <Wrench size={14} aria-hidden />
        )}
        {summary.join(" · ")}
        <ChevronDown size={14} className="history-steps-chevron" aria-hidden />
      </summary>
      <div className="history-activity-list">
        {entries.map(({ step, text, detail, command }, n) => {
          if (!step)
            return (
              <pre key={n}>
                <HistoryHighlight text={text} term={term} />
              </pre>
            );
          const tool = step.kind === "toolCall" || step.kind === "toolResult";
          const kind = tool ? activityKind(step.name) : undefined;
          if (tool) {
            const Icon = kind?.icon ?? Wrench;
            const output = step.kind === "toolResult" ? step.output : undefined;
            const outcome =
              step.kind === "toolResult" && step.failed ? "failed" : undefined;
            const status = t(
              step.kind !== "toolResult"
                ? "sessionHistory.stepStatusUnknown"
                : step.failed
                  ? "sessionHistory.stepStatusFailed"
                  : "sessionHistory.stepStatusCompleted",
            );
            const caption = (
              <>
                <Icon size={15} aria-hidden />
                <span className="history-operation-caption">
                  <span>
                    <HistoryHighlight
                      text={
                        kind
                          ? t(kind.label)
                          : step.name || t("sessionHistory.stepTool")
                      }
                      term={term}
                    />
                  </span>
                  <span className="history-operation-detail">
                    {detail ? (
                      <HistoryHighlight text={detail} term={term} />
                    ) : (
                      status
                    )}
                  </span>
                </span>
              </>
            );
            if (!detail && !command && !output) {
              return (
                <div
                  className="history-step-entry history-operation"
                  key={n}
                  data-outcome={outcome}
                >
                  <div className="history-operation-static">{caption}</div>
                </div>
              );
            }
            return (
              <details
                key={n}
                className="history-step-entry history-operation"
                data-outcome={outcome}
              >
                <summary>
                  {caption}
                  <ChevronDown
                    size={13}
                    className="history-operation-chevron"
                    aria-hidden
                  />
                </summary>
                <div className="history-operation-body">
                  {detail && (
                    <div className="history-operation-full-detail">
                      <HistoryHighlight text={detail} term={term} />
                    </div>
                  )}
                  {command && (
                    <>
                      <span>{t("sessionHistory.stepCommandInput")}</span>
                      <pre className="history-command-preview">{command}</pre>
                    </>
                  )}
                  {output && (
                    <>
                      <span>{t("sessionHistory.stepCommandOutput")}</span>
                      <pre className="history-command-preview">{output}</pre>
                    </>
                  )}
                  <HistoryHighlight text={text} term={term} />
                </div>
              </details>
            );
          }
          return (
            <div className="history-step-entry" key={n}>
              <div className="history-step-label">
                {step.kind === "thinking" ? (
                  <Brain size={15} aria-hidden />
                ) : step.kind === "fileRead" ? (
                  <BookOpen size={15} aria-hidden />
                ) : null}
                <HistoryHighlight text={text} term={term} />
              </div>
              {step.kind === "fileRead" && (
                <div className="history-file-read">
                  <HistoryHighlight text={step.file} term={term} />
                  <small>
                    {t(
                      step.failed
                        ? "sessionHistory.stepReadFailed"
                        : "sessionHistory.stepReadDone",
                    )}
                  </small>
                </div>
              )}
            </div>
          );
        })}
      </div>
    </details>
  );
}

function Turn({
  photoFirst,
  messages,
  index,
  model,
  term,
}: {
  photoFirst: boolean;
  messages: Message[];
  index: number;
  model: string;
  term?: string;
}) {
  const { t } = useTranslation();
  function stepLabel(step: HistoryStep) {
    if (step.kind === "thinking" || step.kind === "elapsed")
      return t("sessionHistory.thinkingStep");
    if (step.kind === "fileRead") return t("sessionHistory.stepRead");
    if (step.kind === "progress") return step.text;
    const name =
      step.name === "command_execution"
        ? t("sessionHistory.stepCommand")
        : step.name || t("sessionHistory.stepTool");
    if (step.kind === "toolCall") return t("sessionHistory.stepCall", { name });
    return t(
      step.failed
        ? "sessionHistory.stepFailed"
        : "sessionHistory.stepCompleted",
      { name },
    );
  }
  const groups: TranscriptItem[][] = [];
  // A widget may sit between a tool call and its result in the same turn.
  const pending = new Map<number, TranscriptItem>();
  function append(m: TranscriptItem) {
    const last = groups.at(-1);
    if (isTool(m) && last && isTool(last[0])) last.push(m);
    else groups.push([m]);
  }
  for (const m of messages) {
    if (m.role === "assistant" && m.steps?.length) {
      for (const step of m.steps) {
        const item: TranscriptItem = {
          role: "assistant",
          step,
          text: stepLabel(step),
          images: 0,
        };
        if (step.kind === "toolCall") {
          item.detail = step.detail;
          item.command = step.command;
          if (step.callIndex !== undefined) pending.set(step.callIndex, item);
        } else if (step.kind === "toolResult") {
          const call =
            step.callIndex === undefined
              ? groups.at(-1)?.at(-1)
              : pending.get(step.callIndex);
          if (
            call?.step?.kind === "toolCall" &&
            call.step.name === step.name &&
            call.step.callIndex === step.callIndex
          ) {
            call.step = step;
            call.text = item.text;
            if (step.callIndex !== undefined) pending.delete(step.callIndex);
            continue;
          }
        }
        append(item);
      }
      if (!m.text.trim() && !m.images) continue;
    }
    append(m);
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
            <ActivityGroup items={g} term={term} />
            {g
              .filter((record) => record.images > 0)
              .map((record, index) => (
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
              {photoFirst && m.role === "user" && <MessageImages message={m} />}
              <HistoryMarkdown text={m.text} term={term} assistant={allowSvg} />
              {(!photoFirst || m.role !== "user") && (
                <MessageImages message={m} />
              )}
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
  const queryClient = useQueryClient();
  const [inspect, setInspect] = useState(false);
  const [selectedTerminal, setTerminal] = useState<string>();
  const [selectedTarget, setTarget] = useState<HistoryTargetAgent>();
  const [expanded, setExpanded] = useState(false);
  const [desktopRoundLimit, setDesktopRoundLimit] = useState(100);
  const [showPartialDesktop, setShowPartialDesktop] = useState(false);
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
  const accountKey = [...detailKey, "doubao-desktop-history"] as const;
  const account = useInfiniteQuery({
    queryKey: accountKey,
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
        const reason = historyError(err);
        if (
          reason !== "sessionHistory.bodyNativeDisconnected" &&
          !(
            pageParam !== null &&
            reason === "sessionHistory.doubaoAccountUnavailable"
          )
        ) {
          queryClient.setQueryData(accountKey, (previous) =>
            previous ? { pages: [], pageParams: [] } : undefined,
          );
        }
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
    gcTime: 5 * 60 * 1000,
    staleTime: 0,
    refetchOnWindowFocus: false,
  });
  const desktopDisconnected =
    account.isError &&
    historyError(account.error) === "sessionHistory.bodyNativeDisconnected";
  const desktopPages =
    account.isFetchedAfterMount &&
    account.data?.pages.length &&
    (!account.isError ||
      desktopDisconnected ||
      (account.isFetchNextPageError &&
        historyError(account.error) ===
          "sessionHistory.doubaoAccountUnavailable"))
      ? account.data.pages
      : undefined;
  const desktopMessages = desktopPages
    ? [...desktopPages].reverse().flatMap((page) => page.messages)
    : undefined;
  const desktopComplete =
    !!desktopPages?.at(-1)?.complete &&
    desktopPages.every((page) => page.preserved !== false);
  const desktopProjectionPartial = desktopPages?.some(
    (page) => page.preserved === false,
  );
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
      !desktopMessages?.some((message) => matchesTranscript(message, query))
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
      for (
        let disclosure = hit.closest("details");
        disclosure;
        disclosure = disclosure.parentElement?.closest("details") ?? null
      ) {
        disclosure.open = true;
      }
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
      page.messages.some((message) => matchesTranscript(message, query)),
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
  const localMessages =
    detail.data?.pages
      .filter((p) => p.revision === first.revision)
      .flatMap((p) => p.messages) ?? [];
  const canChooseSource =
    (!!desktopProjectionPartial || (account.isError && !desktopDisconnected)) &&
    !!desktopMessages?.length &&
    localMessages.some(
      (message) =>
        message.role === "assistant" &&
        (!!message.text.trim() ||
          message.images > 0 ||
          !!message.steps?.length),
    );
  const messages =
    desktopMessages?.length && (!canChooseSource || showPartialDesktop)
      ? desktopComplete && !changed && !hasNextPage
        ? restoreLocalDetails(desktopMessages, localMessages)
        : desktopMessages
      : localMessages;
  const turns = timeline(messages);
  const hasVisibleTranscript = messages.some(
    (message) =>
      message.text.trim().length > 0 ||
      message.images > 0 ||
      (message.role === "assistant" && !!message.steps?.length),
  );
  const localTranscript = messages === localMessages && hasVisibleTranscript;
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
                  <span>
                    {t(
                      desktopDisconnected
                        ? "sessionHistory.doubaoHistoryDisconnected"
                        : historyError(account.error),
                    )}
                  </span>
                )}
                {continuationNote && <span>{continuationNote}</span>}
              </>
            }
            actions={
              <>
                {canChooseSource && (
                  <button
                    type="button"
                    className="history-control"
                    onClick={() => setShowPartialDesktop((show) => !show)}
                  >
                    {t(
                      showPartialDesktop
                        ? "sessionHistory.doubaoShowSavedHistory"
                        : "sessionHistory.doubaoShowDesktopHistory",
                    )}
                  </button>
                )}
                <button
                  className="history-control"
                  disabled={account.isFetching}
                  onClick={() =>
                    void Promise.all([account.refetch(), detail.refetch()])
                  }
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
              </>
            }
          >
            {t(
              desktopDisconnected && desktopMessages?.length && !localTranscript
                ? "sessionHistory.desktopHistoryPreviousSync"
                : account.isError && hasVisibleTranscript
                  ? "sessionHistory.desktopHistorySyncUnavailable"
                  : account.isError
                    ? desktopDisconnected
                      ? "sessionHistory.doubaoHistoryDisconnected"
                      : historyError(account.error)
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
        {desktopPages && account.hasNextPage && (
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
              setShowPartialDesktop(true);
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
            photoFirst={agent === "doubaowork"}
            messages={msgs}
            term={term}
            index={i + offset}
            model={agentName(t, agent)}
          />
        ))}
        {messages === localMessages && detail.hasNextPage && !changed && (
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
