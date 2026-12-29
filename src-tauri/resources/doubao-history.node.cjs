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
  readerSource = 'url:"/im/chain/single" pull_singe_chain_uplink_body downlinkKey',
  chunkGlobal = "chunk_@flow-web/desktop",
  extraChunks = [],
  fetchImpl,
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
    reader: new Function("return '" + readerSource.replace(/\\/g, "\\\\").replace(/'/g, "\\'") + "'"),
  };
  const chunks = [];
  chunks.push = (entry) => {
    entry[2](req);
    return Array.prototype.push.call(chunks, entry);
  };
  const globals = {
    module: { exports: {} },
    TextEncoder,
    btoa,
    fetch: fetchImpl,
    AbortController,
    setTimeout,
    clearTimeout,
    [chunkGlobal]: chunks,
  };
  for (const name of extraChunks) {
    const empty = [];
    empty.push = (entry) => {
      entry[2]({ m: {} });
      return Array.prototype.push.call(empty, entry);
    };
    globals[name] = empty;
  }
  const context = vm.createContext(globals);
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

test("restores legacy repository-linked prompts before their assistant reply", async () => {
  for (const contentType of [10, 2001, 2070]) {
    const content = { text: "How do I download the release?", internal: "Synthetic private field" };
    const link = { url: "https://github.com/fixture/project", repo_name: "fixture/project", repo_id: "internal", ref: "main" };
    const user = { ...row(1, 1, ""), content_type: contentType, content_block: [] };
    if (contentType === 10) user.content = JSON.stringify({ ...content, link_model: link });
    if (contentType === 2001) {
      user.content = JSON.stringify(content);
      user.attachments = [{ type: "link", url: link.url, extra: link }];
    }
    if (contentType === 2070) {
      user.content_obj = content;
      user.content_block = [{ content: { attachment_block: { attachments: [{ type: "link", url: link.url, extra: link }] } } }];
    }
    const page = await fixture({ response: { code: 0, data: { messages: [row(2, 2, "Synthetic answer"), user], has_more: false } } }).read(input);
    assert.equal(page.messages.length, 2);
    assert.equal(page.messages[0].role, "user");
    assert.equal(page.messages[0].text, "[fixture/project](https://github.com/fixture/project) · main\n\nHow do I download the release?");
    assert.equal(page.messages[1].text, "Synthetic answer");
    assert.equal(page.complete, true);
    assert.doesNotMatch(JSON.stringify(page), /Synthetic private field|repo_id/);
  }
});

test("a missing native user prompt leaves the history partial without exposing repository metadata", async () => {
  const unsupported = { ...row(1, 1, ""), content_type: 999, content_block: [],
    content: JSON.stringify({ secret: "Synthetic private field" }),
    attachments: [{ type: "link", url: "https://github.com/fixture/project?token=private", extra: { repo_id: "internal", repo_name: "fixture/project", ref: "main" } }],
  };
  const page = await fixture({ response: { code: 0, data: { messages: [unsupported, row(2, 2, "Synthetic answer")], has_more: false } } }).read(input);
  assert.equal(page.messages.length, 1);
  assert.equal(page.preserved, false);
  assert.equal(page.complete, false);
  assert.doesNotMatch(JSON.stringify(page), /Synthetic private field|token=private|repo_id/);
});
test("desktop steps retain public progress and omit private payloads", async () => {
  const blocks = [
    { thinking_block: {text:"private"} },
    { text_block: { text:"Checking"} },
    { generic_tool_block: { name:"Read", arguments:"private"} },
    { markdown_block: {text:"Answer"} },
  ];
  const f = fixture({response:{code:0,data:{messages:[{...row(2,1,""),content_block:blocks.map(content=>({content}))}],has_more:false}}});
  const {messages} = await f.read(input);
  assert.equal(messages[0].text,"Answer");
  assert.deepEqual(JSON.parse(JSON.stringify(messages[0].steps)),[
    {kind:"thinking"},{kind:"progress",text:"Checking"},{kind:"toolCall",name:"Read"},
  ]);
});
test("one desktop send groups its photo and text and projects a timed read", async () => {
  const ext = { reply_unique_key: "same-request" };
  const file_name = "12345678-1234-4567-8901-123456789abc.png";
  const messages = [
    { ...row(1,1,""),ext,content_block:[{content:{attachment_block:{attachments:[{type:8}]}}}] },
    { ...row(1,2,"Question"),ext },
    { ...row(2,3,""),content_block:[
      {content:{elapsed_block:{visible:true,start_time_s:10,end_time_s:21}}},
      {block_id:"thinking",content:{thinking_block:{}}},
      {parent_id:"thinking",content:{text_block:{text:"private"}}},
      {parent_id:"thinking",is_finish:true,content:{file_operation_block:{operation_type:1,file_name,path:"/private/"+file_name,content:"private"}}},
      {content:{text_block:{text:"Answer"}}},
    ]},
  ];
  const read = async () => (await fixture({response:{code:0,data:{messages,has_more:false}}}).read(input)).messages;
  const result=await read();
  assert.equal(result.length,2);
  assert.equal(result[0].text,"Question");
  assert.equal(result[0].images,1);
  assert.equal(result[1].text,"Answer");
  assert.deepEqual(JSON.parse(JSON.stringify(result[1].steps)),[
    {kind:"elapsed",seconds:11}, {kind:"fileRead",file:file_name,failed:false},
  ]);
  assert.equal(JSON.stringify(result).includes("private"),false);
  messages[1].ext={reply_unique_key:"different"};
  assert.equal((await read()).length,3);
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
test("attachment-only blocks retain the typed user prompt without duplicating visible blocks", async () => {
  const question = {
    ...row(1, 1, ""),
    content_type: 1,
    content: JSON.stringify({ text: "Fixture prompt" }),
    content_block: [
      { content: { attachment_block: { attachments: [{ type: "file" }] } } },
    ],
  };
  const answer = {
    ...row(2, 2, "Visible reply"),
    content_type: 1,
    content: question.content,
  };
  const reader = fixture({
    response: {
      code: 0,
      data: { messages: [answer, question], has_more: false },
    },
  });
  const page = await reader.read(input);
  assert.equal(page.messages[0].text, "Fixture prompt");
  assert.equal(page.messages[1].text, "Visible reply");
});

test("older pages use the oldest safe native index when the SDK omits its cursor", async () => {
  const reader = fixture({
    response: {
      code: 0,
      data: {
        messages: [row(2, 12, "Reply"), row(1, 11, "Question")],
        has_more: true,
      },
    },
  });
  const page = await reader.read({ ...input, cursor: "20" });
  assert.equal(page.next, "11");
  assert.equal(
    (await reader.read({ ...input, cursor: "11" })).outcome,
    "unavailable",
  );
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
test("foreign conversation rows cannot claim completeness and non-visible bodies never leak", async () => {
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
          { ...row(3, 2, "System notice") },
          row(2, 3, "Visible reply"),
        ],
        has_more: false,
      },
    },
  });
  const page = await g.read(input);
  assert.equal(page.messages.length, 1);
  assert.equal(page.messages[0].text, "Visible reply");
  assert.equal(page.complete, false);
  assert.equal(JSON.stringify(page).includes("tool_input"), false);
});

