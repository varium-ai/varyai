#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const WINDOWS = process.platform === "win32";
const DEFAULT_MAX_CMD_CHARS = WINDOWS ? 20_000 : 512_000;

function runChecked(command, args, options = {}) {
  const result = spawnSync(command, args, {
    encoding: "utf8",
    maxBuffer: 256 * 1024 * 1024,
    ...options,
  });
  if (result.error) {
    throw new Error(`Failed to spawn ${command}: ${result.error.message}`);
  }
  if (result.status !== 0) {
    const stderr = (result.stderr || "").trim();
    const stdout = (result.stdout || "").trim();
    throw new Error(
      `Command failed (exit ${result.status}): ${command} ${args.join(" ")}\n${stderr || stdout}`,
    );
  }
  return result;
}

function resolveNativeTar() {
  if (WINDOWS) {
    const systemTar = path.join(
      process.env.SystemRoot || "C:\\Windows",
      "System32",
      "tar.exe",
    );
    if (fs.existsSync(systemTar)) {
      return systemTar;
    }
  }
  return "tar";
}

function resolveZstd() {
  if (WINDOWS) {
    for (const candidate of [
      "C:\\Program Files\\Git\\usr\\bin\\zstd.exe",
      "C:\\msys64\\usr\\bin\\zstd.exe",
    ]) {
      if (fs.existsSync(candidate)) {
        return candidate;
      }
    }
  }
  return "zstd";
}

export function parseShardSpec(spec) {
  const match = /^(\d+)\/(\d+)$/.exec(String(spec || "").trim());
  if (!match) {
    throw new Error(
      `Invalid --shard specification "${spec}" (expected i/N, e.g. 1/4)`,
    );
  }
  const index = Number(match[1]);
  const total = Number(match[2]);
  if (
    !Number.isInteger(index) ||
    !Number.isInteger(total) ||
    total < 1 ||
    index < 1 ||
    index > total
  ) {
    throw new Error(
      `Out-of-range --shard specification "${spec}" (1 <= i <= N)`,
    );
  }
  return { index, total };
}

export function parseLibtestList(output) {
  const names = [];
  for (const rawLine of String(output || "").split(/\r?\n/)) {
    const line = rawLine.trim();
    if (line.endsWith(": test")) {
      names.push(line.slice(0, -": test".length));
    }
  }
  names.sort();
  return names;
}

const HEAVY_TEST_PATTERNS = [
  "proxy::request_body_limit_tests::",
  "proxy::qoder_tls::",
  "proxy::server::",
  "proxy::workbuddy::",
  "profile_bundle::",
  "provider_service::",
  "proxy_commands::",
];

function isHeavyTest(name) {
  return HEAVY_TEST_PATTERNS.some((pattern) => name.includes(pattern));
}

export function selectShardTests(sortedNames, shardIndex, shardTotal) {
  // Distribute known slow tests across distinct shards first so no shard gets
  // clustered with multiple 100 MiB payload or heavy integration tests.
  const heavy = [];
  const normal = [];
  for (const name of sortedNames) {
    if (isHeavyTest(name)) {
      heavy.push(name);
    } else {
      normal.push(name);
    }
  }
  const ordered = [...heavy, ...normal];
  const selected = [];
  for (let i = 0; i < ordered.length; i += 1) {
    if ((i % shardTotal) + 1 === shardIndex) {
      selected.push(ordered[i]);
    }
  }
  selected.sort();
  return selected;
}

export function batchTestNames(
  names,
  maxCmdChars = DEFAULT_MAX_CMD_CHARS,
  baseOverhead = 512,
) {
  if (names.length === 0) {
    return [];
  }
  const limit = Math.max(baseOverhead + 256, maxCmdChars);
  const batches = [];
  let current = [];
  let currentChars = baseOverhead;

  for (const name of names) {
    // Account for quoting and separating space on Windows/POSIX command lines.
    const addition = name.length + 3;
    if (current.length > 0 && currentChars + addition > limit) {
      batches.push(current);
      current = [];
      currentChars = baseOverhead;
    }
    current.push(name);
    currentChars += addition;
  }
  if (current.length > 0) {
    batches.push(current);
  }
  return batches;
}

