import assert from "node:assert/strict";
import test from "node:test";
import { deterministicMtimeForBlobSha } from "../ci-restore-git-mtime.mjs";
import {
  batchTestNames,
  collectHarnessMap,
  parseCargoArtifacts,
  parseLibtestList,
  parseShardSpec,
  selectShardTests,
} from "../ci-rust-sharded-tests.mjs";

test("parseShardSpec validates bounds and rejects malformed specs", () => {
  assert.deepEqual(parseShardSpec("1/4"), { index: 1, total: 4 });
  assert.deepEqual(parseShardSpec("4/4"), { index: 4, total: 4 });
  assert.throws(() => parseShardSpec("0/4"));
  assert.throws(() => parseShardSpec("5/4"));
  assert.throws(() => parseShardSpec("1/0"));
  assert.throws(() => parseShardSpec("abc"));
});

test("parseLibtestList extracts only tests in deterministic sorted order", () => {
  const sample = [
    "z::b: test",
    "a::bench: benchmark",
    "a::first: test",
    "",
    "m::mid: test",
    "3 tests, 1 benchmark",
  ].join("\n");
  assert.deepEqual(parseLibtestList(sample), ["a::first", "m::mid", "z::b"]);
});

test("selectShardTests partitions tests completely and disjointly across shards", () => {
  const all = Array.from(
    { length: 25 },
    (_, i) => `mod::test_${String(i).padStart(2, "0")}`,
  );
  const seen = [];
  for (let shard = 1; shard <= 4; shard += 1) {
    const slice = selectShardTests(all, shard, 4);
    assert.ok(slice.length === 6 || slice.length === 7);
    seen.push(...slice);
  }
  seen.sort();
  assert.deepEqual(seen, all);
});

test("batchTestNames keeps every invocation under maxCmdChars", () => {
  const names = Array.from(
    { length: 30 },
    (_, i) => `very::long::module::path::test_${i}_case`,
  );
  const batches = batchTestNames(names, 500, 100);
  assert.ok(batches.length > 1);
  assert.deepEqual(batches.flat(), names);
  for (const batch of batches) {
    const est = 100 + batch.reduce((sum, n) => sum + n.length + 3, 0);
    assert.ok(est <= 500, `batch exceeded budget: ${est}`);
  }
});

test("parseCargoArtifacts resolves harness=false targets and manifest relative directories", () => {
  const metadata = {
    packages: [
      {
        name: "varyai",
        manifest_path: "/repo/src-tauri/Cargo.toml",
        targets: [
          { name: "cc_switch_lib", kind: ["rlib"], harness: true },
          {
            name: "macos_tray_webview_activation",
            kind: ["test"],
            harness: false,
          },
        ],
      },
      {
        name: "varyai-backend",
        manifest_path: "/repo/src-tauri/crates/varyai-backend/Cargo.toml",
        targets: [{ name: "varyai_backend", kind: ["lib"], harness: true }],
      },
    ],
  };
  const harnessMap = collectHarnessMap(metadata);
  const ndjson = [
    JSON.stringify({
      reason: "compiler-artifact",
      package_id: "path+file:///repo/src-tauri#varyai@0.5.0",
      manifest_path: "/repo/src-tauri/Cargo.toml",
      target: { name: "macos_tray_webview_activation", kind: ["test"] },
      profile: { test: true },
      executable:
        "/repo/src-tauri/target/debug/deps/macos_tray_webview_activation-1234",
    }),
    JSON.stringify({
      reason: "compiler-artifact",
      package_id: "path+file:///repo/src-tauri/crates/varyai-backend#0.5.0",
      manifest_path: "/repo/src-tauri/crates/varyai-backend/Cargo.toml",
      target: { name: "varyai_backend", kind: ["lib"] },
      profile: { test: true },
      executable: "/repo/src-tauri/target/debug/deps/varyai_backend-5678",
    }),
    JSON.stringify({
      reason: "compiler-artifact",
      package_id: "path+file:///repo/src-tauri#varyai@0.5.0",
      manifest_path: "/repo/src-tauri/Cargo.toml",
      target: { name: "varyai", kind: ["bin"] },
      profile: { test: false },
      executable: "/repo/src-tauri/target/debug/varyai",
    }),
  ].join("\n");

  const artifacts = parseCargoArtifacts(ndjson, "/repo", harnessMap);
  assert.equal(artifacts.length, 2);
  assert.equal(artifacts[0].packageName, "varyai");
  assert.equal(artifacts[0].harness, false);
  assert.equal(artifacts[0].manifestRelDir, "src-tauri");
  assert.equal(artifacts[1].packageName, "varyai-backend");
  assert.equal(artifacts[1].harness, true);
  assert.equal(artifacts[1].manifestRelDir, "src-tauri/crates/varyai-backend");
});

test("selectShardTests spreads heavy tests across distinct shards", () => {
  const heavy = [
    "proxy::request_body_limit_tests::case_a",
    "proxy::request_body_limit_tests::case_b",
    "proxy::request_body_limit_tests::case_c",
    "proxy::request_body_limit_tests::case_d",
  ];
  const normal = Array.from(
    { length: 16 },
    (_, i) => `alpha::fast_${String(i).padStart(2, "0")}`,
  );
  const all = [...heavy, ...normal].sort();
  const seen = [];
  for (let shard = 1; shard <= 4; shard += 1) {
    const slice = selectShardTests(all, shard, 4);
    const heavyCount = slice.filter((name) =>
      name.includes("request_body_limit_tests::"),
    ).length;
    assert.equal(
      heavyCount,
      1,
      `expected exactly 1 heavy test on shard ${shard}`,
    );
    seen.push(...slice);
  }
  seen.sort();
  assert.deepEqual(seen, all);
});

test("deterministicMtimeForBlobSha produces stable past timestamps", () => {
  const a1 = deterministicMtimeForBlobSha(
    "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678",
  );
  const a2 = deterministicMtimeForBlobSha(
    "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678",
  );
  const b = deterministicMtimeForBlobSha(
    "deadbeef00000000000000000000000000000000",
  );
  assert.equal(a1, a2);
  assert.notEqual(a1, b);
  assert.ok(a1 >= 1_600_000_000 && a1 < 1_700_000_000);
  assert.throws(() => deterministicMtimeForBlobSha("not-hex"));
});
