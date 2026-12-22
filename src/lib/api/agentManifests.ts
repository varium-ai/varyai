import { invoke } from "@tauri-apps/api/core";

export type AgentLifecycle = "active" | "historyOnly" | "legacyReadOnly";

export type IntegrationKind =
  | "localProxySwitch"
  | "configProjection"
  | "managedBridge"
  | "auditOnly"
  | "none";

export type ConfigWriteMode = "switch" | "additive" | "none";

export type ModelControlMode =
  | "configField"
  | "desktopHelper"
  | "bridgeCatalog"
  | "unsupported";

export type TrashEffectKind =
  | "nativeRecycle"
  | "nativeArchive"
  | "deferredBridge"
  | "varyOnly"
  | "unsupported";

export interface AgentCapabilities {
  integration: IntegrationKind;
  configWriteMode: ConfigWriteMode;
  defaultModel: ModelControlMode;
  trashDefault: TrashEffectKind;
  localProxy: boolean;
  takeover: boolean;
  routingSwitch: boolean;
  sharedCatalog: boolean;
  mcp: boolean;
  skills: boolean;
  historyRead: boolean;
  desktopRestart: boolean;
  managedAgentApp: boolean;
  defaultVisible: boolean;
}

export interface AgentManifestGateway {
  gatewayId: string;
  supportsSharedRoute: boolean;
  dedicatedProxy: boolean;
  sessionLabelPrefix?: string;
  securityDisplayPrefix?: string;
}

export interface AgentManifest {
  id: string;
  aliases: string[];
  lifecycle: AgentLifecycle;
  family?: string;
  capabilities: AgentCapabilities;
  supportsDesktopRestart: boolean;
  usesLoopbackLaunchArgs: boolean;
  gateway: AgentManifestGateway;
  extensions?: string[];
}

export const agentManifestsApi = {
  list: () => invoke<AgentManifest[]>("get_agent_manifests"),
};

export function findAgentManifest(
  manifests: readonly AgentManifest[],
  idOrAlias: string,
): AgentManifest | undefined {
  const normalized = idOrAlias.trim().toLowerCase();
  return manifests.find(
    (manifest) =>
      manifest.id === normalized || manifest.aliases.includes(normalized),
  );
}

export function selectActiveAgentIds(
  manifests: readonly AgentManifest[],
): string[] {
  return manifests
    .filter((manifest) => manifest.lifecycle === "active")
    .map((manifest) => manifest.id);
}

export function selectProxyAgentIds(
  manifests: readonly AgentManifest[],
): string[] {
  return manifests
    .filter((manifest) => manifest.capabilities.localProxy)
    .map((manifest) => manifest.id);
}

export function selectTakeoverAgentIds(
  manifests: readonly AgentManifest[],
): string[] {
  return manifests
    .filter((manifest) => manifest.capabilities.takeover)
    .map((manifest) => manifest.id);
}

export function selectRoutingAgentIds(
  manifests: readonly AgentManifest[],
): string[] {
  return manifests
    .filter((manifest) => manifest.capabilities.routingSwitch)
    .map((manifest) => manifest.id);
}

export function selectAdditiveAgentIds(
  manifests: readonly AgentManifest[],
): string[] {
  return manifests
    .filter(
      (manifest) =>
        manifest.lifecycle === "active" &&
        manifest.capabilities.configWriteMode === "additive",
    )
    .map((manifest) => manifest.id);
}

export function selectMcpAgentIds(
  manifests: readonly AgentManifest[],
): string[] {
  return manifests
    .filter((manifest) => manifest.capabilities.mcp)
    .map((manifest) => manifest.id);
}

export function selectSkillsAgentIds(
  manifests: readonly AgentManifest[],
): string[] {
  return manifests
    .filter((manifest) => manifest.capabilities.skills)
    .map((manifest) => manifest.id);
}

export function selectManagedAgentAppIds(
  manifests: readonly AgentManifest[],
): string[] {
  return manifests
    .filter((manifest) => manifest.capabilities.managedAgentApp)
    .map((manifest) => manifest.id);
}
