"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const {
  qoderCampaigns,
  zcodePlans,
  zcodeVersion,
  zcodeRefresh,
  decryptZcode,
  run,
  qoderNativeAccount,
} = require("./agent-rewards.cjs");
const now = Date.UTC(2026, 10, 5, 4);
test("packaged Windows ZCode uses its registration without requiring a loose package.json", async () => {
  const unavailable = async () => {
    throw new Error("no loose manifest");
  };
  assert.equal(await zcodeVersion("win32", "4.0.0", unavailable), "4.0.0");
  assert.equal(
    await zcodeVersion("darwin", "4.0.0", async () => "3.0.1"),
    "3.0.1",
  );
  assert.equal(
    await zcodeVersion("win32", "bad", async () => "3.0.2"),
    "3.0.2",
  );
});
test("ZCode refresh preserves only rechecked identity and never turns failure into claim eligibility", async () => {
  const same = async () => ({ id: "synthetic-id" });
  for (const outcome of ["unsupported", "sign_in_required", "failed"]) {
    const fail = async () => {
      throw Object.assign(new Error("private fixture"), { outcome });
    };
    assert.deepEqual(await zcodeRefresh("synthetic-id", fail, same), {
      outcome,
    });
    await assert.rejects(
      zcodeRefresh("synthetic-id", fail, async () => ({ id: "different" })),
      { outcome: "switch_required" },
    );
    await assert.rejects(
      zcodeRefresh("synthetic-id", fail, async () => {
        throw Object.assign(new Error(), { outcome: "sign_in_required" });
      }),
      { outcome: "sign_in_required" },
    );
  }
});
const campaign = {
  campaignId: "synthetic-daily",
  actionType: "CLAIM_BENEFIT",
  claimStatus: "CLAIMABLE",
  startAt: Date.UTC(2026, 10, 5, 2),
  endAt: Date.UTC(2026, 10, 6, 2),
  benefit: { amount: 100 },
};
test("Qoder reads an expired browser grant's identity without refreshing or checking rewards", async (t) => {
  const fs = require("node:fs/promises"),
    os = require("node:os"),
    path = require("node:path");
  const root = await fs.mkdtemp(
    path.join(os.tmpdir(), "varyai-qoder-identity-"),
  );
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const request = t.mock.method(globalThis, "fetch", async () => {
    throw new Error("unexpected network request");
  });
  const file = path.join(root, "qoder-auth.json");
  const stored = JSON.stringify({
    account: {
      uid: "synthetic-user",
      token: "synthetic-token",
      refreshToken: "synthetic-refresh-token",
      expiresAt: 1,
      label: "Synthetic Qoder",
    },
  });
  await fs.writeFile(file, stored);
  const result = await run({ app: "qoder", mode: "identity", directory: root });
  assert.equal(result.outcome, "not_checked");
  assert.match(result.accountId, /^[a-f0-9]{64}$/);
  assert.equal(result.accountId, result.browserAccountId);
  assert.equal(result.source, "browser");
  assert.ok(!JSON.stringify(result).includes("synthetic-token"));
  assert.equal(request.mock.callCount(), 0);
  assert.equal(await fs.readFile(file, "utf8"), stored);
});
test("Qoder native credentials use the installed encrypted account without rotating its refresh token", async () => {
  const fs = require("node:fs/promises"),
    os = require("node:os"),
    path = require("node:path"),
    crypto = require("node:crypto");
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "varyai-native-qoder-"));
  const file = path.join(root, "auth.v1.dat");
  const password = "synthetic-keychain-secret";
  const key = crypto.pbkdf2Sync(password, "saltysalt", 1003, 16, "sha1");
  const payload = {
    schemaVersion: 1,
    token: "synthetic-native-token",
    refreshToken: "must-not-be-used",
    expiresAt: new Date(Date.now() + 3600000).toISOString(),
    user: { id: "synthetic-native-user", name: "Native account" },
  };
  const cipher = crypto.createCipheriv(
    "aes-128-cbc",
    key,
    Buffer.alloc(16, 32),
  );
  const encrypted = Buffer.concat([
    Buffer.from("v10"),
    cipher.update(JSON.stringify(payload)),
    cipher.final(),
  ]);
  try {
    await fs.writeFile(file, encrypted);
    const native = await qoderNativeAccount({ file, password });
    assert.equal(native.source, "native");
    assert.equal(native.uid, payload.user.id);
    assert.equal(native.token, payload.token);
    assert.ok(!("refreshToken" in native));
    assert.equal(
      (await qoderNativeAccount({ file })).unavailable,
      "credentials_protected",
    );
    assert.equal(
      (await qoderNativeAccount({ file, password: "wrong-synthetic-secret" }))
        .unavailable,
      "credentials_protected",
    );
    const result = await run({
      app: "qoder",
      mode: "claim",
      expectedAccountId: "stale-selection",
      native: { file, password },
      directory: root,
    });
    assert.equal(result.outcome, "switch_required");
    assert.equal(result.source, "native");
    assert.ok(!JSON.stringify(result).includes(payload.token));
    assert.ok(!JSON.stringify(result).includes(payload.refreshToken));
    assert.deepEqual(await fs.readFile(file), encrypted);
    const ownGrant = path.join(root, "qoder-auth.json");
    await fs.writeFile(
      ownGrant,
      JSON.stringify({
        account: {
          uid: "other-browser-user",
          token: "synthetic-browser-token",
          label: "Backup account",
        },
      }),
    );
    const primary = await run({
      app: "qoder",
      mode: "claim",
      expectedAccountId: "stale-selection",
      native: { file, password },
      directory: root,
    });
    assert.equal(primary.source, "native");
    assert.notEqual(primary.accountId, primary.browserAccountId);
    const identity = await run({
      app: "qoder",
      mode: "identity",
      native: { file, password },
      directory: root,
    });
    assert.equal(identity.accountId, primary.accountId);
    assert.equal(identity.outcome, "not_checked");
    const backup = await run({
      app: "qoder",
      mode: "claim",
      expectedAccountId: "stale-selection",
      native: { file },
      directory: root,
    });
    assert.equal(backup.source, "browser");
    assert.equal(backup.label, "Backup account");
    assert.equal(backup.nativeAvailable, true);
    assert.deepEqual(await fs.readFile(file), encrypted);
    payload.expiresAt = new Date(1).toISOString();
    const expiredCipher = crypto.createCipheriv(
      "aes-128-cbc",
      key,
      Buffer.alloc(16, 32),
    );
    await fs.writeFile(
      file,
      Buffer.concat([
        Buffer.from("v10"),
        expiredCipher.update(JSON.stringify(payload)),
        expiredCipher.final(),
      ]),
    );
    assert.equal(
      (await qoderNativeAccount({ file, password })).unavailable,
      "own_app_required",
    );
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});
test("Qoder status never claims and respects the vendor campaign window", async () => {
  const requests = [];
  const call = async (path, method) => {
    requests.push({ path, method });
    return { campaigns: [campaign] };
  };
  const result = await qoderCampaigns(call, false, now);
  assert.equal(result.outcome, "not_checked");
  assert.equal(result.credit, 100);
  assert.equal(result.until, campaign.endAt);
  assert.deepEqual(
    requests.map((r) => r.method),
    ["GET"],
  );
});
test("Qoder's confirmed daily check-in survives a concurrent claimable bonus", async () => {
  const bonus = {
    ...campaign,
    campaignId: "synthetic-bonus",
    startAt: now - 3600000,
    endAt: now + 10 * 86400000,
  };
  const daily = { ...campaign, claimStatus: "CLAIMED" };
  const read = await qoderCampaigns(
    async () => ({ campaigns: [daily, bonus] }),
    false,
    now,
  );
  assert.equal(read.outcome, "not_checked");
  assert.equal(read.rewardDay, "2026-11-05");
  const claim = await qoderCampaigns(
    async (_url, method) =>
      method === "GET"
        ? { campaigns: [campaign, bonus] }
        : { status: "CLAIMED" },
    true,
    now,
  );
  assert.equal(claim.rewardDay, "2026-11-05");
});
test("Qoder claims only current benefit campaigns and confirms the claim body", async () => {
  for (const status of ["CLAIMED", "unknown"]) {
    const paths = [];
    const call = async (path, method) => {
      paths.push(path);
      return method === "GET"
        ? {
            campaigns: [
              { ...campaign, campaignId: "expired", endAt: now - 1 },
              { ...campaign, campaignId: "future", startAt: now + 1 },
              { ...campaign, campaignId: "referral", actionType: "INVITE" },
              campaign,
            ],
          }
        : { status, benefit: { amount: 123 } };
    };
    const result = await qoderCampaigns(call, true, now);
    assert.equal(result.outcome, status === "CLAIMED" ? "claimed" : "failed");
    assert.equal(paths.length, 2);
    assert.ok(paths[1].endsWith("/synthetic-daily/claim"));
    if (status === "CLAIMED") assert.equal(result.credit, 123);
  }
});
test("Qoder claimed and absent campaigns never post a claim", async () => {
  for (const campaigns of [[], [{ ...campaign, claimStatus: "CLAIMED" }]]) {
    let posts = 0;
    const result = await qoderCampaigns(
      async (_, method) => {
        if (method === "POST") posts++;
        return { campaigns };
      },
      true,
      now,
    );
    assert.equal(posts, 0);
    assert.equal(
      result.outcome,
      campaigns.length ? "already_checked" : "inactive",
    );
    assert.ok(result.until > now);
  }
});
test("Qoder accepts the official RFC3339 and numeric-text campaign timestamps", async () => {
  for (const startAt of [
    String(campaign.startAt / 1000),
    String(campaign.startAt),
    new Date(campaign.startAt).toISOString(),
  ]) {
    const result = await qoderCampaigns(
      async () => ({
        campaigns: [
          { ...campaign, startAt, endAt: String(campaign.endAt / 1000) },
        ],
      }),
      false,
      now,
    );
    assert.equal(result.outcome, "not_checked");
    assert.equal(result.until, campaign.endAt);
  }
  const textual = await qoderCampaigns(
    async () => ({ campaigns: [{ ...campaign, benefit: { amount: "75" } }] }),
    false,
    now,
  );
  assert.equal(textual.credit, 75);
});
test("ZCode discovers only explicit claim actions and defers captcha to the official app", async () => {
  for (const code of [0, 1003, 3007, 1004, 9999]) {
    const requests = [];
    const call = async (path, method, body) => {
      requests.push({ path, method, body });
      if (method === "GET")
        return {
          code: 0,
          data: {
            deliveries: [
              {
                action: {
                  type: "claim_zcode_plan",
                  args: { plan_id: "synthetic-plan" },
                },
              },
              { action: { type: "open_url", args: { plan_id: "unrelated" } } },
            ],
          },
        };
      return {
        code,
        ...(code === 0
          ? { data: { plan: { plan_id: "synthetic-plan" } } }
          : {}),
      };
    };
    const result = await zcodePlans(call, true, now);
    assert.equal(
      result.outcome,
      {
        0: "claimed",
        1003: "already_checked",
        3007: "own_app_required",
        1004: "ineligible",
      }[code] ?? "failed",
    );
    assert.deepEqual(
      requests.filter((r) => r.method === "POST").map((r) => r.body),
      [{ plan_id: "synthetic-plan" }],
    );
  }
});
test("ZCode refresh is read-only and malformed activity data is not reported as inactive", async () => {
  const result = await zcodePlans(
    async (_, method) => {
      assert.equal(method, "GET");
      return { code: 0, data: { deliveries: [] } };
    },
    false,
    now,
  );
  assert.equal(result.outcome, "inactive");
  await assert.rejects(
    zcodePlans(
      async () => ({ code: 0, data: { deliveries: "broken" } }),
      false,
      now,
    ),
  );
});
test("ZCode native credential decryption authenticates its envelope", () => {
  for (const value of ["enc:v2:synthetic", "enc:v3:synthetic"]) {
    assert.throws(() => decryptZcode(value, "synthetic"), {
      outcome: "credentials_protected",
    });
  }
  const crypto = require("node:crypto");
  const secret = "synthetic-only";
  const iv = Buffer.alloc(12, 1);
  const cipher = crypto.createCipheriv(
    "aes-256-gcm",
    crypto.createHash("sha256").update(secret).digest(),
    iv,
  );
  const encrypted = Buffer.concat([
    cipher.update("synthetic-session"),
    cipher.final(),
  ]);
  const value = `enc:v1:${iv.toString("base64url")}.${cipher.getAuthTag().toString("base64url")}.${encrypted.toString("base64url")}`;
  assert.equal(decryptZcode(value, secret), "synthetic-session");
  assert.throws(() => decryptZcode(value, "wrong-synthetic-key"));
});
test("Qoder device authorization is independent, cancellable and never claims", async () => {
  const fs = require("node:fs/promises");
  const os = require("node:os");
  const path = require("node:path");
  const crypto = require("node:crypto");
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "varyai-reward-auth-"));
  const originalHome = os.homedir;
  const originalFetch = global.fetch;
  const native = path.join(
    root,
    "Library/Application Support/com.qodercn.app.stable",
  );
  const directory = path.join(root, "vary-private");
  const file = path.join(directory, "qoder-auth.json");
  const read = async () => JSON.parse(await fs.readFile(file, "utf8"));
  try {
    os.homedir = () => root;
    await fs.mkdir(native, { recursive: true });
    await fs.writeFile(
      path.join(native, "auth.machine-id"),
      "synthetic-device",
    );
    await fs.writeFile(
      path.join(native, "auth.v1.dat"),
      "synthetic-native-encrypted-session",
    );
    let requests = 0;
    global.fetch = async (url, options) => {
      requests++;
      assert.equal(options.method, "GET");
      assert.ok(!url.includes("/campaigns"));
      if (url.includes("deviceToken/poll"))
        return new Response(
          JSON.stringify({
            token: "synthetic-device-token",
            refresh_token: "synthetic-refresh",
            user_id: "synthetic-user",
          }),
        );
      return new Response(
        JSON.stringify({ uid: "synthetic-user", name: "Synthetic account" }),
      );
    };
    const start = await run({ app: "qoder", mode: "login_start", directory });
    const pending = (await read()).pending;
    const url = new URL(start.url);
    assert.equal(url.origin, "https://qoder.cn");
    assert.equal(
      url.searchParams.get("challenge"),
      crypto.createHash("sha256").update(pending.verifier).digest("base64url"),
    );
    assert.ok(!JSON.stringify(start).includes(pending.verifier));
    assert.equal(requests, 0);
    await run({
      app: "qoder",
      mode: "login_cancel",
      directory,
      loginId: "stale-id",
    });
    assert.ok((await read()).pending);
    await run({
      app: "qoder",
      mode: "login_cancel",
      directory,
      loginId: start.loginId,
    });
    await assert.rejects(
      run({
        app: "qoder",
        mode: "login_poll",
        directory,
        loginId: start.loginId,
      }),
    );
    assert.equal(requests, 0);
    const next = await run({ app: "qoder", mode: "login_start", directory });
    assert.deepEqual(
      await run({
        app: "qoder",
        mode: "login_poll",
        directory,
        loginId: next.loginId,
      }),
      { complete: true },
    );
    const saved = await read();
    assert.ok(!saved.pending && !saved.enabled);
    assert.equal(saved.account.uid, "synthetic-user");
    if (process.platform !== "win32")
      assert.equal((await fs.stat(file)).mode & 0o777, 0o600);
    assert.equal(
      await fs.readFile(path.join(native, "auth.v1.dat"), "utf8"),
      "synthetic-native-encrypted-session",
    );
    const before = requests;
    assert.equal(
      (
        await run({
          app: "qoder",
          mode: "claim",
          directory,
          expectedAccountId: "stale-id",
        })
      ).outcome,
      "switch_required",
    );
    assert.equal(requests, before);
    await assert.rejects(
      run({
        app: "qoder",
        mode: "forget",
        directory,
        expectedAccountId: "stale-id",
      }),
    );
    assert.ok((await read()).account);
    const expired = await read();
    expired.account.expiresAt = 1;
    await fs.writeFile(file, JSON.stringify(expired));
    global.fetch = async () => new Response("{}", { status: 401 });
    const signedOut = await run({ app: "qoder", mode: "status", directory });
    assert.equal(signedOut.outcome, "sign_in_required");
    assert.match(signedOut.accountId, /^[a-f0-9]{64}$/);
    assert.ok(!JSON.stringify(signedOut).includes("synthetic-device-token"));
    await run({
      app: "qoder",
      mode: "forget",
      directory,
      expectedAccountId: crypto
        .createHash("sha256")
        .update("qoder|synthetic-user")
        .digest("hex"),
    });
    assert.deepEqual(await read(), {});
    const mismatch = await run({
      app: "qoder",
      mode: "login_start",
      directory,
    });
    global.fetch = async (url) =>
      new Response(
        JSON.stringify(
          url.includes("deviceToken/poll")
            ? { token: "synthetic-device-token", user_id: "first-user" }
            : { uid: "different-user" },
        ),
      );
    await assert.rejects(
      run({
        app: "qoder",
        mode: "login_poll",
        directory,
        loginId: mismatch.loginId,
      }),
    );
    assert.ok(!(await read()).account);
  } finally {
    os.homedir = originalHome;
    global.fetch = originalFetch;
    await fs.rm(root, { recursive: true, force: true });
  }
});

