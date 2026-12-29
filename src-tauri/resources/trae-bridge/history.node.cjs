const assert = require("node:assert/strict");
const test = require("node:test");
const { createHistory } = require("./history.cjs");

const id = "683cf837cfaa001122334455";
const other = "683cf837cfaa001122334456";

test("projects only explicit RunCommand fields from visible assistant plan items", async () => {
  const terminal = (name, command, extra = {}) => ({
    type: "plan_item",
    plan_item: {
      ...extra,
      tool_call_info: {
        name,
        params: { command, unrelated: "omit-private" },
        result: {
          output: "fixture output",
          exit_code: 2,
          internal: "omit-private",
        },
      },
    },
  });
  const history = createHistory({
    getClient: async () => ({
      request: async () => ({
        code: 0,
        data: {
          items: [
            {
              role: "assistant",
              chat_session_id: id,
              content: {
                messages: [
                  terminal("RunCommand", "printf fixture"),
                  terminal("RunCommand", "omit-hidden", { hide: true }),
                  terminal("mcp__foreign__RunCommand", "omit-foreign"),
                  terminal("RunCommand", { text: "omit-object" }),
                ],
              },
            },
            {
              role: "assistant",
              chat_session_id: other,
              content: {
                messages: [terminal("RunCommand", "omit-other-session")],
              },
            },
          ],
        },
      }),
    }),
  });
  const result = await history.messages(id);
  assert.deepEqual(result.messages[0].commands, [
    { command: "printf fixture", output: "fixture output", status: "failed" },
  ]);
  assert.doesNotMatch(JSON.stringify(result), /omit-/);
});

test("reads historical model metadata from older pages without borrowing a model from another message body or session", async () => {
  const requests = [];
  const history = createHistory({
    getClient: async () => ({
      async request({ data }) {
        requests.push(data.page_token);
        const row = { chat_session_id: id, role: "assistant" };
        const rows = data.page_token
          ? [
              {
                ...row,
                user_message_context: JSON.stringify({
                  modelInfo: { configName: "legacy-model-id" },
                }),
              },
            ]
          : [
              {
                ...row,
                user_message_context: "{invalid",
                content: "model_name",
              },
              { ...row, chat_session_id: other, model_name: "unrelated" },
            ];
        return { code: 0, data: { items: rows, next_page_token: "older" } };
      },
    }),
  });
  assert.deepEqual(await history.models([id]), { [id]: "legacy-model-id" });
  assert.deepEqual(requests, [undefined, "older"]);
});

test("prefers the recorded smart-selection model and retains historical display names", async () => {
  const history = createHistory({
    getClient: async () => ({
      async request({ data }) {
        const context = JSON.stringify({
          model_info: { config_name: "fixture-id", display_name: "Fixture" },
        });
        const row = { role: "assistant", user_message_context: context };
        if (data.chat_session_id === id)
          row.model_smart_selection_meta = JSON.stringify({
            mode: "auto",
            config_name: "resolved-id",
          });
        return { code: 0, data: { items: [row] } };
      },
    }),
  });
  assert.deepEqual(await history.models([id, other]), {
    [id]: "resolved-id",
    [other]: "Fixture",
  });
});

test("recovers only the recorded model from recent local messages on the requested page", async () => {
  const history = createHistory({
    getClient: async () => ({
      async request({ method, data }) {
        assert.equal(method, "get_messages");
        assert.equal(data.env, "local");
        if (data.chat_session_id === other) throw Error("unavailable");
        const record = (session, time, model, status = "done") => ({
          chat_session_id: session,
          created_at: time,
          role: "assistant",
          status,
          user_message_context: { model_info: { model_name: model } },
          content: "private fixture",
        });
        return {
          code: 0,
          data: {
            items: [
              record(id, 1700000100, "current"),
              record(id, 1700000000, "previous"),
              record(other, 1700000200, "foreign"),
              record(id, 1700000300, "unfinished", "pending"),
            ],
          },
        };
      },
    }),
  });
  assert.deepEqual(await history.models([id, other]), { [id]: "current" });
});

test("reads the nested native response used by TRAE Solo Lite", async () => {
  const history = createHistory({
    async getClient() {
      return {
        async request(command) {
          if (command.method === "list_projects_v2")
            return { code: 0, data: { items: [] } };
          if (command.method === "list_chat_sessions") {
            return {
              code: 0,
              data: {
                code: 0,
                data: {
                  items: [{ chat_session_id: id, title: "IDE session" }],
                },
              },
            };
          }
          assert.equal(command.method, "get_messages");
          assert.equal(command.data.chat_session_id, id);
          return {
            code: 0,
            data: {
              code: 0,
              data: {
                items: [
                  {
                    role: "user",
                    content: [{ type: "text", text_content: "Question" }],
                  },
                  {
                    role: "assistant",
                    content: {
                      task_id: "fixture",
                      messages: [
                        {
                          type: "plan_item",
                          plan_item: {
                            thought: "",
                            reasoning_content: "Hidden reasoning",
                            tool_call_info: {
                              name: "finish",
                              params: {
                                summary: "Answer",
                                unrelated: "Ignored",
                              },
                              result: { data: "Ignored" },
                            },
                          },
                        },
                      ],
                    },
                  },
                ],
              },
            },
          };
        },
      };
    },
  });
  assert.deepEqual(await history.list(), {
    sessions: [{ id, title: "IDE session", model: "", time: 0 }],
    partial: false,
  });
  assert.deepEqual(await history.messages(id), {
    messages: [
      { role: "user", text: "Question", time: 0 },
      { role: "assistant", text: "Answer", time: 0 },
    ],
    complete: true,
  });
});

