"use strict";
const crypto = require("node:crypto");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { spawn } = require("node:child_process");
const { pathToFileURL } = require("node:url");
const { applyDefault } = require("./renderer.cjs");
const { applyConversationDefault } = require("./conversations.cjs");

const MAX_MESSAGE_BYTES = 1024 * 1024;
const WS_MAGIC = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const SAFE_REASONS = new Set([
  "invalid_plan",
  "invalid_attach_pid",
  "missing_resources",
  "spawn_error",
  "unsupported_app",
  "target_exited",
  "port_timeout",
  "model_default_unavailable",
]);

function stripWindowsVerbatimPrefix(value) {
  return typeof value === "string"
    ? value.replace(/^\\\\\?\\(?=[A-Za-z]:[\\/])/, "")
    : "";
}

function expectedFileUrl(resources, relative, platform = process.platform) {
  const cleaned = stripWindowsVerbatimPrefix(resources);
  if (platform === "win32" || /^[A-Za-z]:[\\/]/.test(cleaned)) {
    const joined = path.win32.join(cleaned, "app.asar", relative);
    const segments = joined.split(/[\\/]+/);
    const [drive, ...rest] = segments;
    return `file:///${drive}/${rest.map((part) => encodeURIComponent(part)).join("/")}`;
  }
  return pathToFileURL(path.join(cleaned, "app.asar", relative)).href;
}

function isTarget(target, resources, app, platform = process.platform) {
  if (target.type !== "page") return false;
  try {
    const url = new URL(target.url);
    if (app === "qoder" && url.protocol === "qoder-cn-app:") {
      return (
        url.hostname === "renderer" &&
        url.pathname === "/index.html" &&
        url.searchParams.get("workbenchScope") === "primary"
      );
    }
    url.search = "";
    url.hash = "";
    const relative =
      app === "qoder" ? "out/renderer/index.html" : "renderer/index.html";
    const expected = expectedFileUrl(resources, relative, platform);
    if (platform === "win32" || /^file:\/\/\/[A-Za-z]:\//.test(expected)) {
      return (
        url.protocol === "file:" &&
        url.href.toLowerCase() === expected.toLowerCase()
      );
    }
    return url.href === expected;
  } catch {
    return false;
  }
}

class Pipe {
  constructor(input, output) {
    this.input = input;
    this.pending = new Map();
    this.next = 0;
    this.closed = false;
    this.onClose = null;
    let buffer = "";
    output.setEncoding("utf8");
    output.on("data", (chunk) => {
      buffer += chunk;
      if (buffer.length > MAX_MESSAGE_BYTES) return this.close();
      let end;
      while ((end = buffer.indexOf("\0")) >= 0) {
        const message = buffer.slice(0, end);
        buffer = buffer.slice(end + 1);
        try {
          const value = JSON.parse(message),
            task = this.pending.get(value.id);
          if (!task) continue;
          this.pending.delete(value.id);
          clearTimeout(task.timer);
          value.error
            ? task.reject(Error("model_default_unavailable"))
            : task.resolve(value.result);
        } catch {
          /* Protocol events have no model data to forward. */
        }
      }
    });
    for (const stream of [input, output])
      stream.on("error", () => this.close());
    output.on("end", () => this.close());
  }
  call(method, params = {}, sessionId, timeoutMs = 5000) {
    const id = ++this.next;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(Error("model_default_unavailable"));
      }, timeoutMs);
      this.pending.set(id, { resolve, reject, timer });
      this.input.write(
        JSON.stringify({
          id,
          method,
          params,
          ...(sessionId ? { sessionId } : {}),
        }) + "\0",
      );
    });
  }
  close() {
    if (this.closed) return;
    this.closed = true;
    for (const task of this.pending.values()) {
      clearTimeout(task.timer);
      task.reject(Error("model_default_unavailable"));
    }
    this.pending.clear();
    this.onClose?.();
  }
}

function readPlan(directory) {
  try {
    const text = fs.readFileSync(path.join(directory, "plan.json"), "utf8");
    if (text.length > 8192) throw Error("invalid_plan");
    const plan = JSON.parse(text);
    if (
      !["workbuddy", "workbuddy-ai", "qoder"].includes(plan.app) ||
      !/^[a-f0-9]{64}$/.test(plan.revision) ||
      typeof plan.restore !== "boolean" ||
      typeof plan.model !== "string" ||
      plan.model.length > 512
    )
      throw Error("invalid_plan");
    return plan;
  } catch {
    throw Error("invalid_plan");
  }
}

