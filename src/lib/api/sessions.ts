import { invoke } from "@tauri-apps/api/core";
import type { AppId } from "./types";
import type { SessionMessage, SessionMeta } from "@/types";

export interface DeleteSessionOptions {
  providerId: string;
  sessionId: string;
  sourcePath: string;
}

export interface DeleteSessionResult extends DeleteSessionOptions {
  success: boolean;
  error?: string;
}

export const sessionsApi = {
  async list(): Promise<SessionMeta[]> {
    return await invoke("list_sessions");
  },

  async getMessages(
    providerId: string,
    sourcePath: string,
  ): Promise<SessionMessage[]> {
    return await invoke("get_session_messages", { providerId, sourcePath });
  },

  async delete(options: DeleteSessionOptions): Promise<boolean> {
    const { providerId, sessionId, sourcePath } = options;
    return await invoke("delete_session", {
      providerId,
      sessionId,
      sourcePath,
    });
  },

  async deleteMany(
    items: DeleteSessionOptions[],
  ): Promise<DeleteSessionResult[]> {
    return await invoke("delete_sessions", { items });
  },

  async launchTerminal(options: {
    command: string;
    cwd?: string | null;
    customConfig?: string | null;
  }): Promise<boolean> {
    const { command, cwd, customConfig } = options;
    return await invoke("launch_session_terminal", {
      command,
      cwd,
      customConfig,
    });
  },
};

const historyLaunchAgents = [
  "codex",
  "claude",
  "opencode",
  "grok",
  "pi",
  "omp",
] as const;
export type HistoryTargetAgent = (typeof historyLaunchAgents)[number];
export type HistoryAgent =
  | Exclude<AppId, "grokbuild" | "glm">
  | HistoryTargetAgent;

export function canContinueHistory(
  agent: HistoryAgent,
): agent is HistoryTargetAgent {
  return historyLaunchAgents.some((id) => id === agent);
}
export interface HistoryTarget {
  agent: HistoryTargetAgent;
  home: string;
  scope: string;
  cliAvailable: boolean;
}
export interface HistoryAccess {
  agent: HistoryAgent;
  home: string | null;
  scope: string | null;
  granted: boolean;
  hasSavedGrant: boolean;
  globalEnabled?: boolean;
}

export const historyAccessApi = {
  list: () => invoke<HistoryAccess[]>("list_session_history_access"),
  setGlobal: (mode: "on" | "off" | "restore") =>
    invoke<void>("set_global_session_history_access", { mode }),
  set: (agent: HistoryAgent, scope: string | null) =>
    invoke<void>("set_session_history_access", { agent, scope }),
};

export type HistorySearch = { text: string; project: string | null };
export type HistoryRef = { agent: HistoryAgent; key: string };
export type HistoryUsageBreakdown = {
  kind: "main" | "subagent" | "auxiliary" | "unclassified";
  requests: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheCreationTokens: number;
  costUsd?: string | null;
};
export type HistoryMetrics = {
  totalTokens?: number | null;
  usageBreakdown?: HistoryUsageBreakdown[];
  inputTokens?: number | null;
  outputTokens?: number | null;
  cacheReadTokens?: number | null;
  cacheCreationTokens?: number | null;
  cacheHitRate?: number | null;
  cacheSavedUsd?: string | null;
  redactions?: number;
};
export type HistoryCostStatus = "complete" | "partial" | "estimated" | "free";
export type HistoryModelCost = {
  model: string;
  costUsd?: string | null;
  costStatus?: HistoryCostStatus | null;
};
export type HistoryRoute = {
  provider?: string | null;
  model: string;
  models?: string[];
  costUsd?: string | null;
  costStatus?: HistoryCostStatus | null;
  modelCosts?: HistoryModelCost[];
  metrics?: HistoryMetrics;
};
export type HistoryRow = {
  models?: string[];
  cleanupEffect?: HistoryCleanupEffect;
  modelGateway?: string | null;
  provider?: string | null;
  metrics?: HistoryMetrics;
  model?: string | null;
  costUsd?: string | null;
  costStatus?: HistoryCostStatus | null;
  modelCosts?: HistoryModelCost[];
  costCredits?: string | null;
  matchKey?: string | null;
  extraMatchKeys?: string[];
  reference: HistoryRef;
  title: string | null;
  project: string | null;
  updated: number;
  archived: boolean;
  nativeId: string;
  trashable?: boolean;
};
export type HistoryStep =
  | { kind: "elapsed"; seconds: number }
  | { kind: "fileRead"; file: string; failed: boolean }
  | { kind: "thinking" }
  | { kind: "progress"; text: string }
  | {
      kind: "toolCall";
      name: string;
      callIndex?: number;
      detail?: string;
      command?: string;
    }
  | {
      kind: "toolResult";
      name: string;
      failed: boolean;
      callIndex?: number;
      output?: string;
    };

