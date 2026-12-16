#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Deterministic timestamp range strictly in the past (2020-09-13 to 2023-11-14)
// so Cargo never sees future mtimes while unchanged file content keeps an exact
// mtime match across fresh shallow checkouts (1-in-100M collision space).
const BASE_EPOCH_SEC = 1_600_000_000;
const EPOCH_SPAN_SEC = 100_000_000;

export function deterministicMtimeForBlobSha(blobSha) {
  const prefix = String(blobSha || "")
    .trim()
    .slice(0, 8);
  if (!/^[0-9a-f]{8}$/i.test(prefix)) {
    throw new Error(`Invalid git blob SHA: "${blobSha}"`);
  }
  const hashInt = Number.parseInt(prefix, 16);
  return BASE_EPOCH_SEC + (hashInt % EPOCH_SPAN_SEC);
}

export function restoreGitBlobMtimes(repoRoot, pathSpecs = ["src-tauri"]) {
  const args = ["ls-files", "-s", "-z", "--", ...pathSpecs];
  const res = spawnSync("git", args, {
    cwd: repoRoot,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (res.error) {
    throw new Error(`Failed to run git ls-files: ${res.error.message}`);
  }
  if (res.status !== 0) {
    throw new Error(
      `git ls-files failed (exit ${res.status}): ${res.stderr || ""}`,
    );
  }

  let updated = 0;
  for (const record of res.stdout.split("\0")) {
    if (!record) {
      continue;
    }
    const tabIndex = record.indexOf("\t");
    if (tabIndex === -1) {
      continue;
    }
    const meta = record.slice(0, tabIndex).trim().split(/\s+/);
    const relPath = record.slice(tabIndex + 1);
    const mode = meta[0];
    const blobSha = meta[1];
    // Skip gitlinks/submodules (160000) and symlinks (120000).
    if (!blobSha || mode === "160000" || mode === "120000") {
      continue;
    }
    const fullPath = path.join(repoRoot, relPath);
    if (!fs.existsSync(fullPath)) {
      continue;
    }
    const mtimeSec = deterministicMtimeForBlobSha(blobSha);
    fs.utimesSync(fullPath, mtimeSec, mtimeSec);
    updated += 1;
  }
  return updated;
}

const isEntrypoint =
  process.argv[1] &&
  fs.realpathSync(process.argv[1]) ===
    fs.realpathSync(fileURLToPath(import.meta.url));

if (isEntrypoint) {
  const specs = process.argv.slice(2);
  const pathSpecs = specs.length > 0 ? specs : ["src-tauri"];
  const t0 = Date.now();
  const count = restoreGitBlobMtimes(process.cwd(), pathSpecs);
  console.log(
    `Normalized deterministic mtimes for ${count} tracked files under ${pathSpecs.join(", ")} in ${((Date.now() - t0) / 1000).toFixed(2)}s`,
  );
}