function resourcesFor(executable) {
  return process.platform === "darwin"
    ? path.resolve(executable, "../../Resources")
    : path.join(path.dirname(executable), "resources");
}

function parseAttachPid(args = []) {
  if (!Array.isArray(args) || args.length === 0) return null;
  const hasAttach = args.some(
    (arg) => typeof arg === "string" && arg.startsWith("--attach-pid"),
  );
  if (!hasAttach) return null;
  if (args.length !== 1) throw Error("invalid_attach_pid");
  const match = /^--attach-pid=([1-9]\d{0,9})$/.exec(args[0]);
  if (!match) throw Error("invalid_attach_pid");
  const pid = Number(match[1]);
  if (!Number.isSafeInteger(pid) || pid <= 0 || pid > 0x7fffffff)
    throw Error("invalid_attach_pid");
  return pid;
}

function isProcessAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return error?.code !== "ESRCH";
  }
}

// Serialized into Qoder. Composer live refreshes can still reuse stale BYOK rows.
async function resolveQoderModel(model) {
  const api = globalThis.qoderDesktop;
  if (!api) return null;
  const local = { workspaceDirectories: [], executionHostKind: "local" };
  const queries = [
    () => api.listChatComposerModels({ ...local, fetchStrategy: "cache" }),
    () => api.listChatComposerModels({ ...local, fetchStrategy: "live" }),
    () => api.listChatModels({ ...local, forceRefresh: true }),
  ];
  for (const query of queries) {
    let rows;
    try {
      rows = await query();
    } catch {
      continue;
    }
    if (!Array.isArray(rows)) continue;
    const own = rows.filter(
      (row) =>
        row?.byok?.providerKey === "varyai" && row.byok.modelKey === model,
    );
    if (!own.length) continue;
    const [row] = own;
    return own.length === 1 &&
      row.enabled === true &&
      typeof row.key === "string" &&
      row.key.startsWith("byok:")
      ? row.key
      : null;
  }
  return null;
}

async function nativeKey(pipe, sessionId, model) {
  // Return only one verified managed-provider key, never the native catalog or account state.
  const result = await pipe.call(
    "Runtime.evaluate",
    {
      expression: `(${resolveQoderModel.toString()})(${JSON.stringify(model)})`,
      awaitPromise: true,
      returnByValue: true,
    },
    sessionId,
    15000,
  );
  return result.result?.value;
}

async function apply(
  pipe,
  sessionId,
  plan,
  verifiedKey,
  reload,
  corrected = false,
) {
  const key =
    plan.app === "qoder" && !plan.restore
      ? (verifiedKey ?? (await nativeKey(pipe, sessionId, plan.model)))
      : undefined;
  if (plan.app === "qoder" && !plan.restore && !key)
    throw Error("model_default_unavailable");
  const rendererPlan = JSON.stringify({
    ...plan,
    ...(key ? { nativeKey: key, verifyAccount: !!verifiedKey, corrected } : {}),
  });
  const result = await pipe.call(
    "Runtime.evaluate",
    {
      expression: `(async()=>{
        const plan = ${rendererPlan};
        const selection = await (${applyDefault.toString()})(globalThis, plan);
        if (plan.app === "qoder") return selection;
        return (${applyConversationDefault.toString()})(globalThis, plan);
      })()`,
      awaitPromise: true,
      returnByValue: true,
    },
    sessionId,
  );
  if (result.exceptionDetails || result.result?.value?.applied !== true)
    throw Error("model_default_unavailable");
  if (result.result.value.reload) {
    if (!reload || corrected) throw Error("model_default_unavailable");
    await reload();
  }
  return key;
}

function spawnDesktop(
  executable,
  inherited = process.env,
  launch = spawn,
  nativeArguments = [],
) {
  // Windows Electron checks the presence of ELECTRON_RUN_AS_NODE, even if empty.
  const env = Object.fromEntries(
    Object.entries(inherited).filter(([name]) => {
      const key = name.toUpperCase();
      return key !== "ELECTRON_RUN_AS_NODE" && key !== "NODE_OPTIONS";
    }),
  );
  if (nativeArguments.length) {
    // Native lifecycle clients use loopback DevToolsActivePort without inherited private pipes.
    return launch(executable, [...nativeArguments], {
      stdio: ["ignore", "ignore", "ignore"],
      detached: true,
      env,
      windowsHide: false,
    });
  }
  // Fallback private-pipe transport when no loopback debugging arguments are supplied.
  return launch(executable, ["--remote-debugging-pipe"], {
    stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"],
    env,
    windowsHide: false,
  });
}

