// An edition's existing native client owns account and storage access.
function createHistory(manager) {
  const sessionId = (value) =>
    typeof value === "string" && /^[a-f0-9]{24}$/i.test(value);
  const text = (value, limit) =>
    typeof value === "string" ? value.trim().slice(0, limit) : "";
  const millis = (value) => {
    const time = Number(value);
    const ms = time < 1e12 ? time * 1000 : time;
    return Number.isSafeInteger(ms) && ms > 0 && ms <= Date.now() + 60_000
      ? ms
      : 0;
  };
  const request = async (method, data) => {
    const client = await manager?.getClient();
    const command = {
      service: "lite",
      method,
      data: { ...data, env: "local" },
    };
    const result = await client?.request(
      manager.wrapRequestWithCredential?.(command) ?? command,
    );
    if (result?.code !== 0) throw Error("history_unavailable");
    // Solo Lite wraps the history RPC result in a transport success response.
    const payload = result.data;
    if (typeof payload?.code !== "number") return payload;
    if (payload.code !== 0) throw Error("history_unavailable");
    return payload.data;
  };
  const visibleText = (value, chat) => {
    if (typeof value === "string") {
      const candidate = value.trim();
      if (!candidate.startsWith("[") && !candidate.startsWith("{"))
        return text(value, 16_384);
      try {
        value = JSON.parse(value);
      } catch {
        return "";
      }
    }
    if (Array.isArray(value?.messages)) {
      return text(
        value.messages
          .slice(0, 100)
          .map((item) => {
            if (item?.type === "text_message")
              return text(item.text_message?.content, 16_384);
            if (item?.type !== "plan_item" || item.plan_item?.hide) return "";
            const plan = item.plan_item;
            const tool = plan?.tool_call_info?.name;
            if (tool === "finish" || tool === "response_to_user") {
              // The client renders this specific summary as the assistant reply.
              return (
                text(plan.tool_call_info.params?.summary, 16_384) ||
                text(plan.thought, 16_384)
              );
            }
            return chat && !tool ? text(plan?.thought, 16_384) : "";
          })
          .filter(Boolean)
          .join("\n"),
        16_384,
      );
    }
    const parts = Array.isArray(value) ? value : [value];
    return text(
      parts
        .slice(0, 100)
        .filter((part) => part?.type === "text")
        .map((part) => text(part.text_content ?? part.data?.content, 16_384))
        .filter(Boolean)
        .join("\n"),
      16_384,
    );
  };
  const sessionPage = async (project, sessions) => {
    let pageToken;
    for (let page = 0; page < 4; page++) {
      const data = await request("list_chat_sessions", {
        page_size: 100,
        ...(project ? { local_project_id: project } : {}),
        ...(pageToken ? { page_token: pageToken } : {}),
      });
      if (!Array.isArray(data?.items)) throw Error("history_unavailable");
      for (const row of data.items.slice(0, 100)) {
        if (
          !sessionId(row?.chat_session_id) ||
          row.remote_project_id ||
          (row.env && row.env !== "local")
        )
          continue;
        sessions.set(row.chat_session_id, {
          id: row.chat_session_id,
          title: text(row.title, 160),
          model: text(row.model_name, 200),
          // Prefer message activity when supplied. Ignore pins and status refresh timestamps.
          time: millis(row.last_message_at ?? row.updated_at ?? row.created_at),
        });
      }
      const next = text(data.next_page_token, 512);
      if (!next) return false;
      if (next === pageToken || sessions.size >= 600) return true;
      pageToken = next;
    }
    return true;
  };
  return {
    async list() {
      const sessions = new Map();
      let partial = await sessionPage(null, sessions).catch(() => true);
      if (!sessions.size) {
        // Some IDE versions require a local project in the session query.
        const projects = await request("list_projects_v2", {
          in_project_kind: ["workspace", "empty"],
          page_size: 20,
        });
        if (!Array.isArray(projects?.items)) throw Error("history_unavailable");
        const ids = projects.items
          .filter((project) => !project.env || project.env === "local")
          .map((project) =>
            text(project.local_project_id ?? project.project_id, 128),
          )
          .filter(Boolean);
        const results = await Promise.all(
          ids
            .slice(0, 8)
            .map((id) => sessionPage(id, sessions).catch(() => true)),
        );
        partial =
          !!projects.next_page_token || ids.length > 8 || results.some(Boolean);
      }
      const rows = [...sessions.values()].sort((a, b) => b.time - a.time);
      return {
        sessions: rows.slice(0, 600),
        partial: partial || rows.length > 600,
      };
    },
    async messages(id) {
      if (!sessionId(id)) throw Error("history_unavailable");
      const messages = [];
      let pageToken,
        complete = false;
      let remaining = 256 * 1024;
      for (let page = 0; page < 6; page++) {
        const data = await request("get_messages", {
          chat_session_id: id,
          page_size: 20,
          ...(pageToken ? { page_token: pageToken } : {}),
        });
        if (!Array.isArray(data?.items)) throw Error("history_unavailable");
        const items = data.items.slice(0, 20).flatMap((row) => {
          if (
            (row?.chat_session_id && row.chat_session_id !== id) ||
            !["user", "assistant"].includes(row?.role) ||
            row.status === "pending"
          )
            return [];
          const body =
            visibleText(row.content, row.agent_type === "chat") ||
            (row.role === "user" ? visibleText(row.query) : "");
          remaining -= body.length;
          if (remaining < 0) return [];
          return body
            ? [{ role: row.role, text: body, time: millis(row.created_at) }]
            : [];
        });
        messages.unshift(...items);
        if (remaining < 0) break;
        const next = text(data.next_page_token, 512);
        if (!next) {
          complete = true;
          break;
        }
        if (next === pageToken) break;
        pageToken = next;
      }
      return { messages, complete };
    },
  };
}
module.exports = { createHistory };
