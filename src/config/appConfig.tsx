import React from "react";
import type { TFunction } from "i18next";
import type { AppId } from "@/lib/api/types";
import {
  findAgentManifest,
  selectAdditiveAgentIds,
  selectManagedAgentAppIds,
  selectMcpAgentIds,
  selectProxyAgentIds,
  selectRoutingAgentIds,
  selectSkillsAgentIds,
  selectTakeoverAgentIds,
  type AgentManifest,
} from "@/lib/api/agentManifests";
import type { VisibleApps } from "@/types";
import {
  ClaudeIcon,
  CodexIcon,
  GeminiIcon,
  OpenClawIcon,
} from "@/components/BrandIcons";
import { ProviderIcon } from "@/components/ProviderIcon";

export interface AppConfig {
  label: string;
  icon: React.ReactNode;
  activeClass: string;
  badgeClass: string;
}

export const APP_ICON_NAME: Record<AppId, string> = {
  claude: "claude-code",
  "claude-desktop": "claude",
  codex: "openai",
  gemini: "gemini",
  grokbuild: "grok",
  opencode: "opencode",
  openclaw: "openclaw",
  hermes: "hermes",
  pi: "pi",
  workbuddy: "workbuddy",
  "workbuddy-ai": "workbuddy",
  qoder: "qoder",
  doubaowork: "doubaowork",
  trae: "trae",
  "trae-intl": "trae-intl",
  kimi: "kimi-code",
  qwen: "qwen-code",
  zcode: "zcode",
  "deepseek-harness": "deepseek",
  glm: "chatglm",

  t3code: "t3code",
  bosagent: "bosagent",
};

export const APP_IDS: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
  "pi",
  "workbuddy",
  "workbuddy-ai",
  "qoder",
  "doubaowork",
  "trae",
  "trae-intl",
  "kimi",
  "qwen",
  "zcode",
  "deepseek-harness",
  "glm",

  "t3code",
  "bosagent",
];

// Keep the GLM ID for existing data and proxy records, outside Agent management.
export const MANAGED_APP_IDS: AppId[] = APP_IDS.filter((app) => app !== "glm");

export const DEFAULT_VISIBLE_APPS: VisibleApps = {
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
  pi: true,
  workbuddy: false,
  "workbuddy-ai": false,
  qoder: false,
  doubaowork: false,
  trae: false,
  "trae-intl": false,
  kimi: false,
  qwen: false,
  zcode: false,
  "deepseek-harness": false,
  glm: false,

  t3code: false,
  bosagent: false,
};

/** App IDs shown in Skills panels. */
export const SKILLS_APP_IDS: Exclude<
  AppId,
  | "claude-desktop"
  | "openclaw"
  | "workbuddy"
  | "workbuddy-ai"
  | "qoder"
  | "doubaowork"
  | "trae"
  | "trae-intl"
  | "kimi"
  | "qwen"
  | "zcode"
  | "deepseek-harness"
  | "glm"
  | "bosagent"
  | "t3code"
>[] = ["claude", "codex", "gemini", "grokbuild", "opencode", "hermes", "pi"];

export type ProxyAppId = Extract<
  AppId,
  "claude" | "codex" | "gemini" | "grokbuild"
>;

/** Apps with a complete local gateway + failover data plane. */
export const PROXY_APP_IDS: ProxyAppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
];

/** Apps whose native configuration can be routed through the local gateway. */
export const TAKEOVER_APP_IDS = [
  ...PROXY_APP_IDS,
  "claude-desktop",
  "workbuddy",
  "workbuddy-ai",
  "qoder",
  "doubaowork",
  "trae",
  "trae-intl",
  "kimi",
  "qwen",
  "zcode",
  "deepseek-harness",
] as const;

/** Applications controlled by the settings routing switches, including Pi's custom provider. */
export const ROUTING_APP_IDS = [...TAKEOVER_APP_IDS, "pi"] as const;