function nativeBrowserEndpoint(source) {
  const [port, endpoint] = source.split(/\r?\n/);
  return /^\d+$/.test(port) &&
    Number(port) > 0 &&
    Number(port) <= 65535 &&
    /^\/devtools\/browser\/[A-Za-z0-9-]+$/.test(endpoint)
    ? `ws://127.0.0.1:${Number(port)}${endpoint}`
    : null;
}

function parseLoopbackEndpoint(endpoint) {
  const match =
    /^ws:\/\/127\.0\.0\.1:(\d+)(\/devtools\/browser\/[A-Za-z0-9-]+)$/.exec(
      endpoint,
    );
  if (!match) return null;
  const port = Number(match[1]);
  if (!Number.isInteger(port) || port <= 0 || port > 65535) return null;
  return { port, pathname: match[2] };
}

function encodeClientFrame(opcode, payload) {
  const body = Buffer.isBuffer(payload)
    ? payload
    : Buffer.from(payload, "utf8");
  const mask = crypto.randomBytes(4);
  let header;
  if (body.length < 126) {
    header = Buffer.from([0x80 | opcode, 0x80 | body.length]);
  } else if (body.length < 65536) {
    header = Buffer.alloc(4);
    header[0] = 0x80 | opcode;
    header[1] = 0x80 | 126;
    header.writeUInt16BE(body.length, 2);
  } else {
    header = Buffer.alloc(10);
    header[0] = 0x80 | opcode;
    header[1] = 0x80 | 127;
    header.writeBigUInt64BE(BigInt(body.length), 2);
  }
  const masked = Buffer.allocUnsafe(body.length);
  for (let i = 0; i < body.length; i++) masked[i] = body[i] ^ mask[i & 3];
  return Buffer.concat([header, mask, masked]);
}

