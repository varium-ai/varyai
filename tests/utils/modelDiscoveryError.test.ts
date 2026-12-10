import { expect, it } from "vitest";
import { modelDiscoveryErrorKey } from "@/lib/modelDiscoveryError";
import { providerErrorMessage } from "@/components/providers/providerErrorToast";
import type { TFunction } from "i18next";

it("shows only exact allowlisted discovery codes in onboarding and the editor", () => {
  for (const [code, reason] of [
    ["modelDiscoveryNetwork", "network"],
    ["modelDiscoveryTimeout", "timeout"],
    ["modelDiscoveryAuthentication", "authentication"],
    ["modelDiscoveryForbidden", "forbidden"],
    ["modelDiscoveryRateLimited", "rateLimited"],
    ["modelDiscoveryUnavailable", "unavailable"],
    ["modelDiscoveryInvalidResponse", "invalidResponse"],
    ["emptyCatalog", "empty"],
  ]) {
    const cause = `routingUpstreams.${code}`;
    expect(modelDiscoveryErrorKey(cause)).toBe(`modelDiscovery.${reason}`);
    expect(
      providerErrorMessage(
        ((key: string) => key) as TFunction,
        "fetchModels",
        cause,
      ).description,
    ).toBe(`modelDiscovery.${reason}`);
  }
  for (const cause of [
    undefined,
    null,
    {},
    new Error("synthetic-private-detail"),
    "synthetic-private-detail",
    "routingUpstreams.modelDiscoveryNetwork private-detail",
    "routingUpstreams.__proto__",
    "routingUpstreams.constructor",
  ]) {
    expect(modelDiscoveryErrorKey(cause)).toBeUndefined();
    expect(
      providerErrorMessage(
        ((key: string) => key) as TFunction,
        "fetchModels",
        cause,
      ).description,
    ).toBeUndefined();
  }
});