test("an unsuccessful nested reply never appears as a complete transcript", async () => {
  const history = createHistory({
    async getClient() {
      return {
        async request() {
          return { code: 0, data: { code: 1, data: { items: [] } } };
        },
      };
    },
  });
  await assert.rejects(history.messages(id), /history_unavailable/);
});

test("local inventory finds project-scoped IDE sessions and ignores pin times", async () => {
  const requested = [];
  const history = createHistory({
    async getClient() {
      return {
        async request(command) {
          requested.push(command.data);
          if (command.method === "list_projects_v2")
            return {
              code: 0,
              data: { items: [{ project_id: "fixture-project" }] },
            };
          if (!command.data.local_project_id)
            return { code: 0, data: { items: [] } };
          return {
            code: 0,
            data: {
              items: [
                {
                  chat_session_id: id,
                  title: "Local",
                  last_message_at: 1760000000,
                  updated_at: 1760100000,
                  pinned_at: 1760200000,
                  user_id: "fixture-private",
                },
                { chat_session_id: other, title: "Remote", env: "remote" },
              ],
            },
          };
        },
      };
    },
  });
  assert.deepEqual(await history.list(), {
    sessions: [{ id, title: "Local", model: "", time: 1760000000000 }],
    partial: false,
  });
  assert.ok(requested.every((data) => data.env === "local"));
});

test("history pages project visible turns without foreign messages or tools", async () => {
  const history = createHistory({
    async getClient() {
      return {
        async request(command) {
          assert.equal(command.method, "get_messages");
          assert.equal(command.data.chat_session_id, id);
          if (command.data.page_token) {
            return {
              code: 0,
              data: {
                items: [
                  {
                    chat_session_id: id,
                    role: "user",
                    content: JSON.stringify([
                      { type: "text", text_content: "Question" },
                    ]),
                  },
                ],
              },
            };
          }
          return {
            code: 0,
            data: {
              next_page_token: "older",
              items: [
                {
                  chat_session_id: other,
                  role: "assistant",
                  content: "Foreign",
                },
                {
                  chat_session_id: id,
                  role: "tool",
                  content: "Private arguments",
                },
                {
                  chat_session_id: id,
                  role: "assistant",
                  content: JSON.stringify({
                    task_id: "fixture",
                    messages: [
                      {
                        type: "plan_item",
                        plan_item: {
                          thought: "Private arguments",
                          tool_call_info: { name: "synthetic-tool" },
                        },
                      },
                      {
                        type: "plan_item",
                        plan_item: {
                          thought: "Answer",
                          reasoning_content: "Private reasoning",
                          tool_call_info: { name: "response_to_user" },
                        },
                      },
                    ],
                  }),
                },
              ],
            },
          };
        },
      };
    },
  });
  assert.deepEqual(await history.messages(id), {
    messages: [
      { role: "user", text: "Question", time: 0 },
      { role: "assistant", text: "Answer", time: 0 },
    ],
    complete: true,
  });
  await assert.rejects(history.messages("invalid"), /history_unavailable/);
});

test("mixed inventory reads later project pages and ignores maintenance timestamps", async () => {
  const created = 1700000000;
  const history = createHistory({
    getClient: async () => ({
      async request({ method, data }) {
        const result =
          method === "list_projects_v2"
            ? data.page_token
              ? { items: [{ local_project_id: "project" }] }
              : { items: [], next_page_token: "next" }
            : data.local_project_id
              ? {
                  items: [
                    { chat_session_id: other, last_message_at: created + 1 },
                  ],
                }
              : {
                  items: [
                    {
                      chat_session_id: id,
                      created_at: created,
                      updated_at: created + 9,
                    },
                  ],
                };
        return { code: 0, data: result };
      },
    }),
  });
  const result = await history.list();
  assert.equal(result.partial, false);
  assert.deepEqual(
    result.sessions.map(({ id, time }) => [id, time]),
    [
      [other, (created + 1) * 1000],
      [id, created * 1000],
    ],
  );
});

test("a failed project list preserves known sessions and marks inventory partial", async () => {
  const history = createHistory({
    getClient: async () => ({
      async request({ method }) {
        if (method === "list_projects_v2") throw Error("unavailable");
        return { code: 0, data: { items: [{ chat_session_id: id }] } };
      },
    }),
  });
  assert.deepEqual(await history.list(), {
    sessions: [{ id, title: "", model: "", time: 0 }],
    partial: true,
  });
});

