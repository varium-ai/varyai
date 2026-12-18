import type { ReactNode } from "react";
import { getAgentManifest } from "@/config/appConfig";
import type { AppId } from "@/lib/api/types";
import type { CodexProxyIssue } from "@/lib/api/agentConnections";
import { hasAgentRewards, type RewardApp } from "@/lib/api/agent-rewards";
import { CodexProxyWarning } from "./CodexProxyWarning";
import { WorkBuddyCheckinPanel } from "@/components/WorkBuddyCheckinPanel";
import { DoubaoWorkCheckinPanel } from "@/components/DoubaoWorkCheckinPanel";
import { AgentRewardsPanel } from "@/components/AgentRewardsPanel";

export type AgentExtensionId =
  | "codex-proxy-diagnostic"
  | "workbuddy-checkin"
  | "doubao-checkin"
  | "agent-rewards"
  | "default-model-unsupported";

const FALLBACK_AGENT_EXTENSIONS: Partial<
  Record<AppId, readonly AgentExtensionId[]>
> = {
  codex: ["codex-proxy-diagnostic"],
  workbuddy: ["workbuddy-checkin"],
  doubaowork: ["doubao-checkin"],
  qoder: ["agent-rewards"],
  trae: ["agent-rewards"],
  zcode: ["agent-rewards", "default-model-unsupported"],
};

export function hasAgentExtension(
  app: AppId | null,
  extensionId: AgentExtensionId,
): boolean {
  if (!app) return false;
  const manifest = getAgentManifest(app);
  if (manifest?.extensions) {
    return manifest.extensions.includes(extensionId);
  }
  return FALLBACK_AGENT_EXTENSIONS[app]?.includes(extensionId) ?? false;
}

export function hasDirectoryRewardsExtension(app: AppId): app is RewardApp {
  return (
    app !== "zcode" &&
    hasAgentExtension(app, "agent-rewards") &&
    hasAgentRewards(app)
  );
}

export function hasAgentCheckinDrawer(app: AppId): boolean {
  return (
    hasAgentExtension(app, "workbuddy-checkin") ||
    hasAgentExtension(app, "doubao-checkin") ||
    hasDirectoryRewardsExtension(app)
  );
}

export interface AgentRowStatusContext {
  app: AppId;
  gatewayKey: string;
  codexProxyDiagnosticEnabled: boolean;
  busy: boolean;
  suspended: boolean;
  onCodexIssueChange: (issue: CodexProxyIssue | null) => void;
  onDisconnectCodex: () => void;
}

export interface AgentCheckinDrawerContext {
  app: AppId;
  workbuddyAccountId: string | null;
  onWorkbuddyAccountChange: (id: string | null) => void;
  doubaoAccountId: string | null;
  onDoubaoAccountChange: (id: string | null) => void;
}

export interface AgentUiExtensionDefinition {
  extensionId: AgentExtensionId;
  renderRowStatus?: (ctx: AgentRowStatusContext) => ReactNode;
  renderCheckinDrawer?: (ctx: AgentCheckinDrawerContext) => ReactNode;
}

export const AGENT_UI_EXTENSIONS: readonly AgentUiExtensionDefinition[] = [
  {
    extensionId: "codex-proxy-diagnostic",
    renderRowStatus: (ctx) => (
      <CodexProxyWarning
        key={ctx.gatewayKey}
        enabled={ctx.codexProxyDiagnosticEnabled}
        busy={ctx.busy}
        suspended={ctx.suspended}
        onIssueChange={ctx.onCodexIssueChange}
        onDisconnect={ctx.onDisconnectCodex}
      />
    ),
  },
  {
    extensionId: "workbuddy-checkin",
    renderCheckinDrawer: (ctx) => (
      <WorkBuddyCheckinPanel
        embedded
        selectedAccountId={ctx.workbuddyAccountId}
        onSelectedAccountChange={ctx.onWorkbuddyAccountChange}
      />
    ),
  },
  {
    extensionId: "doubao-checkin",
    renderCheckinDrawer: (ctx) => (
      <DoubaoWorkCheckinPanel
        embedded
        selectedAccountId={ctx.doubaoAccountId}
        onSelectedAccountChange={ctx.onDoubaoAccountChange}
      />
    ),
  },
  {
    extensionId: "agent-rewards",
    renderCheckinDrawer: (ctx) =>
      hasDirectoryRewardsExtension(ctx.app) && hasAgentRewards(ctx.app) ? (
        <AgentRewardsPanel app={ctx.app} embedded />
      ) : null,
  },
];

export function AgentRowStatusExtension(ctx: AgentRowStatusContext) {
  const nodes = AGENT_UI_EXTENSIONS.filter(
    (entry) =>
      entry.renderRowStatus && hasAgentExtension(ctx.app, entry.extensionId),
  ).map((entry) => entry.renderRowStatus?.(ctx));
  return nodes.length > 0 ? <>{nodes}</> : null;
}

export function AgentCheckinDrawerExtension(ctx: AgentCheckinDrawerContext) {
  for (const entry of AGENT_UI_EXTENSIONS) {
    if (
      entry.renderCheckinDrawer &&
      hasAgentExtension(ctx.app, entry.extensionId)
    ) {
      const rendered = entry.renderCheckinDrawer(ctx);
      if (rendered !== null && rendered !== undefined) {
        return <>{rendered}</>;
      }
    }
  }
  return null;
}