const FALLBACK_MANAGED_AGENT_APPS = [
  "trae",
  "trae-intl",
  "kimi",
  "qwen",
  "zcode",
] as const;

let loadedAgentManifests: readonly AgentManifest[] | null = null;

/** Hydrate runtime capability predicates from backend `get_agent_manifests`. */
export function applyAgentManifests(manifests: readonly AgentManifest[]): void {
  if (manifests.length === 0) {
    return;
  }
  loadedAgentManifests = manifests;
}

/** Clear hydrated backend manifests (restoring compile-time fallback sets). */
export function resetAgentManifests(): void {
  loadedAgentManifests = null;
}

export function getLoadedAgentManifests(): readonly AgentManifest[] | null {
  return loadedAgentManifests;
}

export function getAgentManifest(appId: string): AgentManifest | undefined {
  if (!loadedAgentManifests) {
    return undefined;
  }
  return findAgentManifest(loadedAgentManifests, appId);
}

export interface AgentCapabilitySets {
  proxy: readonly string[];
  takeover: readonly string[];
  routing: readonly string[];
  additive: readonly string[];
  mcp: readonly string[];
  skills: readonly string[];
  managedAgentApps: readonly string[];
}

export function getAgentCapabilitySets(
  manifests?: readonly AgentManifest[] | null,
): AgentCapabilitySets {
  const source =
    manifests && manifests.length > 0 ? manifests : loadedAgentManifests;
  if (!source) {
    return {
      proxy: PROXY_APP_IDS,
      takeover: TAKEOVER_APP_IDS,
      routing: ROUTING_APP_IDS,
      additive: ADDITIVE_APP_IDS,
      mcp: MCP_APP_IDS,
      skills: SKILLS_APP_IDS,
      managedAgentApps: FALLBACK_MANAGED_AGENT_APPS,
    };
  }
  return {
    proxy: selectProxyAgentIds(source),
    takeover: selectTakeoverAgentIds(source),
    routing: selectRoutingAgentIds(source),
    additive: selectAdditiveAgentIds(source),
    mcp: selectMcpAgentIds(source),
    skills: selectSkillsAgentIds(source),
    managedAgentApps: selectManagedAgentAppIds(source),
  };
}

export function isRoutingAppId(
  appId: string,
): appId is (typeof ROUTING_APP_IDS)[number] {
  if (loadedAgentManifests) {
    return (
      findAgentManifest(loadedAgentManifests, appId)?.capabilities
        .routingSwitch ?? false
    );
  }
  return (ROUTING_APP_IDS as readonly string[]).includes(appId);
}

export function isTakeoverAppId(
  appId: string,
): appId is (typeof TAKEOVER_APP_IDS)[number] {
  if (loadedAgentManifests) {
    return (
      findAgentManifest(loadedAgentManifests, appId)?.capabilities.takeover ??
      false
    );
  }
  return (TAKEOVER_APP_IDS as readonly string[]).includes(appId);
}

export function isProxyAppId(appId: string): appId is ProxyAppId {
  if (loadedAgentManifests) {
    return (
      findAgentManifest(loadedAgentManifests, appId)?.capabilities.localProxy ??
      false
    );
  }
  return (PROXY_APP_IDS as string[]).includes(appId);
}

export function isSkillsAppId(
  appId: string,
): appId is (typeof SKILLS_APP_IDS)[number] {
  if (loadedAgentManifests) {
    return (
      findAgentManifest(loadedAgentManifests, appId)?.capabilities.skills ??
      false
    );
  }
  return (SKILLS_APP_IDS as readonly string[]).includes(appId);
}

export function isDesktopRestartAppId(appId: string): boolean {
  if (loadedAgentManifests) {
    return (
      findAgentManifest(loadedAgentManifests, appId)?.supportsDesktopRestart ??
      false
    );
  }
  return [
    "claude-desktop",
    "codex",
    "hermes",
    "workbuddy",
    "workbuddy-ai",
    "qoder",
    "doubaowork",
    "trae",
    "trae-intl",
    "kimi",
    "zcode",
    "deepseek-harness",
    "t3code",
    "bosagent",
  ].includes(appId);
}

