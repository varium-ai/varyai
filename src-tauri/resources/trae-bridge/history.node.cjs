const assert = require("node:assert/strict");
const test = require("node:test");
const { createHistory } = require("./history.cjs");

const id = "683cf837cfaa001122334455";
const other = "683cf837cfaa001122334456";

test("reads the nested native response used by TRAE Solo Lite", async () => {
  const history = createHistory({
    async getClient() {
      return {
        async request(command) {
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
