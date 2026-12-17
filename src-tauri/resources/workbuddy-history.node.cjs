const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const script = fs.readFileSync(
  require("node:path").join(__dirname, "workbuddy-history.js"),
  "utf8",
);

for (const edition of ["workbuddy", "workbuddy-ai"]) {
  function fixture(overrides = {}) {
    const input = {
      edition,
      root: `/synthetic/.${edition}`,
      id: "session-fixture",
      owner: "synthetic-owner",
      created: 1000,
      cwd: "/synthetic/project",
      operation: "archive",
      allowMissing: false,
      ...overrides,
    };
    const calls = [];
    let exists = true;
    let archived = false;
    let account = input.owner;
    const context = {
      workbuddyDesktop: { configDir: input.root },
      __wbInvoke: async (channel, _context, ...args) => {
        calls.push([channel, ...args]);
        if (channel === "wb:account:profile") return { uid: account };
        if (channel === "wb:conversations:listByIds")
          return exists
            ? [
                {
                  id: input.id,
                  createdAt: 1000,
                  space: { type: "local", cwd: input.cwd },
                  state: "idle",
                  lifecycle: archived ? "archived" : "active",
                  transport: "local",
                },
              ]
            : [];
        if (channel === "wb:conversations:archive") archived = true;
        else if (channel === "wb:conversations:unarchive") archived = false;
        else if (channel === "wb:conversations:delete") exists = false;
        else throw Error("Synthetic unsupported method");
      },
    };
    const run = () =>
      vm.runInNewContext(`(${script})(input)`, { ...context, input });
    return {
      input,
      calls,
      context,
      run,
      account: (value) => {
        account = value;
      },
    };
  }
  test(`${edition}: native archive, restore and delete use the lifecycle API`, async () => {
    const f = fixture();
    assert.equal((await f.run()).outcome, "ok");
    f.input.operation = "restore";
    assert.equal((await f.run()).outcome, "ok");
    f.input.operation = "delete";
    assert.equal((await f.run()).outcome, "ok");
    assert.deepEqual(
      f.calls
        .filter(([c]) => /:(archive|unarchive|delete)$/.test(c))
        .map(([c, id, provider]) => [c, id, provider]),
      [
        ["wb:conversations:archive", f.input.id, "local"],
        ["wb:conversations:unarchive", f.input.id, "local"],
        ["wb:conversations:delete", f.input.id, "local"],
      ],
    );
  });
  test(`${edition}: completed idle conversations support the native lifecycle`, async () => {
    for (const root of [
      `/synthetic/.${edition}`,
      `C:/Users/synthetic/.${edition}`,
    ]) {
      const f = fixture({ root });
      const invoke = f.context.__wbInvoke;
      f.context.__wbInvoke = async (...args) => {
        const value = await invoke(...args);
        return args[0] === "wb:conversations:listByIds"
          ? value.map((row) => ({
              ...row,
              lifecycle:
                row.lifecycle === "active" ? "completed" : row.lifecycle,
            }))
          : value;
      };
      for (const operation of ["probe", "archive", "restore", "delete"]) {
        f.input.operation = operation;
        assert.equal((await f.run()).outcome, "ok", `${root}: ${operation}`);
      }
      assert.equal(
        f.calls.filter(([c]) => c === "wb:conversations:delete").length,
        1,
      );
    }
  });

  test(`${edition}: canonical Windows grants match only the same local profile`, async () => {
    const profile = fixture({
      root: `\\\\?\\C:\\Users\\synthetic\\.${edition}`,
    });
    for (const other of [
      `C:/Users/other/.${edition}`,
      `D:/Users/synthetic/.${edition}`,
      `//?/UNC/server/Users/synthetic/.${edition}`,
    ]) {
      profile.context.workbuddyDesktop.configDir = other;
      assert.equal((await profile.run()).outcome, "unavailable");
      assert.equal(profile.calls.length, 0);
    }
    profile.context.workbuddyDesktop.configDir = `c:/Users/synthetic/.${edition}`;
    for (const operation of ["probe", "archive", "restore", "delete"]) {
      profile.input.operation = operation;
      assert.equal((await profile.run()).outcome, "ok");
    }
  });
  test(`${edition}: completed lifecycle retains activity and identity guards`, async () => {
    for (const change of ["running", "owner", "created", "cwd", "transport"]) {
      const f = fixture({ operation: "delete" });
      const invoke = f.context.__wbInvoke;
      if (change === "owner") f.account("synthetic-other-owner");
      f.context.__wbInvoke = async (...args) => {
        const value = await invoke(...args);
        return args[0] === "wb:conversations:listByIds"
          ? value.map((row) => ({
              ...row,
              lifecycle: "completed",
              ...(change === "running" ? { state: "running" } : {}),
              ...(change === "created" ? { createdAt: 2000 } : {}),
              ...(change === "cwd"
                ? { space: { cwd: "/synthetic/other" } }
                : {}),
              ...(change === "transport" ? { transport: "cloud" } : {}),
            }))
          : value;
      };
      assert.equal(
        (await f.run()).outcome,
        change === "running" ? "active" : "unavailable",
      );
      assert.equal(
        f.calls.some(([c]) => c === "wb:conversations:delete"),
        false,
      );
    }
  });
  test(`${edition}: wrong profile, account and native cancellation never succeed`, async () => {
    const profile = fixture();
    profile.context.workbuddyDesktop.configDir += "-other";
    assert.equal((await profile.run()).outcome, "unavailable");
    assert.equal(profile.calls.length, 0);
    const owner = fixture();
    owner.account("other");
    assert.equal((await owner.run()).outcome, "unavailable");
    assert.equal(
      owner.calls.some(([c]) => c.endsWith(":archive")),
      false,
    );
    for (const value of [
      { status: "cancelled" },
      { errorCode: "CANCELLED", message: "Synthetic private detail" },
      { __wbError: true, message: "Synthetic private detail" },
    ]) {
      const f = fixture();
      const invoke = f.context.__wbInvoke;
      f.context.__wbInvoke = async (...args) =>
        args[0] === "wb:conversations:archive" ? value : invoke(...args);
      const result = await f.run();
      assert.equal(result.outcome, "unavailable");
      assert.equal(JSON.stringify(result).includes("private"), false);
    }
  });
  test(`${edition}: identity changes, malformed replies and missing acknowledgment fail`, async () => {
    for (const replacement of [
      null,
      {},
      [{ id: "other" }],
      [{ id: "session-fixture", userId: "other", createdAt: 1000 }],
      [
        {
          id: "session-fixture",
          createdAt: 1000,
          space: { cwd: "/wrong" },
          state: "idle",
          lifecycle: "active",
          transport: "local",
        },
      ],
      [
        {
          id: "session-fixture",
          createdAt: 1000,
          space: { cwd: "/synthetic/project" },
          state: "idle",
          lifecycle: "unknown",
          transport: "local",
        },
      ],
    ]) {
      const f = fixture();
      const invoke = f.context.__wbInvoke;
      f.context.__wbInvoke = async (...args) =>
        args[0] === "wb:conversations:listByIds"
          ? replacement
          : invoke(...args);
      assert.equal((await f.run()).outcome, "unavailable");
      assert.equal(
        f.calls.some(([c]) => c.endsWith(":archive")),
        false,
      );
    }
    const f = fixture({ operation: "delete" });
    const invoke = f.context.__wbInvoke;
    f.context.__wbInvoke = async (...args) =>
      args[0] === "wb:conversations:delete" ? undefined : invoke(...args);
    assert.equal((await f.run()).outcome, "unavailable");
  });

  test(`${edition}: native running state blocks lifecycle mutation`, async () => {
    const f = fixture();
    const invoke = f.context.__wbInvoke;
    f.context.__wbInvoke = async (...args) => {
      const result = await invoke(...args);
      return args[0] === "wb:conversations:listByIds"
        ? result.map((row) => ({ ...row, state: "running" }))
        : result;
    };
    assert.equal((await f.run()).outcome, "active");
    assert.equal(
      f.calls.some(([c]) => c.endsWith(":archive")),
      false,
    );
  });

  test(`${edition}: account switches after mutation and Windows profile mismatches fail`, async () => {
    const f = fixture();
    const invoke = f.context.__wbInvoke;
    f.context.__wbInvoke = async (...args) => {
      const value = await invoke(...args);
      if (args[0] === "wb:conversations:archive") f.account("other-owner");
      return value;
    };
    assert.equal((await f.run()).outcome, "unavailable");
    const windows = fixture({ root: `C:\\Users\\synthetic\\.${edition}` });
    windows.context.workbuddyDesktop.configDir = `C:/Users/synthetic/.${edition === "workbuddy" ? "workbuddy-ai" : "workbuddy"}`;
    assert.equal((await windows.run()).outcome, "unavailable");
    assert.equal(windows.calls.length, 0);
    windows.context.workbuddyDesktop.configDir = `c:/users/synthetic/.${edition}`;
    assert.equal((await windows.run()).outcome, "ok");
  });
}