class LoopbackWebSocket {
  constructor(endpoint) {
    const parsed = parseLoopbackEndpoint(endpoint);
    if (!parsed) throw Error("model_default_unavailable");
    this.readyState = 0;
    this.listeners = new Map();
    this.buffer = Buffer.alloc(0);
    this.upgraded = false;
    this.fragments = null;
    this.fragmentBytes = 0;
    const key = crypto.randomBytes(16).toString("base64");
    const expectedAccept = crypto
      .createHash("sha1")
      .update(key + WS_MAGIC)
      .digest("base64");
    const socket = net.createConnection({
      host: "127.0.0.1",
      port: parsed.port,
    });
    this.socket = socket;
    socket.on("connect", () => {
      socket.write(
        `GET ${parsed.pathname} HTTP/1.1\r\n` +
          `Host: 127.0.0.1:${parsed.port}\r\n` +
          "Upgrade: websocket\r\n" +
          "Connection: Upgrade\r\n" +
          `Sec-WebSocket-Key: ${key}\r\n` +
          "Sec-WebSocket-Version: 13\r\n\r\n",
      );
    });
    socket.on("data", (chunk) => {
      this.buffer = Buffer.concat([this.buffer, chunk]);
      if (!this.upgraded) {
        const headerEnd = this.buffer.indexOf("\r\n\r\n");
        if (headerEnd < 0) {
          if (this.buffer.length > 16384) this.fail();
          return;
        }
        const head = this.buffer.subarray(0, headerEnd).toString("latin1");
        this.buffer = this.buffer.subarray(headerEnd + 4);
        const lines = head.split("\r\n");
        const statusOk = /^HTTP\/1\.1 101\b/.test(lines[0] || "");
        let accept = "";
        for (let i = 1; i < lines.length; i++) {
          const sep = lines[i].indexOf(":");
          if (sep > 0) {
            const name = lines[i].slice(0, sep).trim().toLowerCase();
            if (name === "sec-websocket-accept") {
              accept = lines[i].slice(sep + 1).trim();
            }
          }
        }
        if (!statusOk || accept !== expectedAccept) {
          this.fail();
          return;
        }
        this.upgraded = true;
        this.readyState = 1;
        this.emit("open", {});
      }
      this.drainFrames();
    });
    socket.on("error", () => this.fail());
    socket.on("close", () => {
      if (this.readyState !== 3) {
        this.readyState = 3;
        this.emit("close", {});
      }
    });
  }
  addEventListener(type, listener, options = {}) {
    let entries = this.listeners.get(type);
    if (!entries) {
      entries = [];
      this.listeners.set(type, entries);
    }
    entries.push({ listener, once: Boolean(options?.once) });
  }
  emit(type, event) {
    const entries = this.listeners.get(type);
    if (!entries?.length) return;
    const snapshot = entries.slice();
    this.listeners.set(
      type,
      entries.filter((entry) => !entry.once),
    );
    for (const entry of snapshot) entry.listener(event);
  }
  fail() {
    if (this.readyState !== 3) {
      this.readyState = 3;
      this.socket.destroy();
      this.emit("error", {});
      this.emit("close", {});
    }
  }
  drainFrames() {
    while (this.readyState === 1 && this.buffer.length >= 2) {
      const fin = (this.buffer[0] & 0x80) !== 0;
      const opcode = this.buffer[0] & 0x0f;
      const masked = (this.buffer[1] & 0x80) !== 0;
      if (masked) return this.fail();
      let len = this.buffer[1] & 0x7f;
      let offset = 2;
      if (len === 126) {
        if (this.buffer.length < 4) return;
        len = this.buffer.readUInt16BE(2);
        offset = 4;
      } else if (len === 127) {
        if (this.buffer.length < 10) return;
        const big = this.buffer.readBigUInt64BE(2);
        if (big > BigInt(MAX_MESSAGE_BYTES)) return this.fail();
        len = Number(big);
        offset = 10;
      }
      if (len > MAX_MESSAGE_BYTES) return this.fail();
      if (this.buffer.length < offset + len) return;
      const payload = this.buffer.subarray(offset, offset + len);
      this.buffer = this.buffer.subarray(offset + len);
      if (opcode === 0x8) {
        this.close();
        return;
      }
      if (opcode === 0x9) {
        try {
          this.socket.write(encodeClientFrame(0x0a, payload));
        } catch {
          return this.fail();
        }
        continue;
      }
      if (opcode === 0x0a) continue;
      if (opcode === 0x1) {
        if (fin) {
          this.emit("message", { data: payload.toString("utf8") });
        } else {
          this.fragments = [payload];
          this.fragmentBytes = payload.length;
        }
      } else if (opcode === 0x0 && this.fragments) {
        this.fragmentBytes += payload.length;
        if (this.fragmentBytes > MAX_MESSAGE_BYTES) return this.fail();
        this.fragments.push(payload);
        if (fin) {
          const text = Buffer.concat(this.fragments).toString("utf8");
          this.fragments = null;
          this.fragmentBytes = 0;
          this.emit("message", { data: text });
        }
      } else {
        return this.fail();
      }
    }
  }
  send(text) {
    if (this.readyState !== 1) throw Error("model_default_unavailable");
    this.socket.write(encodeClientFrame(0x1, String(text)));
  }
  close() {
    if (this.readyState >= 2) return;
    const wasOpen = this.readyState === 1;
    this.readyState = 2;
    try {
      if (wasOpen) this.socket.write(encodeClientFrame(0x8, Buffer.alloc(0)));
    } catch {}
    this.readyState = 3;
    this.socket.destroy();
    this.emit("close", {});
  }
}

async function openLoopbackWebSocket(
  endpoint,
  timeoutMs = 2000,
  WebSocketClass = globalThis.WebSocket,
) {
  if (!parseLoopbackEndpoint(endpoint))
    throw Error("model_default_unavailable");
  const Ctor =
    typeof WebSocketClass === "function" ? WebSocketClass : LoopbackWebSocket;
  const socket = new Ctor(endpoint);
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      socket.close();
      reject(Error("model_default_unavailable"));
    }, timeoutMs);
    socket.addEventListener(
      "open",
      () => {
        clearTimeout(timer);
        resolve();
      },
      { once: true },
    );
    socket.addEventListener(
      "error",
      () => {
        clearTimeout(timer);
        reject(Error("model_default_unavailable"));
      },
      { once: true },
    );
  });
  return socket;
}