test("ZCode reads native profile names across providers without exposing token claims", async (t) => {
  const fs = require("node:fs/promises");
  const os = require("node:os");
  const path = require("node:path");
  const root = await fs.mkdtemp(
    path.join(os.tmpdir(), "varyai-zcode-profile-"),
  );
  const originalHome = os.homedir;
  const request = t.mock.method(globalThis, "fetch", async () => {
    throw new Error("unexpected network request");
  });
  const directory = path.join(root, ".zcode/v2");
  try {
    os.homedir = () => root;
    await fs.mkdir(directory, { recursive: true });
    await fs.writeFile(
      path.join(directory, "telemetry-state.json"),
      JSON.stringify({ deviceMid: "synthetic-device" }),
    );
    const token =
      "header." +
      Buffer.from(
        JSON.stringify({ sub: "synthetic-user", name: "private-token-claim" }),
      ).toString("base64url") +
      ".signature";
    for (const [provider, profile, expected] of [
      [
        "bigmodel",
        {
          id: "synthetic-user",
          username: "Synthetic username",
          displayName: "Synthetic display",
        },
        "Synthetic display",
      ],
      ["bigmodel", { username: "Synthetic username" }, "Synthetic username"],
      [
        "zai",
        { name: "Synthetic Zai name", email: "fixture@example.test" },
        "Synthetic Zai name",
      ],
      [
        "zai",
        { nickname: "  ", name: "", email: "fixture@example.test" },
        "fixture@example.test",
      ],
      [
        "bigmodel",
        { displayName: {}, username: "Synthetic username" },
        "Synthetic username",
      ],
      ["zai", {}, null],
    ]) {
      await fs.writeFile(
        path.join(directory, "credentials.json"),
        JSON.stringify({
          zcodejwttoken: token,
          "oauth:active_provider": provider,
          [`oauth:${provider}:user_info`]: JSON.stringify(profile),
        }),
      );
      const result = await run({
        app: "zcode",
        mode: "claim",
        expectedAccountId: "stale-selection",
      });
      assert.equal(result.outcome, "switch_required");
      assert.equal(result.source, "native");
      if (expected) assert.equal(result.label, expected);
      else assert.match(result.label, /^ZCode · [a-f0-9]{6}$/);
      assert.ok(!JSON.stringify(result).includes("private-token-claim"));
      assert.ok(!JSON.stringify(result).includes(token));
      const identity = await run({ app: "zcode", mode: "identity" });
      assert.equal(identity.outcome, "not_checked");
      assert.equal(identity.accountId, result.accountId);
      assert.equal(identity.label, result.label);
      assert.ok(!JSON.stringify(identity).includes(token));
    }
    assert.equal(request.mock.callCount(), 0);
    // Reuse the isolated profile. A failed reward lookup must not erase it.
    const identity = await run({ app: "zcode", mode: "identity" });
    const originalLookup = request.mock.callCount();
    const refreshed = await run({
      app: "zcode",
      mode: "status",
      installedVersion: "4.0.0",
    });
    assert.equal(refreshed.accountId, identity.accountId);
    assert.equal(refreshed.label, identity.label);
    assert.ok(["failed", "unsupported"].includes(refreshed.outcome));
    if (process.platform === "win32") {
      assert.equal(request.mock.callCount(), originalLookup + 1);
      const [, options] = request.mock.calls.at(-1).arguments;
      assert.equal(options.method, "GET");
      assert.equal(options.headers["X-ZCode-App-Version"], "4.0.0");
    }
    assert.ok(!JSON.stringify(refreshed).includes(token));
  } finally {
    os.homedir = originalHome;
    await fs.rm(root, { recursive: true, force: true });
  }
});