export type HistoryDetail = {
  bodyUnavailable?: string | null;
  targets: HistoryTarget[];
  originalScope?: string | null;
  desktopAvailable: boolean;
  terminals: string[];
  commandPreview: string | null;
  messages: {
    role: string;
    text: string;
    images: number;
    imageUrls?: string[];
    steps?: HistoryStep[];
  }[];
  next: number | null;
  complete: boolean;
  handoffUnavailable?: string | null;
  continuationRevision?: string;
  turnCount?: number | null;
  revision: string;
  project: string | null;
};
export const nativeHistoryApi = {
  observations: () =>
    invoke<
      (HistoryRoute & {
        agent: HistoryAgent;
        key: string;
        models?: string[];
        costUsd?: string | null;
        costStatus?: HistoryCostStatus | null;
        modelCosts?: HistoryModelCost[];
        updated: number;
      })[]
    >("recent_history_observations"),
  list: (agent: HistoryAgent, offset: number, search?: HistorySearch) =>
    invoke<{ rows: HistoryRow[]; next: number | null; partial: boolean }>(
      "list_native_history",
      search ? { agent, offset, search } : { agent, offset },
    ),
  readDoubaoAccount: (reference: HistoryRef, cursor: string | null = null) =>
    invoke<{
      messages: HistoryDetail["messages"];
      next: string | null;
      complete: boolean;
      preserved?: boolean;
    }>("read_doubao_account_history", {
      reference,
      cursor,
    }),
  read: (reference: HistoryRef, offset: number) =>
    invoke<HistoryDetail>("read_native_history", { reference, offset }),
  resumeCommand: async (
    reference: HistoryRef,
    revision: string,
    scope: string,
  ) => {
    if (!canContinueHistory(reference.agent)) throw "sessionHistory.readOnly";
    return (
      await continueHistory({
        reference,
        target: reference.agent,
        revision,
        targetScope: scope,
        open: false,
      })
    ).command;
  },
  act: continueHistory,
};

async function continueHistory(action: {
  reference: HistoryRef;
  revision: string;
  target: HistoryTargetAgent;
  targetScope: string;
  open: boolean;
  terminal?: string;
  desktop?: boolean;
  allowPartial?: boolean;
}) {
  if (
    !canContinueHistory(action.reference.agent) ||
    !canContinueHistory(action.target)
  )
    throw "sessionHistory.readOnly";
  if (
    action.desktop &&
    (action.reference.agent !== "codex" || action.target !== "codex")
  )
    throw "sessionHistory.originalUnavailable";
  return invoke<{ command: string; id: string; opened: boolean }>(
    "continue_native_history",
    { action },
  );
}

export type HistoryTrashEntry = {
  workbuddyToken?: string;
  nativeReference?: HistoryRef;
  cleanupEffect?: HistoryCleanupEffect;
  reference: HistoryRef;
  title: string | null;
  project: string | null;
  deletedAt: number;
};
export type HistoryCleanupEffect =
  | "nativeRecycle"
  | "nativeArchive"
  | "workbuddyDeferred"
  | "varyOnly"
  | "unsupported";
export const historyTrashApi = {
  list: (agent: HistoryAgent) =>
    invoke<{
      entries: HistoryTrashEntry[];
      hiddenMatchKeys: string[];
      hiddenThrough?: Record<string, number>;
    }>("native_history_trash_list", { agent }),
  move: (agent: HistoryAgent, references: HistoryRef[]) =>
    invoke<void>("native_history_trash_move", { agent, references }),
  restore: (reference: HistoryRef) =>
    invoke<void>("native_history_trash_restore", { reference }),
  purge: (reference: HistoryRef, workbuddyToken?: string) =>
    invoke<void>("native_history_trash_purge", { reference, workbuddyToken }),
  short: (agent: HistoryAgent, references: HistoryRef[]) =>
    invoke<HistoryRef[] | { matches: HistoryRef[]; skippedUnverified: number }>(
      "native_history_short_sessions",
      {
        agent,
        references,
      },
    ),
};
