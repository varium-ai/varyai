import { describe, expect, it } from "vitest";
import { parseLifecycleError } from "@/lib/installFailure";

describe("CLI install failure parsing", () => {
  it("recognizes the cancel code the native command returns", () => {
    expect(parseLifecycleError("cancelled")).toEqual({ stop: "cancelled" });
  });

  it("recognizes the timeout code the native command returns", () => {
    expect(parseLifecycleError("tool_lifecycle_timeout")).toEqual({
      stop: "timeout",
    });
    // Older builds used the bare code; both must settle the row.
    expect(parseLifecycleError("timeout")).toEqual({ stop: "timeout" });
  });

  it("maps a classified installer failure to its reason", () => {
    expect(parseLifecycleError("install_failed:network")).toEqual({
      stop: "failed",
      failureReason: "network",
    });
    expect(
      parseLifecycleError("install_failed:homebrewTrust\nignored"),
    ).toEqual({ stop: "failed", failureReason: "homebrewTrust" });
  });

  it("never surfaces unclassified installer output", () => {
    expect(parseLifecycleError("synthetic-private-installer-output")).toEqual({
      stop: "failed",
    });
    expect(parseLifecycleError("install_failed:/Users/private/path")).toEqual({
      stop: "failed",
    });
  });

  it("reads Error instances and ignores empty failures", () => {
    expect(parseLifecycleError(new Error("cancelled"))).toEqual({
      stop: "cancelled",
    });
    expect(parseLifecycleError(undefined)).toEqual({ stop: "failed" });
  });
});
