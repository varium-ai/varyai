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
  nativeBrowserPortPaths,
  nativeBrowserPipe,
  openLoopbackWebSocket,
  parseAttachPid,
} = require("./agent.cjs");
const http = require("node:http");
const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");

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

test("native lifecycle debugging arguments survive the model-control launch without unused pipes", () => {
  const args = [
    "--remote-debugging-port=0",
    "--remote-debugging-address=127.0.0.1",
  ];
  spawnDesktop(
    "synthetic-image",
    { PATH: "synthetic-path", ELECTRON_RUN_AS_NODE: "1" },
    (_exe, actual, options) => {
      assert.deepEqual(actual, args);
      assert.deepEqual(options.stdio, ["ignore", "ignore", "ignore"]);
      assert.equal(options.detached, true);
      assert.equal(options.windowsHide, false);
      assert.deepEqual(options.env, { PATH: "synthetic-path" });
    },
    args,
  );
});

test("attach-pid parser accepts only bounded positive PIDs and fails closed on malformed flags", () => {
  assert.equal(parseAttachPid([]), null);
  assert.equal(parseAttachPid(["--remote-debugging-port=0"]), null);
  assert.equal(parseAttachPid(["--attach-pid=4242"]), 4242);
  for (const invalid of [
    ["--attach-pid=0"],
    ["--attach-pid=-5"],
    ["--attach-pid=abc"],
    ["--attach-pid=999999999999"],
    ["--attach-pid=123", "--extra"],
  ]) {
    assert.throws(() => parseAttachPid(invalid), /^Error: invalid_attach_pid$/);
  }
});

test("nativeBrowserPortPaths resolves edition-isolated macOS and Windows DevToolsActivePort paths for WorkBuddy, WorkBuddy AI and Qoder", () => {
  const winEnv = {
    APPDATA: "C:\\Users\\synthetic\\AppData\\Roaming",
    LOCALAPPDATA: "C:\\Users\\synthetic\\AppData\\Local",
    VARYAI_MODEL_CONTROL_PROFILE_ROOT: "D:\\custom\\workbuddy-profile",
  };
  const wbWin = nativeBrowserPortPaths(
    "workbuddy",
    "D:\\install\\WorkBuddy\\resources",
    {
      platform: "win32",
      home: "C:\\Users\\synthetic",
      env: winEnv,
    },
  );
  assert.equal(
    wbWin[0],
    "D:\\custom\\workbuddy-profile\\app\\session\\DevToolsActivePort",
  );
  assert.ok(
    wbWin.includes(
      "C:\\Users\\synthetic\\.workbuddy\\app\\session\\DevToolsActivePort",
    ),
  );
  assert.ok(
    wbWin.includes(
      "C:\\Users\\synthetic\\.codebuddy\\app\\session\\DevToolsActivePort",
    ),
  );
  assert.ok(
    wbWin.includes(
      "C:\\Users\\synthetic\\AppData\\Roaming\\WorkBuddy\\DevToolsActivePort",
    ),
  );
  assert.ok(
    wbWin.includes(
      "C:\\Users\\synthetic\\AppData\\Local\\WorkBuddy\\User Data\\DevToolsActivePort",
    ),
  );
  assert.ok(
    wbWin.every(
      (p) => !p.includes("WorkBuddy AI") && !p.includes(".workbuddy-ai"),
    ),
  );

  const wbaiWin = nativeBrowserPortPaths(
    "workbuddy-ai",
    "D:\\install\\WorkBuddyAI\\resources",
    {
      platform: "win32",
      home: "C:\\Users\\synthetic",
      env: {
        APPDATA: winEnv.APPDATA,
        LOCALAPPDATA: winEnv.LOCALAPPDATA,
      },
    },
  );
  assert.equal(
    wbaiWin[0],
    "C:\\Users\\synthetic\\.workbuddy-ai\\app\\session\\DevToolsActivePort",
  );
  assert.ok(
    wbaiWin.includes(
      "C:\\Users\\synthetic\\AppData\\Roaming\\WorkBuddy AI\\DevToolsActivePort",
    ),
  );
  assert.ok(
    wbaiWin.includes(
      "C:\\Users\\synthetic\\AppData\\Local\\WorkBuddyAI\\DevToolsActivePort",
    ),
  );
  assert.ok(
    wbaiWin.every(
      (p) => !p.includes("\\.workbuddy\\") && !p.includes("\\WorkBuddy\\"),
    ),
  );

  const qoderWin = nativeBrowserPortPaths(
    "qoder",
    "C:\\Program Files\\Qoder CN\\resources",
    {
      platform: "win32",
      home: "C:\\Users\\synthetic",
      env: { APPDATA: winEnv.APPDATA, LOCALAPPDATA: winEnv.LOCALAPPDATA },
      readFileSync: () =>
        JSON.stringify({
          productId: "qoder-cn",
          dataDirectoryName: "com.qodercn.app.nightly",
        }),
    },
  );
  assert.equal(
    qoderWin[0],
    "C:\\Users\\synthetic\\AppData\\Roaming\\com.qodercn.app.nightly\\DevToolsActivePort",
  );
  assert.ok(
    qoderWin.includes(
      "C:\\Users\\synthetic\\AppData\\Roaming\\com.qodercn.app.stable\\DevToolsActivePort",
    ),
  );
  assert.ok(
    qoderWin.includes(
      "C:\\Users\\synthetic\\AppData\\Local\\com.qodercn.app.stable\\DevToolsActivePort",
    ),
  );

  // Traversal in product.json dataDirectoryName must be rejected.
  const qoderMac = nativeBrowserPortPaths(
    "qoder",
    "/Applications/Qoder CN.app/Contents/Resources",
    {
      platform: "darwin",
      home: "/Users/synthetic",
      env: {},
      readFileSync: () =>
        JSON.stringify({
          productId: "qoder-cn",
          dataDirectoryName: "com.qodercn.app.stable/../other",
        }),
    },
  );
  assert.deepEqual(qoderMac, [
    "/Users/synthetic/Library/Application Support/com.qodercn.app.stable/DevToolsActivePort",
    "/Users/synthetic/Library/Application Support/com.qodercn.app.stable/User Data/DevToolsActivePort",
  ]);

  assert.deepEqual(
    nativeBrowserPortPaths(
      "doubaowork",
      "/Applications/DoubaoWork.app/Contents/Resources",
      {
        platform: "darwin",
        home: "/Users/synthetic",
        env: {},
      },
    ),
    [],
  );
});

