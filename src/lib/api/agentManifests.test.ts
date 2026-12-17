import { describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import {
  agentManifestsApi,
  findAgentManifest,
  selectActiveAgentIds,
  selectAdditiveAgentIds,
  selectManagedAgentAppIds,
  selectMcpAgentIds,
  selectProxyAgentIds,
  selectRoutingAgentIds,
  selectSkillsAgentIds,
  selectTakeoverAgentIds,
  type AgentManifest,
} from "./agentManifests";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const sampleManifests: AgentManifest[] = [
  {
    id: "claude",
    aliases: [],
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
    id: "omp",
    aliases: [],
    lifecycle: "historyOnly",
    family: "pi",
    capabilities: {
      integration: "none",
      configWriteMode: "none",
      defaultModel: "unsupported",
      trashDefault: "nativeRecycle",
      localProxy: false,
      takeover: false,
      routingSwitch: false,
      sharedCatalog: false,
      mcp: false,
      skills: false,
      historyRead: true,
      desktopRestart: false,
      managedAgentApp: false,
      defaultVisible: false,
    },
    supportsDesktopRestart: false,
    usesLoopbackLaunchArgs: false,
    gateway: {
      gatewayId: "omp",
      supportsSharedRoute: false,
      dedicatedProxy: false,
    },
  },
  {
    id: "glm",
    aliases: [],
    lifecycle: "legacyReadOnly",
    capabilities: {
      integration: "none",
      configWriteMode: "additive",
      defaultModel: "unsupported",
      trashDefault: "unsupported",
      localProxy: false,
      takeover: false,
      routingSwitch: false,
      sharedCatalog: false,
      mcp: false,
      skills: false,
      historyRead: false,
      desktopRestart: false,
      managedAgentApp: false,
      defaultVisible: false,
    },
    supportsDesktopRestart: false,
    usesLoopbackLaunchArgs: false,
    gateway: {
      gatewayId: "glm",
      supportsSharedRoute: false,
      dedicatedProxy: true,
    },
  },
];

describe("agentManifestsApi and capability selectors", () => {
  it("invokes get_agent_manifests", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(sampleManifests);
    const result = await agentManifestsApi.list();
    expect(invoke).toHaveBeenCalledWith("get_agent_manifests");
    expect(result).toEqual(sampleManifests);
  });

  it("resolves manifests by canonical id or alias", () => {
    expect(findAgentManifest(sampleManifests, "TRAE_INTL")?.id).toBe(
      "trae-intl",
    );
    expect(findAgentManifest(sampleManifests, "claude")?.id).toBe("claude");
    expect(findAgentManifest(sampleManifests, "unknown")).toBeUndefined();
  });

  it("derives capability subsets consistently with lifecycle rules", () => {
    expect(selectActiveAgentIds(sampleManifests)).toEqual([
      "claude",
      "trae-intl",
    ]);
    expect(selectProxyAgentIds(sampleManifests)).toEqual(["claude"]);
    expect(selectTakeoverAgentIds(sampleManifests)).toEqual([
      "claude",
      "trae-intl",
    ]);
    expect(selectRoutingAgentIds(sampleManifests)).toEqual([
      "claude",
      "trae-intl",
    ]);
    expect(selectAdditiveAgentIds(sampleManifests)).toEqual(["trae-intl"]);
    expect(selectMcpAgentIds(sampleManifests)).toEqual(["claude"]);
    expect(selectSkillsAgentIds(sampleManifests)).toEqual(["claude"]);
    expect(selectManagedAgentAppIds(sampleManifests)).toEqual(["trae-intl"]);
  });
});
