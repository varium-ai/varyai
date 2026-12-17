import { afterEach, describe, expect, it } from "vitest";
import {
  ADDITIVE_APP_IDS,
  MCP_APP_IDS,
  PROXY_APP_IDS,
  ROUTING_APP_IDS,
  SKILLS_APP_IDS,
  TAKEOVER_APP_IDS,
  applyAgentManifests,
  getAgentCapabilitySets,
  getAgentManifest,
  getAppLabel,
  getLoadedAgentManifests,
  isAdditiveAppId,
  isDesktopRestartAppId,
  isManagedAgentApp,
  isMcpAppId,
  isProxyAppId,
  isRoutingAppId,
  isSkillsAppId,
  isTakeoverAppId,
  resetAgentManifests,
} from "./appConfig";
import type { AgentManifest } from "@/lib/api/agentManifests";

const syntheticManifests: AgentManifest[] = [
  {
    id: "claude",
    aliases: ["claude_code"],
    lifecycle: "active",
    family: "claude",
    capabilities: {
      integration: "localProxySwitch",
      configWriteMode: "switch",
      defaultModel: "configField",
      trashDefault: "nativeRecycle",
      localProxy: true,
      takeover: true,
      routingSwitch: true,
      sharedCatalog: true,
      mcp: true,
      skills: true,
      historyRead: true,
      desktopRestart: false,
      managedAgentApp: false,
      defaultVisible: true,
    },
    supportsDesktopRestart: false,
    usesLoopbackLaunchArgs: false,
    gateway: {
      gatewayId: "claude",
      supportsSharedRoute: true,
      dedicatedProxy: false,
    },
  },
  {
    id: "trae-intl",
    aliases: ["trae_intl"],
    lifecycle: "active",
    family: "trae",
    capabilities: {
      integration: "managedBridge",
      configWriteMode: "additive",
      defaultModel: "bridgeCatalog",
      trashDefault: "varyOnly",
      localProxy: false,
      takeover: true,
      routingSwitch: true,
      sharedCatalog: false,
      mcp: false,
      skills: false,
      historyRead: true,
      desktopRestart: true,
      managedAgentApp: true,
      defaultVisible: false,
    },
    supportsDesktopRestart: true,
    usesLoopbackLaunchArgs: false,
    gateway: {
      gatewayId: "trae-intl",
      supportsSharedRoute: true,
      dedicatedProxy: true,
      sessionLabelPrefix: "trae_",
    },
  },
  {
    id: "custom-plugin-agent",
    aliases: ["custom_plugin"],
    lifecycle: "active",
    capabilities: {
      integration: "configProjection",
      configWriteMode: "additive",
      defaultModel: "configField",
      trashDefault: "nativeRecycle",
      localProxy: true,
      takeover: true,
      routingSwitch: true,
      sharedCatalog: true,
      mcp: true,
      skills: true,
      historyRead: true,
      desktopRestart: true,
      managedAgentApp: true,
      defaultVisible: true,
    },
    supportsDesktopRestart: true,
    usesLoopbackLaunchArgs: false,
    gateway: {
      gatewayId: "custom-plugin-agent",
      supportsSharedRoute: true,
      dedicatedProxy: false,
    },
  },
];

describe("appConfig manifest-backed capability predicates", () => {
  afterEach(() => {
    resetAgentManifests();
  });

  it("uses compile-time fallback capability sets before manifests hydrate", () => {
    expect(getLoadedAgentManifests()).toBeNull();
    expect(getAgentManifest("claude")).toBeUndefined();

    const sets = getAgentCapabilitySets();
    expect(sets.proxy).toEqual(PROXY_APP_IDS);
    expect(sets.takeover).toEqual(TAKEOVER_APP_IDS);
    expect(sets.routing).toEqual(ROUTING_APP_IDS);
    expect(sets.additive).toEqual(ADDITIVE_APP_IDS);
    expect(sets.mcp).toEqual(MCP_APP_IDS);
    expect(sets.skills).toEqual(SKILLS_APP_IDS);
    expect(sets.managedAgentApps).toEqual([
      "trae",
      "trae-intl",
      "kimi",
      "qwen",
      "zcode",
    ]);

    expect(isProxyAppId("claude")).toBe(true);
    expect(isProxyAppId("custom-plugin-agent")).toBe(false);
    expect(isSkillsAppId("hermes")).toBe(true);
    expect(isDesktopRestartAppId("hermes")).toBe(true);
    expect(isDesktopRestartAppId("opencode")).toBe(false);
  });

  it("switches capability predicates and alias resolution to hydrated backend manifests", () => {
    applyAgentManifests(syntheticManifests);

    expect(getLoadedAgentManifests()).toHaveLength(3);
    expect(getAgentManifest("trae_intl")?.id).toBe("trae-intl");
    expect(getAppLabel("trae_intl")).toBe("TRAE International");
    expect(getAppLabel("claude_code")).toBe("Claude Code");

    // Newly declared plugin Agent is recognized purely from backend manifest data.
    expect(isProxyAppId("custom-plugin-agent")).toBe(true);
    expect(isTakeoverAppId("custom_plugin")).toBe(true);
    expect(isRoutingAppId("custom-plugin-agent")).toBe(true);
    expect(isAdditiveAppId("custom-plugin-agent")).toBe(true);
    expect(isMcpAppId("custom-plugin-agent")).toBe(true);
    expect(isSkillsAppId("custom-plugin-agent")).toBe(true);
    expect(isManagedAgentApp("custom-plugin-agent")).toBe(true);
    expect(isDesktopRestartAppId("custom-plugin-agent")).toBe(true);

    // Unlisted agents are false once authoritative manifests are hydrated.
    expect(isProxyAppId("codex")).toBe(false);
    expect(isMcpAppId("trae-intl")).toBe(false);
    expect(isManagedAgentApp("trae-intl")).toBe(true);

    const sets = getAgentCapabilitySets();
    expect(sets.proxy).toEqual(["claude", "custom-plugin-agent"]);
    expect(sets.takeover).toEqual([
      "claude",
      "trae-intl",
      "custom-plugin-agent",
    ]);
    expect(sets.additive).toEqual(["trae-intl", "custom-plugin-agent"]);
    expect(sets.managedAgentApps).toEqual(["trae-intl", "custom-plugin-agent"]);
  });

  it("ignores empty manifest arrays and restores fallbacks on reset", () => {
    applyAgentManifests([]);
    expect(getLoadedAgentManifests()).toBeNull();
    expect(isProxyAppId("codex")).toBe(true);

    applyAgentManifests(syntheticManifests);
    expect(isProxyAppId("codex")).toBe(false);

    resetAgentManifests();
    expect(getLoadedAgentManifests()).toBeNull();
    expect(isProxyAppId("codex")).toBe(true);
  });
});