test("isTarget matches Windows file URLs across drive case and verbatim prefixes while rejecting non-main pages", () => {
  for (const [app, resources, url] of [
    [
      "workbuddy",
      "D:\\install\\WorkBuddy\\resources",
      "file:///d:/install/WorkBuddy/resources/app.asar/renderer/index.html?view=chat#top",
    ],
    [
      "workbuddy-ai",
      "\\\\?\\C:\\Program Files\\WorkBuddy AI\\resources",
      "file:///c:/Program%20Files/WorkBuddy%20AI/resources/app.asar/renderer/index.html",
    ],
    [
      "qoder",
      "C:\\Program Files\\Qoder CN\\resources",
      "file:///c:/program%20files/qoder%20cn/resources/app.asar/out/renderer/index.html",
    ],
  ]) {
    assert.equal(
      isTarget({ type: "page", url }, resources, app, "win32"),
      true,
    );
    assert.equal(
      isTarget(
        { type: "page", url: url.replace("index.html", "preview.html") },
        resources,
        app,
        "win32",
      ),
      false,
    );
  }
});

function startMockCdpServer(expectedPath, handler) {
  const server = http.createServer((_req, res) => {
    res.writeHead(404);
    res.end();
  });
  const sockets = new Set();
  const encodeServerFrame = (opcode, payload) => {
    const body = Buffer.isBuffer(payload)
      ? payload
      : Buffer.from(payload, "utf8");
    let header;
    if (body.length < 126) {
      header = Buffer.from([0x80 | opcode, body.length]);
    } else if (body.length < 65536) {
      header = Buffer.alloc(4);
      header[0] = 0x80 | opcode;
      header[1] = 126;
      header.writeUInt16BE(body.length, 2);
    } else {
      header = Buffer.alloc(10);
      header[0] = 0x80 | opcode;
      header[1] = 127;
      header.writeBigUInt64BE(BigInt(body.length), 2);
    }
    return Buffer.concat([header, body]);
  };
  server.on("upgrade", (req, socket) => {
    if (req.url !== expectedPath) {
      socket.write("HTTP/1.1 404 Not Found\r\n\r\n");
      socket.destroy();
      return;
    }
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
    const key = req.headers["sec-websocket-key"];
    const accept = crypto
      .createHash("sha1")
      .update(`${key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`)
      .digest("base64");
    socket.write(
      "HTTP/1.1 101 Switching Protocols\r\n" +
        "Upgrade: websocket\r\n" +
        "Connection: Upgrade\r\n" +
        `Sec-WebSocket-Accept: ${accept}\r\n\r\n`,
    );
    let buffer = Buffer.alloc(0);
    socket.on("data", (chunk) => {
      buffer = Buffer.concat([buffer, chunk]);
      while (buffer.length >= 2) {
        const opcode = buffer[0] & 0x0f;
        const masked = (buffer[1] & 0x80) !== 0;
        let len = buffer[1] & 0x7f;
        let offset = 2;
        if (len === 126) {
          if (buffer.length < 4) return;
          len = buffer.readUInt16BE(2);
          offset = 4;
        } else if (len === 127) {
          if (buffer.length < 10) return;
          len = Number(buffer.readBigUInt64BE(2));
          offset = 10;
        }
        const total = offset + (masked ? 4 : 0) + len;
        if (buffer.length < total) return;
        const mask = masked ? buffer.subarray(offset, offset + 4) : null;
        const raw = Buffer.from(
          buffer.subarray(offset + (masked ? 4 : 0), total),
        );
        buffer = buffer.subarray(total);
        if (mask) {
          for (let i = 0; i < raw.length; i++) raw[i] ^= mask[i & 3];
        }
        if (opcode === 8) {
          socket.end(encodeServerFrame(8, Buffer.alloc(0)));
          return;
        }
        if (opcode === 1) {
          const message = JSON.parse(raw.toString("utf8"));
          const reply = handler(message);
          if (reply !== undefined) {
            socket.write(encodeServerFrame(1, JSON.stringify(reply)));
          }
        }
      }
    });
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      resolve({
        port,
        close: () =>
          new Promise((done) => {
            for (const s of sockets) s.destroy();
            server.close(() => done());
          }),
      });
    });
  });
}

