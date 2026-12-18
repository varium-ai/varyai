import { afterEach, describe, expect, it } from "vitest";
import { applyAgentManifests, resetAgentManifests } from "@/config/appConfig";
import type { AgentManifest } from "@/lib/api/agentManifests";
import {
  hasAgentCheckinDrawer,
  hasAgentExtension,
  hasDirectoryRewardsExtension,
} from "./agentUiExtensions";

function makeManifest(
  id: string,
  extensions: string[],
  overrides: Partial<AgentManifest> = {},
): AgentManifest {
  return {
    id,
    aliases: [],
    lifecycle: "active",
    capabilities: {
      integration: "configProjection",
      configWriteMode: "additive",
      defaultModel: "configField",
      trashDefault: "varyOnly",
      localProxy: false,
      takeover: true,
      routingSwitch: true,
      sharedCatalog: true,
      mcp: false,
      skills: false,
      historyRead: true,
      desktopRestart: false,
      managedAgentApp: true,
      defaultVisible: false,
    },
    supportsDesktopRestart: false,
    usesLoopbackLaunchArgs: false,
    gateway: {
      gatewayId: id,
      supportsSharedRoute: true,
      dedicatedProxy: true,
    },
    extensions,
    ...overrides,
  };
}

describe("agentUiExtensions", () => {
  afterEach(() => {
    resetAgentManifests();
  });

  it("uses fallback extension mapping before manifests hydrate", () => {
    resetAgentManifests();
    expect(hasAgentExtension("codex", "codex-proxy-diagnostic")).toBe(true);
    expect(hasAgentExtension("claude", "codex-proxy-diagnostic")).toBe(false);
    expect(hasAgentExtension("workbuddy", "workbuddy-checkin")).toBe(true);
    expect(hasAgentExtension("workbuddy-ai", "workbuddy-checkin")).toBe(false);
    expect(hasAgentExtension("zcode", "default-model-unsupported")).toBe(true);
    expect(hasDirectoryRewardsExtension("qoder")).toBe(true);
    expect(hasDirectoryRewardsExtension("trae")).toBe(true);
    expect(hasDirectoryRewardsExtension("zcode")).toBe(false);
    expect(hasAgentCheckinDrawer("workbuddy")).toBe(true);
    expect(hasAgentCheckinDrawer("workbuddy-ai")).toBe(false);
    expect(hasAgentCheckinDrawer("doubaowork")).toBe(true);
    expect(hasAgentCheckinDrawer("zcode")).toBe(false);
  });

  it("prefers hydrated backend manifests over fallback extension tables", () => {
    applyAgentManifests([
      makeManifest("codex", ["codex-proxy-diagnostic"]),
      makeManifest("workbuddy", ["workbuddy-checkin"]),
      makeManifest("workbuddy-ai", ["workbuddy-native-subscription"]),
      makeManifest("qoder", ["agent-rewards"]),
      makeManifest("zcode", ["agent-rewards", "default-model-unsupported"]),
      makeManifest("claude", ["codex-proxy-diagnostic"]),
    ]);

    expect(hasAgentExtension("claude", "codex-proxy-diagnostic")).toBe(true);
    expect(hasAgentExtension("workbuddy", "workbuddy-checkin")).toBe(true);
    expect(hasAgentExtension("workbuddy-ai", "workbuddy-checkin")).toBe(false);
    expect(hasAgentExtension("zcode", "default-model-unsupported")).toBe(true);
    expect(hasDirectoryRewardsExtension("qoder")).toBe(true);
    expect(hasDirectoryRewardsExtension("zcode")).toBe(false);
  });
});