export function collectHarnessMap(metadataJson) {
  const map = new Map();
  const packages = Array.isArray(metadataJson?.packages)
    ? metadataJson.packages
    : [];
  for (const pkg of packages) {
    const manifestPath = path.resolve(pkg.manifest_path);
    const manifestDir = path.dirname(manifestPath);
    for (const target of pkg.targets || []) {
      for (const kind of target.kind || []) {
        map.set(`${manifestPath}\0${kind}\0${target.name}`, {
          packageName: pkg.name,
          harness: target.harness !== false,
          manifestDir,
        });
      }
    }
  }
  return map;
}

export function parseCargoArtifacts(ndjson, repoRoot, harnessMap) {
  const byExecutable = new Map();
  for (const line of String(ndjson || "").split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed.startsWith("{")) {
      continue;
    }
    let msg;
    try {
      msg = JSON.parse(trimmed);
    } catch {
      continue;
    }
    if (
      msg.reason !== "compiler-artifact" ||
      !msg.profile?.test ||
      !msg.executable
    ) {
      continue;
    }
    const targetName = msg.target?.name || path.basename(msg.executable);
    const kind =
      Array.isArray(msg.target?.kind) && msg.target.kind.length > 0
        ? msg.target.kind[0]
        : "test";
    const resolvedManifest = msg.manifest_path
      ? path.resolve(msg.manifest_path)
      : "";
    const meta = harnessMap.get(`${resolvedManifest}\0${kind}\0${targetName}`);
    const packageName =
      meta?.packageName ||
      (resolvedManifest
        ? path.basename(path.dirname(resolvedManifest))
        : targetName);
    const manifestDir =
      meta?.manifestDir ||
      (resolvedManifest ? path.dirname(resolvedManifest) : repoRoot);
    const manifestRelDir =
      path.relative(repoRoot, manifestDir).split(path.sep).join("/") || ".";
    byExecutable.set(msg.executable, {
      packageName,
      targetName,
      kind,
      harness: meta ? meta.harness : true,
      manifestRelDir,
      executable: msg.executable,
    });
  }
  return [...byExecutable.values()].sort(
    (a, b) =>
      a.packageName.localeCompare(b.packageName) ||
      a.kind.localeCompare(b.kind) ||
      a.targetName.localeCompare(b.targetName),
  );
}

function packArchive(stageDir, archivePath) {
  const tarBin = resolveNativeTar();
  const zstdBin = resolveZstd();
  fs.mkdirSync(path.dirname(archivePath), { recursive: true });
  const rawTar = `${archivePath}.raw.tar`;
  fs.rmSync(rawTar, { force: true });
  fs.rmSync(archivePath, { force: true });
  runChecked(tarBin, ["-cf", rawTar, "-C", stageDir, "."]);
  runChecked(zstdBin, ["-1", "-T0", "-f", "--rm", rawTar, "-o", archivePath]);
}

function unpackArchive(archivePath, outDir) {
  const tarBin = resolveNativeTar();
  const zstdBin = resolveZstd();
  fs.mkdirSync(outDir, { recursive: true });
  const rawTar = path.join(outDir, ".unpacked-tests.tar");
  fs.rmSync(rawTar, { force: true });
  runChecked(zstdBin, ["-d", "-f", archivePath, "-o", rawTar]);
  try {
    runChecked(tarBin, ["-xf", rawTar, "-C", outDir]);
  } finally {
    fs.rmSync(rawTar, { force: true });
  }
}