test("Qoder confirms the campaign date, not the observation date, only for daily windows", async () => {
  const claimed = { ...campaign, claimStatus: "CLAIMED" };
  const later = Date.UTC(2026, 10, 6, 1);
  const query = async (value) =>
    qoderCampaigns(async () => ({ campaigns: [value] }), false, later);
  assert.equal((await query(claimed)).rewardDay, "2026-11-05");
  assert.equal((await query(campaign)).rewardDay, undefined);
  assert.equal(
    (await query({ ...claimed, startAt: Date.UTC(2026, 10, 4, 2) })).rewardDay,
    undefined,
  );
  assert.equal(
    (
      await query({
        ...claimed,
        startAt: campaign.startAt + 3600000,
        endAt: campaign.endAt + 3600000,
      })
    ).rewardDay,
    undefined,
  );
  assert.equal(
    (
      await qoderCampaigns(
        async (_, method) =>
          method === "POST" ? { status: "CLAIMED" } : { campaigns: [campaign] },
        true,
        now,
      )
    ).rewardDay,
    "2026-11-05",
  );
  assert.equal(
    (
      await qoderCampaigns(
        async (_, method) =>
          method === "POST" ? { status: "FAILED" } : { campaigns: [campaign] },
        true,
        now,
      )
    ).rewardDay,
    undefined,
  );
});