export type AdditiveAppId = Extract<
  AppId,
  | "opencode"
  | "openclaw"
  | "hermes"
  | "pi"
  | "workbuddy"
  | "workbuddy-ai"
  | "qoder"
  | "trae"
  | "trae-intl"
  | "kimi"
  | "qwen"
  | "zcode"
  | "deepseek-harness"
>;

export const ADDITIVE_APP_IDS: AdditiveAppId[] = [
  "opencode",
  "openclaw",
  "hermes",
  "pi",
  "workbuddy",
  "workbuddy-ai",
  "qoder",
  "trae",
  "trae-intl",
  "kimi",
  "qwen",
  "zcode",
  "deepseek-harness",
];

export function isAdditiveAppId(appId: string): appId is AdditiveAppId {
  if (loadedAgentManifests) {
    const manifest = findAgentManifest(loadedAgentManifests, appId);
    return (
      manifest?.lifecycle === "active" &&
      manifest.capabilities.configWriteMode === "additive"
    );
  }
  return (ADDITIVE_APP_IDS as string[]).includes(appId);
}

/** Pi has no native MCP registry; do not manufacture a disabled mirror. */
export type McpAppId = Exclude<
  AppId,
  | "claude-desktop"
  | "openclaw"
  | "pi"
  | "workbuddy"
  | "workbuddy-ai"
  | "qoder"
  | "doubaowork"
  | "trae"
  | "trae-intl"
  | "kimi"
  | "qwen"
  | "zcode"
  | "deepseek-harness"
  | "glm"
  | "bosagent"
  | "t3code"
>;
export const MCP_APP_IDS: McpAppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "hermes",
];

export function isMcpAppId(appId: string): appId is McpAppId {
  if (loadedAgentManifests) {
    return (
      findAgentManifest(loadedAgentManifests, appId)?.capabilities.mcp ?? false
    );
  }
  return (MCP_APP_IDS as string[]).includes(appId);
}