function cmdPack(args) {
  const manifestPath = path.resolve(
    args.manifestPath || "src-tauri/Cargo.toml",
  );
  const archivePath = path.resolve(args.archive);
  const repoRoot = path.resolve(args.repoRoot || process.cwd());

  const metaRes = runChecked("cargo", [
    "metadata",
    "--no-deps",
    "--format-version",
    "1",
    "--manifest-path",
    manifestPath,
  ]);
  const harnessMap = collectHarnessMap(JSON.parse(metaRes.stdout));

  const buildStart = Date.now();
  const buildRes = spawnSync(
    "cargo",
    [
      "test",
      "--workspace",
      "--lib",
      "--tests",
      "--no-run",
      "--message-format=json-render-diagnostics",
      "--manifest-path",
      manifestPath,
    ],
    {
      encoding: "utf8",
      maxBuffer: 256 * 1024 * 1024,
      stdio: ["ignore", "pipe", "inherit"],
    },
  );
  if (buildRes.error) {
    throw buildRes.error;
  }
  if (buildRes.status !== 0) {
    process.exit(buildRes.status ?? 1);
  }

  const artifacts = parseCargoArtifacts(buildRes.stdout, repoRoot, harnessMap);
  if (artifacts.length === 0) {
    throw new Error(
      "No compiled Rust test binaries discovered from cargo output",
    );
  }

  const stageDir = fs.mkdtempSync(
    path.join(os.tmpdir(), "varyai-rust-tests-pack-"),
  );
  try {
    const manifestEntries = [];
    for (const item of artifacts) {
      const fileName = path.basename(item.executable);
      const dest = path.join(stageDir, fileName);
      fs.copyFileSync(item.executable, dest);
      if (!WINDOWS) {
        fs.chmodSync(dest, 0o755);
      }
      manifestEntries.push({
        packageName: item.packageName,
        targetName: item.targetName,
        kind: item.kind,
        harness: item.harness,
        manifestRelDir: item.manifestRelDir,
        fileName,
      });
    }
    fs.writeFileSync(
      path.join(stageDir, "manifest.json"),
      `${JSON.stringify({ version: 1, binaries: manifestEntries }, null, 2)}\n`,
      "utf8",
    );

    const packStart = Date.now();
    packArchive(stageDir, archivePath);
    const sizeMb = (fs.statSync(archivePath).size / (1024 * 1024)).toFixed(1);
    const buildSec = ((packStart - buildStart) / 1000).toFixed(1);
    const packSec = ((Date.now() - packStart) / 1000).toFixed(1);
    console.log(
      `Packed ${manifestEntries.length} test binaries into ${archivePath} (${sizeMb} MiB; build ${buildSec}s, archive ${packSec}s)`,
    );
  } finally {
    fs.rmSync(stageDir, { recursive: true, force: true });
  }
}

