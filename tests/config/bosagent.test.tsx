import { expect, it } from "vitest";
import {
  APP_ICON_MAP,
  MANAGED_APP_IDS,
  MCP_APP_IDS,
  SKILLS_APP_IDS,
} from "@/config/appConfig";

it("registers BosAgent as a managed model connection", () => {
  expect(MANAGED_APP_IDS).toContain("bosagent");
  expect(APP_ICON_MAP).toHaveProperty("bosagent.label", "BosAgent");
  expect(MCP_APP_IDS).not.toContain("bosagent");
  expect(SKILLS_APP_IDS).not.toContain("bosagent");
});
