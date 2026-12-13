"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { PassThrough } = require("node:stream");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const vm = require("node:vm");
const {
  isTarget,
  Pipe,
  apply,
  spawnDesktop,
  BrowserPipe,
  nativeBrowserEndpoint,
} = require("./agent.cjs");

for (const name of ["WorkBuddy.exe", "WorkBuddyAI.exe", "Qoder CN.exe"]) {
  test(`${name} launches in desktop mode using the verified image and private pipes`, () => {
    const image = path.resolve("synthetic", name);
    for (const overrides of [
      {},
      { ELECTRON_RUN_AS_NODE: "", NODE_OPTIONS: "" },
      { Electron_Run_As_Node: "1", Node_Options: "synthetic" },
    ]) {
      const env = Object.freeze({ PATH: "synthetic-path", ...overrides });
      const result = spawnDesktop(image, env, (target, args, options) => {
        assert.equal(target, image);
        assert.deepEqual(args, ["--remote-debugging-pipe"]);
        assert.deepEqual(options.stdio, [
          "ignore",
          "ignore",
          "ignore",
          "pipe",
          "pipe",
        ]);
        assert.deepEqual(options.env, { PATH: "synthetic-path" });
        return "synthetic-child";
      });
      assert.equal(result, "synthetic-child");
    }
  });
}

test("native lifecycle debugging arguments survive the model-control launch", () => {
  const args = [
    "--remote-debugging-port=0",
    "--remote-debugging-address=127.0.0.1",
  ];
  spawnDesktop(
    "synthetic-image",
    {},
    (_exe, actual) => {
      assert.deepEqual(actual, args);
    },
    args,
  );
});

test("native browser connection accepts only bounded loopback discovery", () => {
  assert.equal(
    nativeBrowserEndpoint("12345\n/devtools/browser/synthetic-id\n"),
    "ws://127.0.0.1:12345/devtools/browser/synthetic-id",
  );
  for (const value of [
    "0\n/devtools/browser/a",
    "70000\n/devtools/browser/a",
    "123\nws://remote/a",
    "123\n/devtools/browser/../a",
  ])
    assert.equal(nativeBrowserEndpoint(value), null);
});

test("native browser transport correlates replies and preserves session routing", async () => {
  const listeners = new Map();
  let command;
  const socket = {
    readyState: 1,
    addEventListener: (name, callback) => listeners.set(name, callback),
    send: (text) => {
      command = JSON.parse(text);
    },
    close() {
      this.readyState = 3;
    },
  };
  const pipe = new BrowserPipe(socket);
  const pending = pipe.call(
    "Runtime.evaluate",
    { expression: "synthetic" },
    "selected-session",
  );
  assert.equal(command.sessionId, "selected-session");
  listeners.get("message")({
    data: JSON.stringify({ id: 999, result: { ignored: true } }),
  });
  listeners.get("message")({
    data: JSON.stringify({
      id: command.id,
      result: { result: { value: true } },
    }),
  });
  assert.deepEqual(await pending, { result: { value: true } });
  const failure = pipe.call("Target.getTargets");
  listeners.get("close")();
  await assert.rejects(failure, /model_default_unavailable/);
});

test("WorkBuddy readiness waits for the native existing-session model write and readback", async () => {
  const values = new Map();
  let model = "previous",
    finish;
  const scope = vm.createContext({
    localStorage: {
      get length() {
        return values.size;
      },
      key: (index) => [...values.keys()][index] ?? null,
      getItem: (key) => values.get(key) ?? null,
      setItem: (key, value) => values.set(key, value),
      removeItem: (key) => values.delete(key),
    },
    async __wbInvoke(channel, _subject, ...args) {
      if (channel === "wb:conversations:listScope")
        return {
          items: [{ id: "synthetic-session", transport: "local" }],
          total: 1,
        };
      if (channel === "wb:conversations:configSetModel") {
        await new Promise((resolve) => {
          finish = resolve;
        });
        model = args[1];
        return;
      }
      assert.equal(channel, "wb:conversations:get");
      return {
        info: { id: "synthetic-session", transport: "local" },
        configManager: { model },
      };
    },
  });
  const pipe = {
    async call(method, params) {
      assert.equal(method, "Runtime.evaluate");
      assert.equal(params.awaitPromise, true);
      return {
        result: { value: await vm.runInContext(params.expression, scope) },
      };
    },
  };
  let completed = false;
  const applying = apply(pipe, "session", {
    app: "workbuddy",
    model: "next",
    revision: "one",
    restore: false,
  }).then(() => {
    completed = true;
  });
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(completed, false);
  assert.equal(model, "previous");
  finish();
  await applying;
  assert.equal(completed, true);
  assert.equal(model, "custom-local:next");
});