export const APP_ICON_MAP: Record<AppId, AppConfig> = {
  bosagent: {
    label: "BosAgent",
    icon: <ProviderIcon icon="bosagent" name="BosAgent" size={14} />,
    activeClass: "bg-sky-500/10 text-sky-600",
    badgeClass: "bg-sky-500/10 text-sky-700",
  },
  t3code: {
    label: "T3 Code",
    icon: <ProviderIcon icon="t3code" name="T3 Code" size={14} />,
    activeClass: "bg-sky-500/10 text-sky-600",
    badgeClass: "bg-sky-500/10 text-sky-700",
  },

  claude: {
    label: "Claude Code",
    icon: (
      <ProviderIcon icon={APP_ICON_NAME.claude} name="Claude Code" size={14} />
    ),
    activeClass:
      "bg-orange-500/10 ring-1 ring-orange-500/20 hover:bg-orange-500/20 text-orange-600 dark:text-orange-400",
    badgeClass:
      "bg-orange-500/10 text-orange-700 dark:text-orange-300 hover:bg-orange-500/20 border-0 gap-1.5",
  },
  "claude-desktop": {
    label: "Claude Desktop",
    icon: <ClaudeIcon size={14} />,
    activeClass:
      "bg-amber-500/10 ring-1 ring-amber-500/20 hover:bg-amber-500/20 text-amber-700 dark:text-amber-300",
    badgeClass:
      "bg-amber-500/10 text-amber-700 dark:text-amber-300 hover:bg-amber-500/20 border-0 gap-1.5",
  },
  codex: {
    label: "Codex",
    icon: <CodexIcon size={14} />,
    activeClass:
      "bg-green-500/10 ring-1 ring-green-500/20 hover:bg-green-500/20 text-green-600 dark:text-green-400",
    badgeClass:
      "bg-green-500/10 text-green-700 dark:text-green-300 hover:bg-green-500/20 border-0 gap-1.5",
  },
  gemini: {
    label: "Gemini",
    icon: <GeminiIcon size={14} />,
    activeClass:
      "bg-blue-500/10 ring-1 ring-blue-500/20 hover:bg-blue-500/20 text-blue-600 dark:text-blue-400",
    badgeClass:
      "bg-blue-500/10 text-blue-700 dark:text-blue-300 hover:bg-blue-500/20 border-0 gap-1.5",
  },
  grokbuild: {
    label: "Grok Build",
    icon: (
      <ProviderIcon
        icon="grok"
        name="Grok Build"
        size={14}
        showFallback={false}
      />
    ),
    activeClass:
      "bg-cyan-500/10 ring-1 ring-cyan-500/20 hover:bg-cyan-500/20 text-cyan-700 dark:text-cyan-300",
    badgeClass:
      "bg-cyan-500/10 text-cyan-700 dark:text-cyan-300 hover:bg-cyan-500/20 border-0 gap-1.5",
  },
  opencode: {
    label: "OpenCode",
    icon: (
      <ProviderIcon
        icon="opencode"
        name="OpenCode"
        size={14}
        showFallback={false}
      />
    ),
    activeClass:
      "bg-indigo-500/10 ring-1 ring-indigo-500/20 hover:bg-indigo-500/20 text-indigo-600 dark:text-indigo-400",
    badgeClass:
      "bg-indigo-500/10 text-indigo-700 dark:text-indigo-300 hover:bg-indigo-500/20 border-0 gap-1.5",
  },
  openclaw: {
    label: "OpenClaw",
    icon: <OpenClawIcon size={14} />,
    activeClass:
      "bg-rose-500/10 ring-1 ring-rose-500/20 hover:bg-rose-500/20 text-rose-600 dark:text-rose-400",
    badgeClass:
      "bg-rose-500/10 text-rose-700 dark:text-rose-300 hover:bg-rose-500/20 border-0 gap-1.5",
  },
  hermes: {
    label: "Hermes",
    icon: (
      <ProviderIcon
        icon="hermes"
        name="Hermes"
        size={14}
        showFallback={false}
      />
    ),
    activeClass:
      "bg-violet-500/10 ring-1 ring-violet-500/20 hover:bg-violet-500/20 text-violet-600 dark:text-violet-400",
    badgeClass:
      "bg-violet-500/10 text-violet-700 dark:text-violet-300 hover:bg-violet-500/20 border-0 gap-1.5",
  },
  doubaowork: {
    label: "豆包工作",
    icon: (
      <ProviderIcon
        icon={APP_ICON_NAME.doubaowork}
        name="Doubao Work"
        size={14}
      />
    ),
    activeClass: "bg-blue-500/10 ring-1 ring-blue-500/20 text-blue-600",
    badgeClass: "bg-blue-500/10 text-blue-700 border-0 gap-1.5",
  },
  trae: {
    label: "TRAE CN",
    icon: <ProviderIcon icon={APP_ICON_NAME.trae} name="TRAE CN" size={14} />,
    activeClass: "bg-sky-500/10 text-sky-600",
    badgeClass: "bg-sky-500/10 text-sky-700",
  },
  "trae-intl": {
    label: "TRAE International",
    icon: (
      <ProviderIcon
        icon={APP_ICON_NAME["trae-intl"]}
        name="TRAE International"
        size={14}
      />
    ),
    activeClass: "bg-sky-500/10 text-sky-600",
    badgeClass: "bg-sky-500/10 text-sky-700",
  },
  kimi: {
    label: "Kimi Code",
    icon: <ProviderIcon icon={APP_ICON_NAME.kimi} name="Kimi Code" size={14} />,
    activeClass: "bg-sky-500/10 text-sky-600",
    badgeClass: "bg-sky-500/10 text-sky-700",
  },
  qwen: {
    label: "Qwen Code",
    icon: <ProviderIcon icon={APP_ICON_NAME.qwen} name="Qwen Code" size={14} />,
    activeClass: "bg-sky-500/10 text-sky-600",
    badgeClass: "bg-sky-500/10 text-sky-700",
  },
  "deepseek-harness": {
    label: "DeepSeek Harness",
    icon: <ProviderIcon icon="deepseek" name="DeepSeek Harness" size={14} />,
    activeClass: "bg-sky-500/10 text-sky-600",
    badgeClass: "bg-sky-500/10 text-sky-700",
  },
  zcode: {
    label: "ZCode",
    icon: <ProviderIcon icon={APP_ICON_NAME.zcode} name="ZCode" size={14} />,
    activeClass: "bg-sky-500/10 text-sky-600",
    badgeClass: "bg-sky-500/10 text-sky-700",
  },
  qoder: {
    label: "Qoder CN",
    icon: <ProviderIcon icon={APP_ICON_NAME.qoder} name="Qoder CN" size={14} />,
    activeClass: "bg-sky-500/10 text-sky-600 dark:text-sky-400",
    badgeClass: "bg-sky-500/10 text-sky-700 dark:text-sky-300 border-0 gap-1.5",
  },
  workbuddy: {
    label: "WorkBuddy China",
    icon: (
      <ProviderIcon
        icon={APP_ICON_NAME.workbuddy}
        name="WorkBuddy China"
        size={14}
      />
    ),
    activeClass:
      "bg-sky-500/10 ring-1 ring-sky-500/20 hover:bg-sky-500/20 text-sky-600 dark:text-sky-400",
    badgeClass:
      "bg-sky-500/10 text-sky-700 dark:text-sky-300 hover:bg-sky-500/20 border-0 gap-1.5",
  },
  "workbuddy-ai": {
    label: "WorkBuddy AI",
    icon: (
      <ProviderIcon
        icon={APP_ICON_NAME["workbuddy-ai"]}
        name="WorkBuddy AI"
        size={14}
      />
    ),
    activeClass:
      "bg-sky-500/10 ring-1 ring-sky-500/20 hover:bg-sky-500/20 text-sky-600 dark:text-sky-400",
    badgeClass:
      "bg-sky-500/10 text-sky-700 dark:text-sky-300 hover:bg-sky-500/20 border-0 gap-1.5",
  },
  glm: {
    label: "GLM",
    icon: <ProviderIcon icon={APP_ICON_NAME.glm} name="GLM" size={14} />,
    activeClass:
      "bg-sky-500/10 ring-1 ring-sky-500/20 hover:bg-sky-500/20 text-sky-600 dark:text-sky-400",
    badgeClass:
      "bg-sky-500/10 text-sky-700 dark:text-sky-300 hover:bg-sky-500/20 border-0 gap-1.5",
  },
  pi: {
    label: "Pi",
    icon: <ProviderIcon icon="pi" name="Pi" size={14} showFallback={false} />,
    activeClass:
      "bg-fuchsia-500/10 ring-1 ring-fuchsia-500/20 hover:bg-fuchsia-500/20 text-fuchsia-600 dark:text-fuchsia-400",
    badgeClass:
      "bg-fuchsia-500/10 text-fuchsia-700 dark:text-fuchsia-300 hover:bg-fuchsia-500/20 border-0 gap-1.5",
  },
};

export function getAppLabel(appId: string): string {
  const canonical =
    (loadedAgentManifests
      ? findAgentManifest(loadedAgentManifests, appId)?.id
      : undefined) ?? (appId === "claude_code" ? "claude" : appId);
  return APP_ICON_MAP[canonical as AppId]?.label ?? appId;
}

export function getWorkspaceAgentLabel(t: TFunction, app: AppId): string {
  return app === "claude" ? "Claude Code" : t(`apps.${app}`);
}

export function isManagedAgentApp(app: string): boolean {
  if (loadedAgentManifests) {
    return (
      findAgentManifest(loadedAgentManifests, app)?.capabilities
        .managedAgentApp ?? false
    );
  }
  return (FALLBACK_MANAGED_AGENT_APPS as readonly string[]).includes(app);
}