test("pure-Node loopback WebSocket fallback connects and exchanges BrowserPipe RPC without global WebSocket", async () => {
  const endpointPath = "/devtools/browser/synthetic-fallback";
  const server = await startMockCdpServer(endpointPath, (msg) => ({
    id: msg.id,
    result: { echo: msg.method, large: "x".repeat(400) },
  }));
  try {
    const endpoint = `ws://127.0.0.1:${server.port}${endpointPath}`;
    const socket = await openLoopbackWebSocket(endpoint, 2000, undefined);
    const pipe = new BrowserPipe(socket);
    const result = await pipe.call("SystemInfo.getProcessInfo");
    assert.equal(result.echo, "SystemInfo.getProcessInfo");
    assert.equal(result.large.length, 400);
    pipe.close();
  } finally {
    await server.close();
  }
});

test("nativeBrowserPipe skips stale or foreign-PID ports and verifies the matching PID across WorkBuddy, WorkBuddy AI and Qoder", async () => {
  for (const app of ["workbuddy", "workbuddy-ai", "qoder"]) {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), `varyai-mc-${app}-`));
    const expectedPid = 43210;
    const staleServer = await startMockCdpServer(
      "/devtools/browser/stale-pid",
      (msg) => ({
        id: msg.id,
        result: { processInfo: [{ type: "browser", id: 99999 }] },
      }),
    );
    const liveServer = await startMockCdpServer(
      "/devtools/browser/live-pid",
      (msg) => ({
        id: msg.id,
        result: { processInfo: [{ type: "browser", id: expectedPid }] },
      }),
    );
    try {
      const stalePath = path.join(tmp, "stale", "DevToolsActivePort");
      const livePath = path.join(tmp, "live", "DevToolsActivePort");
      fs.mkdirSync(path.dirname(stalePath), { recursive: true });
      fs.mkdirSync(path.dirname(livePath), { recursive: true });
      fs.writeFileSync(
        stalePath,
        `${staleServer.port}\n/devtools/browser/stale-pid\n`,
      );
      fs.writeFileSync(
        livePath,
        `${liveServer.port}\n/devtools/browser/live-pid\n`,
      );
      const pipe = await nativeBrowserPipe(
        { pid: expectedPid, isAlive: () => true },
        app,
        tmp,
        {
          candidatePaths: [stalePath, livePath],
          timeoutMs: 3000,
          WebSocketClass: undefined,
        },
      );
      const info = await pipe.call("SystemInfo.getProcessInfo");
      assert.equal(info.processInfo[0].id, expectedPid);
      pipe.close();

      await assert.rejects(
        nativeBrowserPipe(
          { pid: expectedPid, isAlive: () => false },
          app,
          tmp,
          {
            candidatePaths: [stalePath],
            timeoutMs: 500,
          },
        ),
        /^Error: target_exited$/,
      );
      await assert.rejects(
        nativeBrowserPipe({ pid: expectedPid, isAlive: () => true }, app, tmp, {
          candidatePaths: [path.join(tmp, "missing", "DevToolsActivePort")],
          timeoutMs: 120,
        }),
        /^Error: port_timeout$/,
      );
    } finally {
      await staleServer.close();
      await liveServer.close();
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  }
});

