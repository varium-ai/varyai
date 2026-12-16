import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { test } from "node:test";

const root = new URL("../../src-tauri/resources/hermes-installer/", import.meta.url);
test("bundled official Hermes sources match the pinned snapshot", () => {
  const manifest = JSON.parse(readFileSync(new URL("manifest.json", root)));
  assert.match(manifest.revision, /^[a-f0-9]{40}$/);
  assert.deepEqual(Object.keys(manifest.files).sort(), ["LICENSE", "install.ps1", "install.sh"]);
  for (const [name, expected] of Object.entries(manifest.files)) {
    const bytes = readFileSync(new URL(name, root));
    assert.equal(bytes.length, expected.bytes);
    assert.equal(createHash("sha256").update(bytes).digest("hex"), expected.sha256);
  }
});