test("large text messages are preserved while invalid native pagination remains rejected", async () => {
  const longText = "x".repeat(260 * 1024);
  const large = fixture({
    response: {
      code: 0,
      data: {
        messages: [row(1, 1, longText), row(2, 2, "y".repeat(200 * 1024))],
        has_more: false,
      },
    },
  });
  const result = await large.read(input);
  assert.equal(result.outcome, "ok");
  assert.equal(result.messages.length, 2);
  assert.equal(result.messages[0].text, longText);
  assert.equal(result.complete, true);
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

test("an unprojected assistant reply leaves desktop history partial", async () => {
  const messages = [row(1, 1, "Synthetic question"), {
    ...row(2, 2, ""),
    content_type: 999,
    content: '{"private":"Synthetic unsupported answer payload"}',
    content_block: [],
  }];
  const result = await fixture({response:{code:0,data:{messages,has_more:false}}}).read(input);
  assert.equal(result.messages.length, 1);
  assert.equal(result.preserved, false);
  assert.equal(result.complete, false);
  assert.equal(JSON.stringify(result).includes("Synthetic unsupported answer payload"), false);
});

test("discovers client runtime and history service across bundle format changes", async () => {
  const f = fixture({
    chunkGlobal: "chunk_@flow-web/desktop-next",
    extraChunks: ["chunk_@flow-web/desktop"],
    readerSource:
      "url: '/im/chain/single' " + "/* pad */".repeat(500),
    response: {
      code: 0,
      data: {
        messages: [row(1, 1, "Version resilient")],
        has_more: false,
      },
    },
  });
  const result = await f.read(input);
  assert.equal(result.outcome, "ok");
  assert.equal(result.messages[0].text, "Version resilient");
  assert.equal(result.complete, true);
  assert.equal(result.diagnostics.callTier, "url_only");
  assert.equal(result.diagnostics.runtimeKey, "chunk_@flow-web/desktop-next");
});

test("reports safe diagnostics when SDK request fails or returns an error code", async () => {
  const bad = fixture({
    response: { code: 40012, message: "conversation not found", data: null },
  });
  const badRes = await bad.read(input);
  assert.equal(badRes.outcome, "unavailable");
  assert.equal(badRes.diagnostics.stage, "sdk_bad_response");
  assert.equal(badRes.diagnostics.sdkCode, 40012);
  assert.equal(badRes.diagnostics.sdkMessage, "conversation not found");
  assert.equal(JSON.stringify(badRes).includes("fixture-owner"), false);

  const missing = fixture({
    chunkGlobal: "other_global",
  });
  const missingRes = await missing.read(input);
  assert.equal(missingRes.outcome, "unavailable");
  assert.equal(missingRes.diagnostics.stage, "runtime_discovery");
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

test("numeric image attachment type 8 is preserved and logs secret-free keys", async () => {
  const imageOnly = {
    conversation_id: "123",
    user_type: 1,
    index_in_conv: "1",
    content_type: 9999,
    content: "",
    content_block: [
      {
        content: {
          attachment_block: {
            attachments: [
              {
                type: 8,
                secret_token_field: "https://private.invalid/signed-url",
                image_key: "synthetic-key",
              },
            ],
          },
          pc_event_block: {},
        },
      },
    ],
  };
  const f = fixture({
    response: {
      code: 0,
      data: {
        messages: [row(2, 3, "Synthetic reply"), row(1, 2, "这是你吗"), imageOnly],
        has_more: false,
      },
    },
  });
  const result = await f.read(input);
  assert.equal(result.outcome, "ok");
  assert.equal(result.messages.length, 3);
  assert.deepEqual(JSON.parse(JSON.stringify(result.messages[0])), {
    role: "user",
    text: "",
    images: 1,
  });
  assert.equal(result.messages[1].text, "这是你吗");
  assert.equal(result.messages[2].text, "Synthetic reply");
  assert.equal(result.diagnostics.skippedEmpty, 0);
  assert.deepEqual(
    JSON.parse(JSON.stringify(result.diagnostics.imageAttachmentKeys)),
    [["type", "secret_token_field", "image_key"]],
  );
  assert.equal(JSON.stringify(result).includes("private.invalid"), false);
  assert.equal(JSON.stringify(result).includes("synthetic-key"), false);
});

test("image attachments resolve validated raster data URLs and fetch https URLs without leaking urls", async () => {
  const pngBytes = Buffer.from([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x01, 0x02,
  ]);
  const largePng = Buffer.alloc(7 * 1024 * 1024);
  pngBytes.copy(largePng);
  const largeUrl = "data:image/png;base64," + largePng.toString("base64");
  const notRaster = Buffer.from("<html>not an image</html>");
  const fetchedUrls = [];
  const f = fixture({
    fetchImpl: async (url) => {
      fetchedUrls.push(url);
      if (url.includes("good.png")) {
        return {
          ok: true,
          headers: { get: () => "image/png" },
          arrayBuffer: async () =>
            largePng.buffer.slice(
              largePng.byteOffset,
              largePng.byteOffset + largePng.byteLength,
            ),
        };
      }
      if (url.includes("bad-mime")) {
        return {
          ok: true,
          headers: { get: () => "text/html" },
          arrayBuffer: async () =>
            notRaster.buffer.slice(
              notRaster.byteOffset,
              notRaster.byteOffset + notRaster.byteLength,
            ),
        };
      }
      return { ok: false, headers: { get: () => null } };
    },
    response: {
      code: 0,
      data: {
        messages: [
          {
            conversation_id: "123",
            user_type: 1,
            index_in_conv: "1",
            content_type: 9999,
            content: "",
            content_block: [
              {
                content: {
                  attachment_block: {
                    attachments: [
                      { type: 8, src: "https://cdn.invalid/good.png?sig=secret" },
                      { type: 8, src: { url: largeUrl } },
                      { type: 8, src: "https://cdn.invalid/bad-mime?sig=secret" },
                      { type: 8, src: "https://cdn.invalid/missing?sig=secret" },
                      { type: 8, src: "http://insecure.invalid/nope.png" },
                      {
                        type: 8,
                        src: "",
                        extra: JSON.stringify({
                          preview_url: "https://cdn.invalid/good.png?sig=nested",
                        }),
                      },
                      {
                        type: 8,
                        src: "",
                        local_item: {
                          name: "shot.png",
                          abs_path: "/private/tmp/shot.png",
                          file_type: "image",
                        },
                        extra: { extra: "{}" },
                      },
                    ],
                  },
                },
              },
            ],
          },
        ],
        has_more: false,
      },
    },
  });
  const result = await f.read(input);
  assert.equal(result.outcome, "ok");
  assert.equal(result.messages.length, 1);
  assert.equal(result.messages[0].images, 7);
  assert.equal(result.messages[0].imageUrls.length, 3);
  assert.ok(result.messages[0].imageUrls.every((url) => url === largeUrl));
  assert.deepEqual(
    JSON.parse(JSON.stringify(result.messages[0].localImagePaths)),
    ["/private/tmp/shot.png"],
  );
  assert.equal(
    fetchedUrls.some((url) => url.startsWith("http://")),
    false,
  );
  assert.equal(JSON.stringify(result).includes("sig=secret"), false);
  assert.equal(JSON.stringify(result).includes("sig=nested"), false);
  assert.equal(JSON.stringify(result).includes("cdn.invalid"), false);
  assert.equal(JSON.stringify(result).includes("insecure.invalid"), false);
  assert.equal(result.diagnostics.imageSrcShapes.includes("string:empty"), true);
  assert.equal(
    result.diagnostics.imageExtraInnerShapes.includes("json-object:"),
    true,
  );
});

test("resolves RichMediaCard generated image refs and strips card markup", async () => {
  const pngBytes = Buffer.from([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x00,
  ]);
  const pngDataUrl = `data:image/png;base64,${pngBytes.toString("base64")}`;
  const fetched = [];
  const f = fixture({
    fetchImpl: async (url, options) => {
      fetched.push({ url, credentials: options?.credentials });
      return {
        ok: true,
        status: 200,
        arrayBuffer: async () =>
          pngBytes.buffer.slice(
            pngBytes.byteOffset,
            pngBytes.byteOffset + pngBytes.byteLength,
          ),
      };
    },
    response: {
      code: 0,
      data: {
        messages: [
          {
            conversation_id: "123",
            user_type: 2,
            index_in_conv: "2",
            content: "",
            content_block: [
              {
                content: {
                  text_block: {
                    text: 'Done.\n\n<RichMediaCard>{"refs":["https://cdn.invalid/gen.png","http://insecure.invalid/bad.png"]}</RichMediaCard>\n\n<RichMediaCard>{not-json}</RichMediaCard>\n\nTail.',
                  },
                  thinking_block: { text: "Synthetic private thinking" },
                  generic_tool_block: { arguments: "Synthetic tool input" },
                  creation_block: { secret: "must-not-leak" },
                },
              },
            ],
          },
        ],
        has_more: false,
      },
    },
  });
  const result = await f.read(input);
  assert.equal(result.outcome, "ok");
  assert.equal(result.messages.length, 1);
  assert.equal(result.messages[0].images, 2);
  assert.deepEqual(JSON.parse(JSON.stringify(result.messages[0].imageUrls)), [
    pngDataUrl,
  ]);
  assert.equal(result.messages[0].text.includes("cdn.invalid"), false);
  assert.equal(result.messages[0].text.includes("Done."), true);
  assert.equal(result.messages[0].text.includes("Tail."), true);
  assert.equal(result.messages[0].text.includes("{not-json}"), true);
  assert.equal(fetched.length, 1);
  assert.equal(fetched[0].url, "https://cdn.invalid/gen.png");
  assert.equal(fetched[0].credentials, "omit");
  assert.equal(result.diagnostics.imageResolve.resolved, 1);
  assert.equal(result.diagnostics.imageResolve.failed, 1);
  assert.equal(result.diagnostics.imageResolve.reasons.unsupported_scheme, 1);
  assert.deepEqual(
    JSON.parse(JSON.stringify(result.diagnostics.otherBlockKeys)),
    ["creation_block"],
  );
  assert.equal(JSON.stringify(result).includes("must-not-leak"), false);
  assert.equal(JSON.stringify(result).includes("cdn.invalid"), false);
  assert.equal(result.diagnostics.richMediaCards, 1);
});

test("extracts generated images from gen_image_block without duplicating thumb/origin variants or leaking URLs", async () => {
  const pngBytes = Buffer.from([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x00,
  ]);
  const pngDataUrl = `data:image/png;base64,${pngBytes.toString("base64")}`;
  const fetched = [];
  const f = fixture({
    fetchImpl: async (url, options) => {
      fetched.push({ url, credentials: options?.credentials });
      return {
        ok: true,
        status: 200,
        arrayBuffer: async () =>
          pngBytes.buffer.slice(
            pngBytes.byteOffset,
            pngBytes.byteOffset + pngBytes.byteLength,
          ),
      };
    },
    response: {
      code: 0,
      data: {
        messages: [
          {
            conversation_id: "123",
            user_type: 2,
            index_in_conv: "2",
            content: "",
            content_block: [
              { content: { text_block: { text: "Generated image." } } },
              {
                content: {
                  gen_image_block: {
                    images: [
                      {
                        image_thumb: {
                          url: "https://cdn.invalid/thumb.png?sig=secret",
                        },
                        image_ori: {
                          url: "https://cdn.invalid/origin.png?sig=secret",
                        },
                      },
                    ],
                  },
                },
              },
              {
                content: {
                  rich_media_layout_block: {
                    refs: ["https://cdn.invalid/dup.png?sig=secret"],
                  },
                },
              },
            ],
          },
          {
            conversation_id: "123",
            user_type: 2,
            index_in_conv: "3",
            content: "",
            content_block: [
              { content: { text_block: { text: "Layout fallback." } } },
              {
                content: {
                  rich_media_layout_block: {
                    items: [
                      { url: "https://cdn.invalid/layout.png?sig=secret" },
                    ],
                  },
                },
              },
            ],
          },
        ],
        has_more: false,
      },
    },
  });
  const result = await f.read(input);
  assert.equal(result.outcome, "ok");
  assert.equal(result.messages.length, 2);
  assert.equal(result.messages[0].images, 1);
  assert.deepEqual(JSON.parse(JSON.stringify(result.messages[0].imageUrls)), [
    pngDataUrl,
  ]);
  assert.equal(result.messages[1].images, 1);
  assert.deepEqual(JSON.parse(JSON.stringify(result.messages[1].imageUrls)), [
    pngDataUrl,
  ]);
  assert.deepEqual(fetched, [
    { url: "https://cdn.invalid/origin.png?sig=secret", credentials: "omit" },
    { url: "https://cdn.invalid/layout.png?sig=secret", credentials: "omit" },
  ]);
  assert.equal(JSON.stringify(result).includes("sig=secret"), false);
  assert.equal(JSON.stringify(result).includes("cdn.invalid"), false);
  assert.equal(Array.isArray(result.diagnostics.genImageShapes), true);
  assert.equal(Array.isArray(result.diagnostics.richMediaLayoutShapes), true);
});

test("image history tries an alternate safe source or local copy when the primary expires", async () => {
  const png = "data:image/png;base64,iVBORw0KGgo=";
  const msg = row(1, 1, "Synthetic attachment");
  msg.content_block.push({
    content: {
      attachment_block: {
        attachments: [
          {
            type: 8,
            src: { url: "https://cdn.invalid/expired", preview_url: png },
          },
          {
            type: "image",
            src: "unavailable",
            local_item: { abs_path: "/tmp/synthetic.png" },
          },
          {
            type: 8,
            src: "",
            extra: { extra: JSON.stringify({ image_url: png }) },
          },
          {
            type: 8,
            src: "https://cdn.invalid/expired",
            local_item: JSON.stringify({ abs_path: "C:/Temp/fixture.png" }),
          },
          { type: 8, src: "https://cdn.invalid/missing" },
        ],
      },
    },
  });
  const f = fixture({
    fetchImpl: async () => ({ ok: false, status: 403 }),
    response: { code: 0, data: { messages: [msg], has_more: false } },
  });
  const result = await f.read(input);
  const [message] = JSON.parse(JSON.stringify(result.messages));
  assert.equal(message.images, 5);
  assert.equal(message.text, "Synthetic attachment");
  assert.deepEqual(message.imageUrls, [png, png]);
  assert.deepEqual(message.localImagePaths, [
    "/tmp/synthetic.png",
    "C:/Temp/fixture.png",
  ]);
  assert.equal(JSON.stringify(result).includes("cdn.invalid"), false);
});

test("only completed assistant SVG deliveries with an image card supply a path", async () => {
  const path = "/fixture/DoubaoWork/chats/2026-12-24/task/bird.svg";
  const messages = [row(1, 1, "User"), row(2, 2, "Done"), row(2, 3, "No card")];
  for (const msg of messages) {
    msg.content_block.push({ is_finish: true, content: { file_operation_block: { path, file_type: "svg" } } });
    if (msg !== messages[2]) msg.content_block.push({ content: { rich_media_layout_block: { media: [{ image_item: {} }] } } });
  }
  const f = fixture({response: {code: 0, data: {messages, has_more: false}}});
  const result = await f.read(input);
  const delivered = result.messages.filter((msg) => msg.svgOutputs);
  assert.equal(delivered.length, 1);
  assert.equal(delivered[0].text, "Done");
  assert.equal(delivered[0].svgOutputs[0], path);
});

test("visible SVG code blocks retain their code without extracting hidden tool fields", async () => {
  const msg = row(2, 1, "Caption");
  const code = '<svg viewBox="0 0 20 20"><circle r="5"/></svg>';
  msg.content_block.push({
    content: { code_block: { language: "svg", code } },
  });
  const f = fixture({
    response: { code: 0, data: { messages: [msg], has_more: false } },
  });
  const result = await f.read(input);
  assert.equal(result.messages[0]?.text, `Caption\n\n${code}`);
});
