import { invoke } from "@tauri-apps/api/core";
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

export type HistoryAgent = "codex" | "claude";
export interface HistoryAccess {
  agent: HistoryAgent;
  home: string | null;
  scope: string | null;
  granted: boolean;
  hasSavedGrant: boolean;
}

export const historyAccessApi = {
  list: () => invoke<HistoryAccess[]>("list_session_history_access"),
  set: (agent: HistoryAgent, scope: string | null) =>
    invoke<void>("set_session_history_access", { agent, scope }),
};

export type HistoryRef = { agent: HistoryAgent; key: string };
export type HistoryRow = {
  matchKey?: string | null;
  reference: HistoryRef;
  title: string;
  project: string | null;
  updated: number;
  archived: boolean;
  nativeId: string;
};
export type HistoryDetail = {
  messages: { role: string; text: string; images: number }[];
  next: number | null;
  complete: boolean;
  revision: string;
  project: string | null;
};
export const nativeHistoryApi = {
  observations: () =>
    invoke<
      { agent: HistoryAgent; key: string; model: string; updated: number }[]
    >("recent_history_observations"),
  list: (agent: HistoryAgent, offset: number) =>
    invoke<{ rows: HistoryRow[]; next: number | null; partial: boolean }>(
      "list_native_history",
      { agent, offset },
    ),
  read: (reference: HistoryRef, offset: number) =>
    invoke<HistoryDetail>("read_native_history", { reference, offset }),
  act: (action: {
    reference: HistoryRef;
    revision: string;
    target: HistoryAgent;
    targetScope: string;
    open: boolean;
  }) =>
    invoke<{ command: string; id: string; opened: boolean }>(
      "continue_native_history",
      { action },
    ),
};