class BrowserPipe {
  constructor(socket) {
    this.socket = socket;
    this.pending = new Map();
    this.next = 0;
    this.closed = false;
    this.onClose = null;
    socket.addEventListener("message", ({ data }) => {
      if (typeof data !== "string" || data.length > MAX_MESSAGE_BYTES)
        return this.close();
      try {
        const value = JSON.parse(data),
          task = this.pending.get(value.id);
        if (!task) return;
        this.pending.delete(value.id);
        clearTimeout(task.timer);
        value.error
          ? task.reject(Error("model_default_unavailable"))
          : task.resolve(value.result);
      } catch {
        this.close();
      }
    });
    socket.addEventListener("close", () => this.close());
    socket.addEventListener("error", () => this.close());
  }
  call(method, params = {}, sessionId, timeoutMs = 5000) {
    const id = ++this.next;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(Error("model_default_unavailable"));
      }, timeoutMs);
      this.pending.set(id, { resolve, reject, timer });
      try {
        this.socket.send(
          JSON.stringify({
            id,
            method,
            params,
            ...(sessionId ? { sessionId } : {}),
          }),
        );
      } catch {
        clearTimeout(timer);
        this.pending.delete(id);
        reject(Error("model_default_unavailable"));
      }
    });
  }
  close() {
    if (this.closed) return;
    this.closed = true;
    for (const task of this.pending.values()) {
      clearTimeout(task.timer);
      task.reject(Error("model_default_unavailable"));
    }
    this.pending.clear();
    if (this.socket.readyState < 2) this.socket.close();
    this.onClose?.();
  }
}

function qoderProfileDirectoryNames(resources, pathImpl, readFileSync) {
  const names = [];
  if (resources) {
    try {
      const raw = readFileSync(
        pathImpl.join(resources, "product.json"),
        "utf8",
      );
      if (raw.length <= 256 * 1024) {
        const product = JSON.parse(raw);
        const dir = product?.dataDirectoryName;
        if (
          product?.productId === "qoder-cn" &&
          typeof dir === "string" &&
          /^com\.qodercn\.app\.[A-Za-z0-9._-]+$/.test(dir) &&
          !dir.includes("..")
        ) {
          names.push(dir);
        }
      }
    } catch {}
  }
  if (!names.includes("com.qodercn.app.stable")) {
    names.push("com.qodercn.app.stable");
  }
  return names;
}

function nativeBrowserPortPaths(app, resources, options = {}) {
  const platform = options.platform ?? process.platform;
  const home = options.home ?? os.homedir();
  const env = options.env ?? process.env;
  const readFileSync = options.readFileSync ?? fs.readFileSync;
  const pathImpl = platform === "win32" ? path.win32 : path.posix;
  const seen = new Set();
  const paths = [];
  const add = (candidate) => {
    if (
      typeof candidate !== "string" ||
      !candidate ||
      !pathImpl.isAbsolute(candidate)
    )
      return;
    const key = platform === "win32" ? candidate.toLowerCase() : candidate;
    if (seen.has(key)) return;
    seen.add(key);
    paths.push(candidate);
  };
  const osBases =
    platform === "darwin"
      ? home && pathImpl.isAbsolute(home)
        ? [pathImpl.join(home, "Library", "Application Support")]
        : []
      : platform === "win32"
        ? [env.APPDATA, env.LOCALAPPDATA].filter(
            (base) => typeof base === "string" && pathImpl.isAbsolute(base),
          )
        : [];
  const profileRoot = env.VARYAI_MODEL_CONTROL_PROFILE_ROOT;
  if (app === "workbuddy") {
    if (typeof profileRoot === "string" && pathImpl.isAbsolute(profileRoot)) {
      add(pathImpl.join(profileRoot, "app", "session", "DevToolsActivePort"));
    }
    if (home && pathImpl.isAbsolute(home)) {
      add(
        pathImpl.join(
          home,
          ".workbuddy",
          "app",
          "session",
          "DevToolsActivePort",
        ),
      );
      add(
        pathImpl.join(
          home,
          ".codebuddy",
          "app",
          "session",
          "DevToolsActivePort",
        ),
      );
    }
    for (const base of osBases) {
      add(pathImpl.join(base, "WorkBuddy", "DevToolsActivePort"));
      add(pathImpl.join(base, "WorkBuddy", "User Data", "DevToolsActivePort"));
    }
    return paths;
  }
  if (app === "workbuddy-ai") {
    if (typeof profileRoot === "string" && pathImpl.isAbsolute(profileRoot)) {
      add(pathImpl.join(profileRoot, "app", "session", "DevToolsActivePort"));
    }
    if (home && pathImpl.isAbsolute(home)) {
      add(
        pathImpl.join(
          home,
          ".workbuddy-ai",
          "app",
          "session",
          "DevToolsActivePort",
        ),
      );
    }
    for (const base of osBases) {
      for (const folder of ["WorkBuddy AI", "WorkBuddyAI", "WorkBuddy-AI"]) {
        add(pathImpl.join(base, folder, "DevToolsActivePort"));
        add(pathImpl.join(base, folder, "User Data", "DevToolsActivePort"));
      }
    }
    return paths;
  }
  if (app === "qoder") {
    const names = qoderProfileDirectoryNames(resources, pathImpl, readFileSync);
    for (const base of osBases) {
      for (const dirName of names) {
        add(pathImpl.join(base, dirName, "DevToolsActivePort"));
        add(pathImpl.join(base, dirName, "User Data", "DevToolsActivePort"));
      }
    }
    return paths;
  }
  return [];
}

