"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const fs = require("node:fs");
const source = fs.readFileSync(require.resolve("./doubao-history.js"), "utf8");
function fixture({
  account = "fixture-owner",
  response,
  switchAccount = false,
} = {}) {
  const calls = [];
  const state = { userInfo: { user_id_str: account } };
  const req = (id) =>
    id === "user"
      ? { store: { getState: () => state } }
      : {
          read: async (input) => {
            calls.push(input);
            if (switchAccount) state.userInfo.user_id_str = "other-owner";
            return response;
          },
        };
  req.m = {
    user: function () {
      return "flow-account-user-info-store";
    },
    reader: function () {
      return 'url:"/im/chain/single" pull_singe_chain_uplink_body downlinkKey';
    },
  };
  const chunks = [];
  chunks.push = (entry) => {
    entry[2](req);
    return Array.prototype.push.call(chunks, entry);
  };
  const context = vm.createContext({
    module: { exports: {} },
    TextEncoder,
    "chunk_@flow-web/desktop": chunks,
  });
  vm.runInContext(
    source + ";module.exports = { varyaiDoubaoHistory };",
    context,
  );
  return { read: context.module.exports.varyaiDoubaoHistory, calls };
}
const input = {
  conversationId: "123",
  expectedAccountId: "fixture-owner",
  cursor: null,
};
const row = (user_type, index, text) => ({
  conversation_id: "123",
  user_type,
  index_in_conv: String(index),
  content: "",
  content_block: [
    {
      content: {
        text_block: { text },
        thinking_block: { text: "Synthetic private thinking" },
        generic_tool_block: { arguments: "Synthetic tool input" },
      },
    },
  ],
});
test("desktop history extracts only visible block text and orders native indexes", async () => {
  const f = fixture({
    response: {
      code: 0,
      data: {
        messages: [
          row(2, 2, "Synthetic answer"),
          row(1, 1, "Synthetic question"),
        ],
        has_more: false,
      },
    },
  });
  const result = await f.read(input);
  assert.equal(result.outcome, "ok");
  assert.equal(result.messages[0].text, "Synthetic question");
  assert.equal(result.messages[1].text, "Synthetic answer");
  assert.equal(result.complete, true);
  assert.equal(f.calls[0].conversation_type, 3);
  assert.equal(f.calls[0].direction, 1);
  assert.equal(
    JSON.stringify(result).includes("Synthetic private thinking"),
    false,
  );
  assert.equal(JSON.stringify(result).includes("Synthetic tool input"), false);
});
test("account mismatch and a switch during reading never return message text", async () => {
  const wrong = fixture({ account: "other-owner" });
  assert.equal((await wrong.read(input)).outcome, "unavailable");
  assert.equal((await wrong.read(input)).reason, "accountMismatch");
  assert.equal(wrong.calls.length, 0);
  const switched = fixture({
    switchAccount: true,
    response: {
      code: 0,
      data: { messages: [row(1, 1, "Synthetic")], has_more: false },
    },
  });
  assert.equal((await switched.read(input)).outcome, "unavailable");
  assert.equal((await switched.read(input)).reason, "accountMismatch");
});
test("pagination validates progress and keeps partial status", async () => {
  const f = fixture({
    response: {
      code: 0,
      data: {
        messages: [row(1, 20, "Synthetic")],
        has_more: true,
        next_index: "10",
      },
    },
  });
  const result = await f.read(input);
  assert.equal(result.next, "10");
  assert.equal(result.complete, false);
  assert.equal(
    (await f.read({ ...input, cursor: "10" })).outcome,
    "unavailable",
  );
  assert.equal(
    (await f.read({ ...input, conversationId: "invalid" })).outcome,
    "unavailable",
  );
});
test("unsupported structured bodies and foreign conversation rows cannot claim completeness", async () => {
  const message = row(1, 1, "Synthetic");
  message.conversation_id = "456";
  const f = fixture({
    response: { code: 0, data: { messages: [message], has_more: false } },
  });
  const result = await f.read(input);
  assert.equal(result.messages.length, 0);
  assert.equal(result.complete, false);
  const g = fixture({
    response: {
      code: 0,
      data: {
        messages: [
          {
            ...row(1, 1, ""),
            content_block: [],
            content: '{"tool_input":"Synthetic"}',
          },
        ],
        has_more: false,
      },
    },
  });
  assert.equal((await g.read(input)).complete, false);
});

test("oversized text and invalid native pagination remain bounded", async () => {
  const large = fixture({
    response: {
      code: 0,
      data: {
        messages: [row(1, 1, "x".repeat(128 * 1024 + 1))],
        has_more: false,
      },
    },
  });
  const result = await large.read(input);
  assert.equal(result.messages.length, 0);
  assert.equal(result.complete, false);
  for (const next of ["invalid", "9007199254740992", "21"]) {
    const f = fixture({
      response: {
        code: 0,
        data: {
          messages: [row(1, 20, "Synthetic")],
          has_more: true,
          next_index: next,
        },
      },
    });
    assert.equal(
      (await f.read({ ...input, cursor: "20" })).outcome,
      "unavailable",
    );
  }
});

test("ordinary desktop chats decode only the typed JSON text field", async () => {
  const ordinary = (role, index, content, type = 1) => ({
    ...row(role, index, ""),
    content_block: [],
    content_type: type,
    content,
  });
  const f = fixture({
    response: {
      code: 0,
      data: {
        messages: [
          ordinary(
            2,
            2,
            JSON.stringify({
              text: "Synthetic ordinary answer",
              thinking: "Synthetic private thought",
              tool_input: "Synthetic raw input",
            }),
          ),
          ordinary(
            1,
            1,
            JSON.stringify({ text: "Synthetic ordinary question" }),
          ),
        ],
        has_more: false,
      },
    },
  });
  const result = await f.read(input);
  assert.equal(result.messages[0].text, "Synthetic ordinary question");
  assert.equal(result.messages[1].text, "Synthetic ordinary answer");
  assert.equal(result.complete, true);
  assert.equal(
    JSON.stringify(result).includes("Synthetic private thought"),
    false,
  );
  assert.equal(JSON.stringify(result).includes("Synthetic raw input"), false);
  for (const [content, type] of [
    ['{"text":"Synthetic unsupported"}', 999],
    ['{"text":', 1],
    ['[{"text":"Synthetic nested"}]', 1],
    ['{"tool_input":{"text":"Synthetic nested"}}', 1],
    ['{"text":42}', 1],
    ['{"text":""}', 1],
  ]) {
    const invalid = fixture({
      response: {
        code: 0,
        data: { messages: [ordinary(1, 1, content, type)], has_more: false },
      },
    });
    const page = await invalid.read(input);
    assert.equal(page.messages.length, 0);
    assert.equal(page.complete, false);
  }
});