test("Qoder records confirmed daily windows ending in the last minute before 10:00", async () => {
  for (const endOffset of [0, 1, 1000, 60000]) {
    for (const claim of [false, true]) {
      const daily = {
        ...campaign,
        claimStatus: claim ? "CLAIMABLE" : "CLAIMED",
        endAt: campaign.endAt - endOffset,
      };
      const requests = [];
      const result = await qoderCampaigns(
        async (route, method) => {
          requests.push({ route, method });
          return method === "POST"
            ? { status: "CLAIMED", benefit: { amount: 123 } }
            : { campaigns: [daily] };
        },
        claim,
        now,
      );
      assert.equal(result.outcome, claim ? "claimed" : "already_checked");
      assert.equal(result.rewardDay, "2026-11-05");
      assert.equal(result.until, daily.endAt);
      assert.equal(result.credit, claim ? 123 : 100);
      assert.deepEqual(
        requests.map(({ method }) => method),
        claim ? ["GET", "POST"] : ["GET"],
      );
    }
  }
});

test("Qoder dates only confirmed daily campaigns, including when other campaigns are present", async () => {
  const daily = { ...campaign, endAt: campaign.endAt - 60000 };
  for (const value of [
    { ...daily, claimStatus: "CLAIMABLE" },
    { ...daily, claimStatus: "CLAIMED", startAt: daily.startAt + 1 },
    { ...daily, claimStatus: "CLAIMED", endAt: daily.endAt - 1 },
    { ...daily, claimStatus: "CLAIMED", endAt: campaign.endAt + 1 },
    { ...daily, claimStatus: "CLAIMED", startAt: daily.startAt - 86400000 },
  ]) {
    const result = await qoderCampaigns(
      async () => ({ campaigns: [value] }),
      false,
      now,
    );
    assert.equal(result.rewardDay, undefined);
  }
  const mixed = await qoderCampaigns(
    async () => ({
      campaigns: [
        { ...daily, claimStatus: "CLAIMED" },
        {
          ...daily,
          campaignId: "synthetic-longer",
          claimStatus: "CLAIMED",
          startAt: daily.startAt - 86400000,
        },
      ],
    }),
    false,
    now,
  );
  assert.equal(mixed.rewardDay, "2026-11-05");
  const failed = await qoderCampaigns(
    async (_, method) =>
      method === "POST" ? { status: "FAILED" } : { campaigns: [daily] },
    true,
    now,
  );
  assert.equal(failed.outcome, "failed");
  assert.equal(failed.rewardDay, undefined);
});