test("accepts only the installed client's main renderer, excluding previews and browser tabs", () => {
  const resources = path.resolve("synthetic/Resources");
  for (const [app, entry] of [
    ["workbuddy", "renderer/index.html"],
    ["qoder", "out/renderer/index.html"],
  ]) {
    const url = pathToFileURL(path.join(resources, "app.asar", entry)).href;
    assert.equal(
      isTarget({ type: "page", url: url + "?theme=dark#chat" }, resources, app),
      true,
    );
    for (const target of [
      { type: "iframe", url },
      { type: "page", url: "https://synthetic.invalid/" },
      { type: "page", url: url.replace("index.html", "preview.html") },
    ]) {
      assert.equal(isTarget(target, resources, app), false);
    }
  }
  assert.equal(
    isTarget(
      {
        type: "page",
        url: "qoder-cn-app://renderer/index.html?workbenchScope=primary#/",
      },
      resources,
      "qoder",
    ),
    true,
  );
  for (const url of [
    "qoder-cn-app://renderer/preview.html?workbenchScope=primary",
    "qoder-cn-app://renderer/index.html?workbenchScope=plugin",
    "qoder-cn-app://other/index.html?workbenchScope=primary",
  ]) {
    assert.equal(isTarget({ type: "page", url }, resources, "qoder"), false);
  }
});
test("private pipe handles fragmented and interleaved replies without exporting protocol errors", async () => {
  const input = new PassThrough(),
    output = new PassThrough(),
    pipe = new Pipe(input, output);
  const call = pipe.call("Target.getTargets");
  output.write('{"id":1,"result":');
  output.write('{"targetInfos":[]}}\0');
  assert.deepEqual(await call, { targetInfos: [] });
  const failed = pipe.call("Runtime.evaluate");
  output.write('{"id":2,"error":{"message":"synthetic-private-diagnostic"}}\0');
  await assert.rejects(failed, /^Error: model_default_unavailable$/);
  pipe.close();
});
test("Qoder fails closed unless exactly one enabled Vary provider is verified and selection is read back", async () => {
  const calls = [];
  const pipe = {
    async call(method, params) {
      calls.push({ method, params });
      return calls.length === 1
        ? { result: { value: null } }
        : { result: { value: { applied: true } } };
    },
  };
  const plan = {
    app: "qoder",
    revision: "synthetic",
    model: "synthetic",
    restore: false,
  };
  await assert.rejects(
    apply(pipe, "session", plan),
    /^Error: model_default_unavailable$/,
  );
  assert.equal(calls.length, 1);
  assert.ok(calls[0].params.expression.includes('providerKey==="varyai"'));
  const broken = {
    async call() {
      return { exceptionDetails: { text: "synthetic-private-error" } };
    },
  };
  await assert.rejects(
    apply(broken, "session", plan, "byok:varyai"),
    /^Error: model_default_unavailable$/,
  );
});

test("Qoder queries cache first with a 15s timeout and falls back to live only when cache has no match", async () => {
  const plan = {
    app: "qoder",
    revision: "synthetic",
    model: "gpt-6.2 · provider",
    restore: false,
  };
  const liveCalls = [];
  const cachedValues = new Map();
  const makeScope = (rowsByStrategy) =>
    vm.createContext({
      localStorage: {
        get length() {
          return cachedValues.size;
        },
        key: (i) => [...cachedValues.keys()][i] ?? null,
        getItem: (k) => cachedValues.get(k) ?? null,
        setItem: (k, v) => cachedValues.set(k, v),
        removeItem: (k) => cachedValues.delete(k),
      },
      qoderDesktop: {
        async listChatComposerModels({ fetchStrategy }) {
          liveCalls.push(fetchStrategy);
          const next = rowsByStrategy[fetchStrategy];
          if (next instanceof Error) throw next;
          return next;
        },
      },
    });

  const pipeTimeouts = [];
  const makePipe = (scope) => ({
    async call(method, params, _sessionId, timeoutMs) {
      pipeTimeouts.push({ method, timeoutMs });
      return {
        result: { value: await vm.runInContext(params.expression, scope) },
      };
    },
  });

  // Cache hit: must not call live, and uses 15000ms timeout.
  const cacheScope = makeScope({
    cache: [
      {
        enabled: true,
        key: "byok:varyai/gpt-6.2",
        byok: { providerKey: "varyai", modelKey: plan.model },
      },
    ],
    live: [],
  });
  const key = await apply(makePipe(cacheScope), "session", plan);
  assert.equal(key, "byok:varyai/gpt-6.2");
  assert.deepEqual(liveCalls, ["cache"]);
  assert.equal(pipeTimeouts[0].timeoutMs, 15000);

  // Cache throws or misses: falls back to live.
  liveCalls.length = 0;
  cachedValues.clear();
  const fallbackScope = makeScope({
    cache: new Error("cache_unavailable"),
    live: [
      {
        enabled: true,
        key: "byok:varyai/gpt-6.2-live",
        byok: { providerKey: "varyai", modelKey: plan.model },
      },
    ],
  });
  const fallbackKey = await apply(makePipe(fallbackScope), "session", plan);
  assert.equal(fallbackKey, "byok:varyai/gpt-6.2-live");
  assert.deepEqual(liveCalls, ["cache", "live"]);

  // Multiple enabled matches in cache: fails closed without falling back.
  liveCalls.length = 0;
  cachedValues.clear();
  const ambiguousScope = makeScope({
    cache: [
      {
        enabled: true,
        key: "byok:varyai/one",
        byok: { providerKey: "varyai", modelKey: plan.model },
      },
      {
        enabled: true,
        key: "byok:varyai/two",
        byok: { providerKey: "varyai", modelKey: plan.model },
      },
    ],
    live: [
      {
        enabled: true,
        key: "byok:varyai/only",
        byok: { providerKey: "varyai", modelKey: plan.model },
      },
    ],
  });
  await assert.rejects(
    apply(makePipe(ambiguousScope), "session", plan),
    /^Error: model_default_unavailable$/,
  );
  assert.deepEqual(liveCalls, ["cache"]);
});
