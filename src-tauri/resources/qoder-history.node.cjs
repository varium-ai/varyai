const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const script = fs.readFileSync(
  require("node:path").join(__dirname, "qoder-history.js"),
  "utf8",
);
function fixture(change = {}) {
  const input = {
    id: "fixture",
    cwd: "/synthetic/project",
    dataDir: "/synthetic/profile",
    operation: "delete",
    allowMissing: false,
  };
  let exists = true;
  const calls = [];
  const qoderDesktop = {
    getStartupState: async () => ({
      productId: "qoder-cn",
      cliConfigDirectoryName: ".qoder-cn",
    }),
    getDataDirectory: async () => ({ directory: input.dataDir }),
    applicationCloseConnection: async () => {},
    applicationInvoke: async ({ method, input: args }) => {
      calls.push(method);
      if (method === "system.describe")
        return {
          ok: true,
          value: {
            productId: "qoder-cn",
            endpointId: "local",
            domains: [
              {
                domain: "chatSessions",
                capabilities: ["chatSessions.delete.v1"],
              },
            ],
          },
        };
      if (method === "chatSessions.readSummary")
        return exists
          ? {
              ok: true,
              value: {
                session: { authorityEndpointId: "local", sessionId: input.id },
                workingDirectory: input.cwd,
                executionKind: "local",
                state: "cold",
                latestTurnStatus: "completed",
                ...change,
              },
            }
          : { ok: false, error: { code: "CHAT_SESSION_NOT_FOUND" } };
      if (method === "chatSessions.delete") {
        assert.equal(args.session.sessionId, input.id);
        exists = false;
        return { ok: true, value: { session: args.session, state: "deleted" } };
      }
      throw Error("Synthetic private failure");
    },
  };
  return {
    input,
    calls,
    qoderDesktop,
    run: () =>
      vm.runInNewContext(`(${script})(input)`, {
        input,
        qoderDesktop,
        crypto: require("node:crypto").webcrypto,
      }),
  };
}
test("native deletion verifies identity and confirms disappearance", async () => {
  const f = fixture();
  assert.equal((await f.run()).outcome, "ok");
  assert.equal(f.calls.filter((x) => x === "chatSessions.delete").length, 1);
  f.input.allowMissing = true;
  assert.equal((await f.run()).outcome, "ok");
});
test("probe never deletes; wrong profile/product and remote or active sessions refuse", async () => {
  const p = fixture();
  p.input.operation = "probe";
  assert.equal((await p.run()).outcome, "ok");
  assert.equal(p.calls.includes("chatSessions.delete"), false);
  for (const change of [
    { workingDirectory: "/other" },
    { executionKind: "ssh" },
    { state: "running" },
    { latestTurnStatus: "running" },
    { session: { authorityEndpointId: "other", sessionId: "fixture" } },
  ]) {
    const f = fixture(change);
    assert.notEqual((await f.run()).outcome, "ok");
    assert.equal(f.calls.includes("chatSessions.delete"), false);
  }
  for (const kind of ["product", "profile"]) {
    const f = fixture();
    if (kind === "product")
      f.qoderDesktop.getStartupState = async () => ({ productId: "qoder" });
    else
      f.qoderDesktop.getDataDirectory = async () => ({ directory: "/other" });
    assert.equal((await f.run()).outcome, "unavailable");
    assert.equal(f.calls.length, 0);
  }
});
test("malformed responses, missing target, and native rejection retain evidence", async () => {
  for (const reply of [
    null,
    {},
    {
      ok: false,
      error: { code: "DENIED", message: "Synthetic private detail" },
    },
    { ok: true, value: { state: "deleted" } },
  ]) {
    const f = fixture();
    const old = f.qoderDesktop.applicationInvoke;
    f.qoderDesktop.applicationInvoke = async (args) =>
      args.method === "chatSessions.delete" ? reply : old(args);
    const result = await f.run();
    assert.equal(result.outcome, "unavailable");
    assert.equal(JSON.stringify(result).includes("private"), false);
  }
});

test("completed ready sessions are idle and can be probed", async () => {
  const f = fixture({ state: "ready", latestTurnStatus: "completed" });
  f.input.operation = "probe";
  assert.equal((await f.run()).outcome, "ok");
});