function cmdRun(args) {
  const archivePath = path.resolve(args.archive);
  const repoRoot = path.resolve(args.repoRoot || process.cwd());
  const { index: shardIndex, total: shardTotal } = parseShardSpec(args.shard);
  const maxCmdChars = Number(args.maxCmdChars || DEFAULT_MAX_CMD_CHARS);

  const extractDir = fs.mkdtempSync(
    path.join(os.tmpdir(), "varyai-rust-tests-run-"),
  );
  try {
    const unpackStart = Date.now();
    unpackArchive(archivePath, extractDir);
    const manifestPath = path.join(extractDir, "manifest.json");
    const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
    const binaries = Array.isArray(manifest.binaries) ? manifest.binaries : [];
    console.log(
      `[shard ${shardIndex}/${shardTotal}] Unpacked ${binaries.length} test binaries in ${((Date.now() - unpackStart) / 1000).toFixed(1)}s`,
    );

    let totalSelected = 0;
    let totalDiscovered = 0;
    const failures = [];

    for (const entry of binaries) {
      const binPath = path.join(extractDir, entry.fileName);
      if (!WINDOWS) {
        fs.chmodSync(binPath, 0o755);
      }
      const cwd = path.resolve(repoRoot, entry.manifestRelDir || ".");
      const env = {
        ...process.env,
        CARGO_MANIFEST_DIR: cwd,
        CARGO_PKG_NAME: entry.packageName,
        RUST_MIN_STACK: process.env.RUST_MIN_STACK || "16777216",
      };
      const label = `${entry.packageName} (${entry.kind}:${entry.targetName})`;

      if (entry.harness === false) {
        if (shardIndex !== 1) {
          continue;
        }
        const t0 = Date.now();
        const res = spawnSync(binPath, [], { cwd, env, stdio: "inherit" });
        const sec = ((Date.now() - t0) / 1000).toFixed(2);
        if (res.error || res.status !== 0) {
          failures.push(
            `${label} (harness=false, exit ${res.status ?? "err"})`,
          );
        } else {
          console.log(
            `[shard ${shardIndex}/${shardTotal}] PASS ${label} (harness=false, ${sec}s)`,
          );
        }
        continue;
      }

      const listRes = runChecked(binPath, ["--list", "--format", "terse"], {
        cwd,
        env,
      });
      const allTests = parseLibtestList(listRes.stdout);
      totalDiscovered += allTests.length;
      const selected = selectShardTests(allTests, shardIndex, shardTotal);
      totalSelected += selected.length;
      if (selected.length === 0) {
        continue;
      }

      const batches = batchTestNames(
        selected,
        maxCmdChars,
        binPath.length + 64,
      );
      const t0 = Date.now();
      let binaryFailed = false;
      for (let b = 0; b < batches.length; b += 1) {
        const batchArgs = ["--quiet", "--exact", ...batches[b]];
        const res = spawnSync(binPath, batchArgs, {
          cwd,
          env,
          stdio: "inherit",
        });
        if (res.error || res.status !== 0) {
          binaryFailed = true;
          failures.push(
            `${label} batch ${b + 1}/${batches.length} (exit ${res.status ?? res.error?.message})`,
          );
        }
      }
      const sec = ((Date.now() - t0) / 1000).toFixed(2);
      const status = binaryFailed ? "FAIL" : "PASS";
      console.log(
        `[shard ${shardIndex}/${shardTotal}] ${status} ${label}: ${selected.length}/${allTests.length} tests (${batches.length} batch${batches.length === 1 ? "" : "es"}, ${sec}s)`,
      );
    }

    console.log(
      `[shard ${shardIndex}/${shardTotal}] Summary: ran ${totalSelected}/${totalDiscovered} tests across ${binaries.length} binaries; failures=${failures.length}`,
    );
    if (failures.length > 0) {
      for (const failure of failures) {
        console.error(`  FAILED: ${failure}`);
      }
      process.exit(1);
    }
  } finally {
    fs.rmSync(extractDir, { recursive: true, force: true });
  }
}

function parseCliArgs(argv) {
  const [command, ...rest] = argv;
  const opts = {};
  for (let i = 0; i < rest.length; i += 1) {
    const token = rest[i];
    if (token === "--manifest-path") {
      opts.manifestPath = rest[++i];
    } else if (token === "--archive") {
      opts.archive = rest[++i];
    } else if (token === "--shard") {
      opts.shard = rest[++i];
    } else if (token === "--repo-root") {
      opts.repoRoot = rest[++i];
    } else if (token === "--max-cmd-chars") {
      opts.maxCmdChars = rest[++i];
    } else {
      throw new Error(`Unknown argument: ${token}`);
    }
  }
  return { command, opts };
}

const isEntrypoint =
  process.argv[1] &&
  fs.realpathSync(process.argv[1]) ===
    fs.realpathSync(fileURLToPath(import.meta.url));

if (isEntrypoint) {
  try {
    const { command, opts } = parseCliArgs(process.argv.slice(2));
    if (command === "pack") {
      if (!opts.archive) {
        throw new Error("pack requires --archive <path>");
      }
      cmdPack(opts);
    } else if (command === "run") {
      if (!opts.archive || !opts.shard) {
        throw new Error("run requires --archive <path> and --shard <i/N>");
      }
      cmdRun(opts);
    } else {
      throw new Error(
        "Usage: node scripts/ci-rust-sharded-tests.mjs <pack|run> --archive <file.tar.zst> [--shard i/N] [--manifest-path src-tauri/Cargo.toml]",
      );
    }
  } catch (err) {
    console.error(err instanceof Error ? err.message : String(err));
    process.exit(1);
  }
}