test("agent.cjs CLI attach mode reports sanitized reasons on missing resources without leaking paths", async () => {
  const { execFileSync } = require("node:child_process");
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "varyai-mc-cli-"));
  const secretDir = path.join(tmp, "private-user-dir");
  const controlDir = path.join(tmp, "control");
  fs.mkdirSync(secretDir, { recursive: true });
  fs.mkdirSync(controlDir, { recursive: true });
  const fakeExe = path.join(secretDir, "WorkBuddy.exe");
  fs.writeFileSync(fakeExe, "synthetic");
  fs.writeFileSync(
    path.join(controlDir, "plan.json"),
    JSON.stringify({
      app: "workbuddy",
      revision: "a".repeat(64),
      model: "synthetic-model",
      restore: false,
    }),
  );
  try {
    let stderr = "";
    try {
      execFileSync(
        process.execPath,
        [
          path.join(__dirname, "agent.cjs"),
          fakeExe,
          controlDir,
          `--attach-pid=${process.pid}`,
        ],
        { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] },
      );
      assert.fail("expected non-zero exit when resources/app.asar is absent");
    } catch (error) {
      stderr = error.stderr || "";
      assert.equal(error.status, 1);
    }
    assert.equal(stderr.trim(), "reason=missing_resources");
    assert.ok(!stderr.includes("private-user-dir"));
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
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
  assert.ok(calls[0].params.expression.includes('providerKey === "varyai"'));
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

  liveCalls.length = 0;
  cachedValues.clear();
  const stale = makeScope({ cache: [], live: [] });
  stale.qoderDesktop.listChatModels = async (options) => {
    assert.equal(options.forceRefresh, true);
    assert.equal(options.executionHostKind, "local");
    liveCalls.push("full");
    return [
      {
        enabled: true,
        key: "byok:varyai/fresh",
        byok: { providerKey: "varyai", modelKey: plan.model },
      },
    ];
  };
  assert.equal(
    await apply(makePipe(stale), "session", plan),
    "byok:varyai/fresh",
  );
  assert.deepEqual(liveCalls, ["cache", "live", "full"]);
  const account = "qoder:chat-composer:selected-model:account:demo%3A1";
  stale.qoderDesktop.getAuthState = async () => ({
    status: "signed-in",
    user: { id: "demo:1" },
  });
  cachedValues.set(account, '"byok:varyai/routing"');
  let reloads = 0;
  await apply(
    makePipe(stale),
    "session",
    plan,
    "byok:varyai/fresh",
    () => reloads++,
  );
  assert.equal(reloads, 1);
  assert.equal(cachedValues.get(account), '"byok:varyai/fresh"');
  await apply(makePipe(stale), "session", plan, "byok:varyai/fresh");
  cachedValues.set(account, '"manual"');
  await apply(makePipe(stale), "session", plan, "byok:varyai/fresh");
  assert.equal(cachedValues.get(account), '"manual"');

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
