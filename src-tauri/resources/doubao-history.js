// Read only supported visible text through the signed-in desktop SDK.
async function varyaiDoubaoHistory(input) {
  const unavailable = (reason) => ({
    outcome: "unavailable",
    ...(reason ? { reason } : {}),
  });
  try {
    if (
      !/^\d{1,32}$/.test(input.conversationId || "") ||
      typeof input.expectedAccountId !== "string" ||
      (input.cursor !== null && !/^\d{1,32}$/.test(input.cursor || ""))
    )
      return unavailable();
    const chunkCandidates = [
      ...new Set(
        [
          globalThis["chunk_@flow-web/desktop"],
          globalThis["@flow-web/desktop:stable"],
          ...Object.keys(globalThis)
            .filter((key) => key.startsWith("chunk_"))
            .map((key) => globalThis[key]),
        ].filter(Array.isArray),
      ),
    ];
    const extractRequire = (chunks) => {
      let req;
      try {
        chunks.push([
          [`varyai-history-${Date.now()}`],
          {},
          (runtime) => {
            req = runtime;
          },
        ]);
        chunks.pop();
      } catch {
        return null;
      }
      return req?.m ? req : null;
    };
    const findStore = (req) => {
      const candidates = [];
      for (const [id, fn] of Object.entries(req.m)) {
        if (!fn.toString().includes("flow-account-user-info-store")) continue;
        try {
          const mod = req(id);
          for (const value of Object.values(mod || {})) {
            if (
              typeof value?.getState === "function" &&
              "userInfo" in value.getState()
            ) {
              candidates.push(value);
            }
          }
        } catch {
          // Ignore unrelated modules that fail lazy evaluation.
        }
      }
      return candidates[0] || null;
    };
    const findHistoryCall = (req) => {
      const entries = Object.entries(req.m).map(([id, fn]) => [
        id,
        fn.toString(),
      ]);
      const tiers = [
        (src) =>
          /\/im\/chain\/single/.test(src) &&
          src.includes("pull_singe_chain_uplink_body") &&
          src.includes("downlinkKey"),
        (src) =>
          /\/im\/chain\/single/.test(src) &&
          src.includes("pull_singe_chain_uplink_body"),
        (src) => /\/im\/chain\/single/.test(src),
      ];
      for (const predicate of tiers) {
        for (const [id, src] of entries) {
          if (!predicate(src)) continue;
          try {
            const mod = req(id);
            const calls = Object.values(mod || {}).filter(
              (value) => typeof value === "function",
            );
            if (calls.length === 1) return calls[0];
          } catch {
            // Try the next candidate module.
          }
        }
      }
      return null;
    };
    let store = null;
    let historyCall = null;
    for (const chunks of chunkCandidates) {
      const req = extractRequire(chunks);
      if (!req) continue;
      const candidateStore = findStore(req);
      const candidateCall = findHistoryCall(req);
      if (candidateStore && candidateCall) {
        store = candidateStore;
        historyCall = candidateCall;
        break;
      }
    }
    if (!store || !historyCall) return unavailable();
    const currentAccount = () => store.getState().userInfo?.user_id_str;
    if (currentAccount() !== input.expectedAccountId)
      return unavailable("accountMismatch");
    const result = await historyCall({
      conversation_id: input.conversationId,
      anchor_index:
        input.cursor === null ? Number.MAX_SAFE_INTEGER : Number(input.cursor),
      conversation_type: 3,
      direction: 1,
      limit: 20,
      ext: {},
      filter: { index_list: [] },
    });
    if (currentAccount() !== input.expectedAccountId)
      return unavailable("accountMismatch");
    if (
      result?.code !== 0 ||
      !Array.isArray(result.data?.messages) ||
      typeof result.data.has_more !== "boolean"
    )
      return unavailable();
    const data = result.data;
    let preserved = true;
    const messages = [];
    if (
      data.messages.some(
        (row) => !row || !/^\d{1,20}$/.test(String(row.index_in_conv)),
      )
    )
      return unavailable();
    const rows = [...data.messages].sort((a, b) => {
      const x = BigInt(a.index_in_conv),
        y = BigInt(b.index_in_conv);
      return x < y ? -1 : x > y ? 1 : 0;
    });
    for (const row of rows) {
      if (String(row.conversation_id) !== input.conversationId) {
        preserved = false;
        continue;
      }
      if (![1, 2].includes(row.user_type)) {
        continue;
      }
      const texts = [];
      let images = 0;
      if (Array.isArray(row.content_block) && row.content_block.length) {
        for (const block of row.content_block) {
          for (const kind of ["text_block", "markdown_block"]) {
            const value = block?.content?.[kind]?.text;
            if (typeof value === "string" && value.trim()) texts.push(value);
          }
          const attachments = block?.content?.attachment_block?.attachments;
          if (Array.isArray(attachments))
            images += attachments.filter(
              (value) => value?.type === "image",
            ).length;
        }
      }
      if (
        !texts.length &&
        row.content_type === 1 &&
        typeof row.content === "string"
      ) {
        try {
          const content = JSON.parse(row.content);
          if (
            content &&
            !Array.isArray(content) &&
            typeof content.text === "string" &&
            content.text.trim()
          ) {
            texts.push(content.text);
          }
        } catch {
          // Ignore non-JSON or unsupported bodies without leaking raw content.
        }
      }
      const text = texts.join("\n");
      if (text || images)
        messages.push({
          role: row.user_type === 1 ? "user" : "assistant",
          text,
          images,
        });
    }
    const oldest = rows[0]?.index_in_conv;
    const fallback = rows.every(
      (message) => String(message.conversation_id) === input.conversationId,
    )
      ? oldest
      : undefined;
    const next = data.has_more
      ? String(data.next_index ?? fallback ?? "")
      : null;
    if (
      next !== null &&
      (!/^\d{1,16}$/.test(next) ||
        !Number.isSafeInteger(Number(next)) ||
        (input.cursor !== null && BigInt(next) >= BigInt(input.cursor)) ||
        !data.messages.length)
    )
      return unavailable();
    if (currentAccount() !== input.expectedAccountId)
      return unavailable("accountMismatch");
    return {
      outcome: "ok",
      messages,
      next,
      complete: !data.has_more && preserved,
      preserved,
    };
  } catch {
    return unavailable();
  }
}