async function nativeBrowserPipe(target, app, resources, options = {}) {
  if (!["workbuddy", "workbuddy-ai", "qoder"].includes(app))
    throw Error("unsupported_app");
  const candidates =
    options.candidatePaths ?? nativeBrowserPortPaths(app, resources, options);
  if (!candidates.length) throw Error("unsupported_app");
  const isAlive =
    typeof target?.isAlive === "function"
      ? target.isAlive
      : () => target?.exitCode === null;
  const targetPid = target?.pid;
  if (!Number.isSafeInteger(targetPid) || targetPid <= 0)
    throw Error("target_exited");
  const hasWebSocketOption = Object.prototype.hasOwnProperty.call(
    options,
    "WebSocketClass",
  );
  const WebSocketClass = hasWebSocketOption
    ? options.WebSocketClass
    : globalThis.WebSocket;
  const timeoutMs = options.timeoutMs ?? 20000;
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline && isAlive()) {
    const ordered = [];
    for (let index = 0; index < candidates.length; index++) {
      const file = candidates[index];
      try {
        const stat = fs.lstatSync(file);
        if (!stat.isFile() || stat.size > 512) continue;
        ordered.push({ file, index, mtimeMs: stat.mtimeMs });
      } catch {}
    }
    ordered.sort((a, b) => b.mtimeMs - a.mtimeMs || a.index - b.index);
    for (const { file } of ordered) {
      let pipe;
      try {
        const endpoint = nativeBrowserEndpoint(fs.readFileSync(file, "utf8"));
        if (!endpoint) continue;
        const socket = await openLoopbackWebSocket(
          endpoint,
          2000,
          WebSocketClass,
        );
        pipe = new BrowserPipe(socket);
        const info = await pipe.call("SystemInfo.getProcessInfo");
        if (
          info.processInfo?.some(
            (p) => p.type === "browser" && p.id === targetPid,
          )
        ) {
          return pipe;
        }
        pipe.close();
      } catch {
        pipe?.close();
      }
    }
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
  throw Error(isAlive() ? "port_timeout" : "target_exited");
}

function reportFailure(error) {
  const code =
    error &&
    typeof error.message === "string" &&
    SAFE_REASONS.has(error.message)
      ? error.message
      : "model_default_unavailable";
  try {
    process.stderr.write(`reason=${code}\n`);
  } catch {}
}

