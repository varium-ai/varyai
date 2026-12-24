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
  const textParts = (value, images) => {
    const parts = Array.isArray(value) ? value : [value];
    if (images) {
      for (const part of parts.slice(0,100)) {
        if (part?.thought || part?.hide || !["image","image_url","input_image","output_image"].includes(part?.type)) continue;
        const url = part.image_url?.url ?? part.image_url ?? part.image_content?.url ?? part.url;
        images.push(typeof url === "string" && url.startsWith("data:image/") ? url : "");
      }
    }
    return text(
      parts
        .slice(0, 100)
        .filter((part) => part?.type === "text")
        .map((part) =>
          text(part.text_content ?? part.data?.content ?? part.text, 16_384),
        )
        .filter(Boolean)
        .join("\n"),
      16_384,
    );
  };
  const visibleText = (value, chat, images) => {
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
              return typeof item.text_message?.content === "string"
                ? text(item.text_message.content, 16_384)
                : textParts(item.text_message?.content, images);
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
    return textParts(value, images);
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
        const lastMessage = millis(row.last_message_at);
        const created = millis(row.created_at);
        const previous = sessions.get(row.chat_session_id);
        const model = text(row.model_name, 200);
        const time = lastMessage || created;
        if (
          previous &&
          (previous.time > time ||
            (previous.time === time && !previous.creationTimeOnly))
        ) {
          if (!previous.model) previous.model = model;
          continue;
        }
        sessions.set(row.chat_session_id, {
          id: row.chat_session_id,
          title: text(row.title, 160),
          model: model || previous?.model || "",
          // Prefer message activity when supplied. Ignore pins and status refresh timestamps.
          time,
          ...(!lastMessage && created ? { creationTimeOnly: true } : {}),
        });
      }
      const next = text(data.next_page_token, 512);
      if (!next) return false;
      if (next === pageToken || sessions.size >= 600) return true;
      pageToken = next;
    }
    return true;
  };
  const metadata = (value) => {
    if (typeof value !== "string") return value;
    try {
      return JSON.parse(value);
    } catch {
      return null;
    }
  };
  const modelLabel = (info) =>
    text(info?.display_model_name, 200) ||
    text(info?.display_name, 200) ||
    text(info?.displayName, 200) ||
    text(info?.config_name, 200) ||
    text(info?.configName, 200) ||
    text(info?.model_name, 200) ||
    text(info?.name, 200);
  const sessionModel = async (id) => {
    let pageToken;
    const seen = new Set();
    for (let page = 0; page < 6; page++) {
      const data = await request("get_messages", {
        chat_session_id: id,
        page_size: 20,
        ...(pageToken ? { page_token: pageToken } : {}),
      });
      if (!Array.isArray(data?.items)) return;
      let latestModel,
        latestTime = -1;
      for (const row of data.items.slice(0, 20)) {
        if (
          row?.remote_project_id ||
          (row?.env && row.env !== "local") ||
          (row?.chat_session_id && row.chat_session_id !== id) ||
          !["user", "assistant"].includes(row?.role) ||
          row.status === "pending"
        )
          continue;
        const context = metadata(row.user_message_context);
        const info = context?.model_info ?? context?.modelInfo;
        const smart = metadata(row.model_smart_selection_meta);
        const customId = info?.custom_model_id ?? info?.customModelId;
        const model =
          (["auto", "max"].includes(text(smart?.mode, 20).toLowerCase()) &&
            modelLabel(smart)) ||
          modelLabel(info) ||
          text(row.model_name, 200) ||
          text(info?.model_id, 200) ||
          text(info?.custom_model_uniq_id, 200) ||
          text(customId, 200) ||
          (Number.isSafeInteger(customId) && customId > 0 && String(customId));
        const time = millis(row.created_at);
        if (model && time >= latestTime) {
          latestModel = model;
          latestTime = time;
        }
      }
      if (latestModel) return latestModel;
      pageToken = text(data.next_page_token, 512);
      if (!pageToken || seen.has(pageToken)) return;
      seen.add(pageToken);
    }
  };
  return {
    async models(ids) {
      if (!Array.isArray(ids) || ids.length > 60 || !ids.every(sessionId))
        throw Error("history_unavailable");
      const result = {};
      for (let i = 0; i < ids.length; i += 4) {
        await Promise.all(
          ids.slice(i, i + 4).map(async (id) => {
            const model = await sessionModel(id).catch(() => null);
            if (model) result[id] = model;
          }),
        );
      }
      return result;
    },
    async list() {
      const sessions = new Map();
      let partial = await sessionPage(null, sessions).catch(() => true);
      // The global query may contain only unfiled sessions even when it succeeds.
      const projects = new Set();
      let token;
      try {
        for (let page = 0; page < 4; page++) {
          const data = await request("list_projects_v2", {
            in_project_kind: ["workspace", "empty"],
            page_size: 20,
            ...(token ? { page_token: token } : {}),
          });
          if (!Array.isArray(data?.items)) throw Error("history_unavailable");
          for (const project of data.items.slice(0, 20)) {
            if (project?.env && project.env !== "local") continue;
            const id = text(
              project?.local_project_id ?? project?.project_id,
              128,
            );
            if (id) projects.add(id);
          }
          const next = text(data.next_page_token, 512);
          if (!next) break;
          if (next === token || page === 3) {
            partial = true;
            break;
          }
          token = next;
        }
      } catch {
        partial = true;
      }
      const ids = [...projects];
      for (let start = 0; start < ids.length; start += 4) {
        if (sessions.size >= 600) {
          partial = true;
          break;
        }
        const results = await Promise.all(
          ids
            .slice(start, start + 4)
            .map((id) => sessionPage(id, sessions).catch(() => true)),
        );
        partial ||= results.some(Boolean);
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
      // Stay inside the existing two MiB bridge response ceiling.
      let imageBudget = 512 * 1024;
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
          const images = [];
          const body =
            visibleText(row.content, row.agent_type === "chat", images) ||
            (row.role === "user" && !images.length ? visibleText(row.query, false, images) : "");
          const imageUrls = images.slice(0,32).map((url) => {
            if (url.length > imageBudget || !/^data:image\/(png|jpeg|gif|webp|svg\+xml);base64,[A-Za-z0-9+/=]+$/.test(url)) return "";
            imageBudget -= url.length;
            return url;
          });
          remaining -= body.length;
          if (remaining < 0) return [];
          return body || imageUrls.length
            ? [{ role: row.role, text: body, time: millis(row.created_at), ...(imageUrls.length ? { imageUrls } : {}) }]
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
