import { describe, expect, it } from "vitest";
import { routingCommand } from "@/components/routing/RoutingExecution";

const session = {
  baseUrl: "http://127.0.0.1:1/intent/v1",
  model: "fixture/agent's model",
  modelCatalogPath: "test's catalog.json",
  token: "synthetic",
  expiresInSeconds: 60,
};

describe("temporary Codex routing session", () => {
  it("expands both proxy exception lists in the target shell", () => {
    const cmd = routingCommand(session, false);
    expect(cmd).toContain(
      "${NO_PROXY:+${NO_PROXY},}${no_proxy:+${no_proxy},}127.0.0.1,localhost,::1",
    );
    expect(cmd).toContain(" no_proxy=");
    expect(cmd).toContain("test'\\''s catalog.json");
    expect(cmd).not.toContain("export ");
  });
  it("scopes Windows proxy and routing variables to a single invocation", () => {
    const cmd = routingCommand(session, true);
    expect(cmd).toContain("$priorProxy=$env:NO_PROXY");
    expect(cmd).toContain("'127.0.0.1','localhost','::1'");
    expect(cmd).toContain("test''s catalog.json");
    expect(cmd).toContain(
      "finally { $env:NO_PROXY=$priorProxy; $env:VARYAI_ROUTING_TOKEN=$priorToken }",
    );
  });
});