async function run(executable, directory, extraArgs = []) {
  const initial = readPlan(directory),
    resources = resourcesFor(executable);
  const attachPid = parseAttachPid(extraArgs);
  if (
    !path.isAbsolute(executable) ||
    !fs.existsSync(path.join(resources, "app.asar")) ||
    !fs.statSync(path.join(resources, "app.asar")).isFile()
  )
    throw Error("missing_resources");
  let alive = true;
  let target;
  let pipe;
  if (attachPid !== null) {
    target = {
      pid: attachPid,
      isAlive: () => alive && isProcessAlive(attachPid),
    };
    pipe = await nativeBrowserPipe(target, initial.app, resources);
  } else {
    const child = spawnDesktop(executable, process.env, spawn, extraArgs);
    child.on("exit", () => {
      alive = false;
    });
    child.on("error", () => {
      alive = false;
    });
    target = {
      pid: child.pid,
      isAlive: () => alive && child.exitCode === null,
    };
    if (!target.pid) {
      await new Promise((resolve, reject) => {
        child.once("spawn", resolve);
        child.once("error", () => reject(Error("spawn_error")));
      });
      target.pid = child.pid;
    }
    pipe = extraArgs.length
      ? await nativeBrowserPipe(target, initial.app, resources)
      : new Pipe(child.stdio[3], child.stdio[4]);
  }
  pipe.onClose = () => {
    alive = false;
  };
  const sessions = new Map();
  const applied = new Map();
  const preloads = new Map();
  const corrected = new Set();
  let persistedRevision = null;
  let writtenStatus = null;
  const status = (plan, ready) => {
    if (!target.isAlive()) return;
    if (ready) persistedRevision = plan.revision;
    else if (persistedRevision === plan.revision) return;
    const marker = `${plan.revision}:${ready}`;
    if (writtenStatus === marker) return;
    const destination = path.join(directory, "status.json"),
      temporary = destination + `.${process.pid}.tmp`;
    fs.writeFileSync(
      temporary,
      JSON.stringify({ revision: plan.revision, ready, updatedAt: Date.now() }),
      { mode: 0o600 },
    );
    fs.renameSync(temporary, destination);
    writtenStatus = marker;
  };
  while (target.isAlive()) {
    let plan = initial;
    try {
      plan = readPlan(directory);
      if (plan.app !== initial.app) throw Error("invalid_plan");
      // Changed disk catalogs need a fresh native launch before claiming the new default.
      if (plan.revision !== initial.revision && !plan.restore) {
        status(plan, false);
      } else {
        const { targetInfos } = await pipe.call("Target.getTargets");
        const targets = targetInfos.filter((item) =>
          isTarget(item, resources, plan.app),
        );
        let ready = targets.length > 0;
        for (const item of targets) {
          let session = sessions.get(item.targetId);
          if (!session) {
            session = (
              await pipe.call("Target.attachToTarget", {
                targetId: item.targetId,
                flatten: true,
              })
            ).sessionId;
            sessions.set(item.targetId, session);
          }
          const marker = `${item.targetId}:${plan.revision}`;
          try {
            if (plan.restore && preloads.has(item.targetId)) {
              await pipe.call(
                "Page.removeScriptToEvaluateOnNewDocument",
                { identifier: preloads.get(item.targetId) },
                session,
              );
              preloads.delete(item.targetId);
            }
            // Recheck the renderer even when its target ID survives a reload.
            const key = await apply(
              pipe,
              session,
              plan,
              applied.get(marker),
              async () => {
                ready = false;
                await pipe.call("Page.reload", {}, session);
                corrected.add(marker);
              },
              corrected.has(marker),
            );
            applied.set(marker, key);
            if (!plan.restore && !preloads.has(item.targetId)) {
              const source = `(${applyDefault.toString()})(globalThis,${JSON.stringify({ ...plan, ...(key ? { nativeKey: key } : {}) })})`;
              const { identifier } = await pipe.call(
                "Page.addScriptToEvaluateOnNewDocument",
                { source },
                session,
              );
              preloads.set(item.targetId, identifier);
              // Recreate the initial empty composer after the choice is persisted.
              await pipe.call("Page.reload", {}, session);
              ready = false;
            }
          } catch {
            ready = false;
            if (!preloads.has(item.targetId)) applied.delete(marker);
            if (sessions.delete(item.targetId)) {
              try {
                await pipe.call("Target.detachFromTarget", {
                  sessionId: session,
                });
              } catch {}
            }
          }
        }
        status(plan, ready);
      }
    } catch {
      try {
        status(plan, false);
      } catch {}
    }
    await new Promise((resolve) => setTimeout(resolve, 1500));
  }
  pipe.close();
}

if (require.main === module) {
  process.stdout?.on("error", () => {});
  process.stderr?.on("error", () => {});
  run(process.argv[2], process.argv[3], process.argv.slice(4)).catch(
    (error) => {
      reportFailure(error);
      process.exitCode = 1;
    },
  );
}

module.exports = {
  isTarget,
  Pipe,
  readPlan,
  apply,
  resourcesFor,
  spawnDesktop,
  BrowserPipe,
  LoopbackWebSocket,
  openLoopbackWebSocket,
  nativeBrowserEndpoint,
  nativeBrowserPortPaths,
  nativeBrowserPipe,
  parseAttachPid,
};
