import { invoke } from "@tauri-apps/api/core";
import type { HistoryAgent } from "@/lib/api/sessions";

export interface GatewayHistoryRef {
  agent: HistoryAgent;
  key: string;
  /** Last observed request start, in Unix milliseconds. */
  updated: number;
}

export interface GatewayTrashEntry extends GatewayHistoryRef {
  /** Unix seconds, matching the native recycle bin. */
  deletedAt: number;
}

export const gatewayTrashApi = {
  list: () =>
    invoke<{ entries: GatewayTrashEntry[]; expiredCount: number }>(
      "gateway_history_trash_list",
    ),
  move: (references: GatewayHistoryRef[]) =>
    invoke<void>("gateway_history_trash_move", { references }),
  restore: ({ agent, key, updated }: GatewayHistoryRef) =>
    invoke<void>("gateway_history_trash_restore", {
      reference: { agent, key, updated },
    }),
  clearExpired: () => invoke<void>("gateway_history_trash_clear_expired"),
};