test("IDE replies retain typed text blocks and exclude adjacent reasoning and tool content", async () => {
  const rows = [
    { role: "user", query: [{ type: "text", text: "Question" }] },
    {
      role: "assistant",
      content: {
        messages: [
          {
            type: "text_message",
            text_message: {
              content: [
                { type: "text", text: "First paragraph" },
                { type: "reasoning", text: "Private thought" },
                { type: "tool_result", text: "Private tool output" },
              ],
            },
          },
          {
            type: "text_message",
            text_message: { content: "Second paragraph" },
          },
        ],
      },
    },
  ];
  const history = createHistory({
    getClient: async () => ({
      request: async () => ({ code: 0, data: { items: rows } }),
    }),
  });
  assert.deepEqual(await history.messages(id), {
    complete: true,
    messages: [
      { role: "user", text: "Question", time: 0 },
      { role: "assistant", text: "First paragraph\nSecond paragraph", time: 0 },
    ],
  });
});

test("image-only visible parts survive without sending remote URLs or tool content", async () => {
  const url = "data:image/png;base64,iVBORw0KGgo=";
  const items = [
    { role: "user", query: [{ type: "image_url", image_url: { url } }] },
    {
      role: "assistant",
      content: {
        messages: [
          {
            type: "text_message",
            text_message: {
              content: [
                { type: "image", url },
                { type: "tool_result", url },
                { type: "image", url: "https://invalid.example/private" },
              ],
            },
          },
        ],
      },
    },
  ];
  const history = createHistory({
    getClient: async () => ({
      request: async () => ({ code: 0, data: { items } }),
    }),
  });
  assert.deepEqual((await history.messages(id)).messages, [
    { role: "user", text: "", time: 0, imageUrls: [url] },
    { role: "assistant", text: "", time: 0, imageUrls: [url, ""] },
  ]);
});

test("user query paste files are scoped and stay separate from image URLs", async () => {
  const file = "abc12345-1234-4567-8901-123456789abc_image.png";
  const attachment = (uri) => ({
    type: "attachment",
    data: { uri, filename: "image.png" },
  });
  const query = [
    attachment("/private/other/image.png"),
    attachment("/data/Trae CN/User/workspaceStorage/123/paste-files/" + file),
    { ...attachment("/private/secret.png"), hide: true },
  ];
  const items = [
    { role: "user", content: "Question", query: JSON.stringify(query) },
    { role: "assistant", query },
  ];
  const history = createHistory({
    getClient: async () => ({
      request: async () => ({ code: 0, data: { items } }),
    }),
  });
  assert.deepEqual((await history.messages(id)).messages, [
    { role: "user", text: "Question", time: 0, pasteFiles: ["123/" + file] },
  ]);
});

test("resolve only a visible user TOS image once through the native signed map", async (t) => {
  const key = "tos-alisg-i-test-sg/i18n/one/two/abc_123_png_480x300";
  const part = { type: "image", image_id: key };
  const items = [
    {
      role: "user",
      content: [part],
      query: [{ type: "image", data: { image_id: key } }],
    },
    { role: "assistant", content: [part] },
    { role: "user", content: [{ ...part, hide: true }] },
    {
      role: "user",
      content: [{ type: "image", image_id: "https://invalid.example" }],
    },
  ];
  let calls = 0;
  let signed = "https://p16-copilot-sign-sg.traecdn.ai/example";
  const history = createHistory({
    getClient: async () => ({
      request: async ({ service, method, data }) => {
        if (method === "get_messages") return { code: 0, data: { items } };
        assert.equal(service, "multimodal");
        assert.equal(method, "get_resource_url");
        assert.deepEqual(data.uri_list, [key]);
        calls++;
        return { code: 0, data: { url_map: { [key]: signed } } };
      },
    }),
  });
  const largePng = Buffer.alloc(7 * 1024 * 1024);
  Buffer.from("iVBORw0KGgo=", "base64").copy(largePng);
  const download = t.mock.method(globalThis, "fetch", async (url, init) => {
    assert.equal(String(url), signed);
    assert.equal(init.redirect, "error");
    assert.equal(init.credentials, "omit");
    return new Response(largePng, {
      headers: { "content-type": "image/png" },
    });
  });
  const rows = (await history.messages(id)).messages;
  assert.equal(rows[0].imageUrls.length, 1);
  assert.ok(
    rows[0].imageUrls[0] ===
      "data:image/png;base64," + largePng.toString("base64"),
  );
  assert.deepEqual(
    rows.slice(1).map((x) => x.imageUrls),
    [[""], [""]],
  );
  assert.equal(calls, 1);
  signed = "https://p16-copilot-sign-sg.traecdn.ai.invalid.example/bad";
  assert.deepEqual((await history.messages(id)).messages[0].imageUrls, [""]);
  assert.equal(download.mock.callCount(), 1);
});
