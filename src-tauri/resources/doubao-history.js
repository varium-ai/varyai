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
    const runtimes = [
      ...new Set(
        [
          globalThis["chunk_@flow-web/desktop"],
          globalThis["@flow-web/desktop:stable"],
        ].filter(Array.isArray),
      ),
    ];
    if (runtimes.length !== 1) return unavailable();
    let require;
    const chunks = runtimes[0];
    chunks.push([
      [`varyai-history-${Date.now()}`],
      {},
      (runtime) => {
        require = runtime;
      },
    ]);
    chunks.pop();
    if (!require?.m) return unavailable();
    const moduleWith = (predicate) => {
      const matches = Object.entries(require.m).filter(([, fn]) =>
        predicate(fn.toString()),
      );
      if (matches.length !== 1) throw new Error();
      return require(matches[0][0]);
    };
    const userModule = moduleWith((source) =>
      source.includes("flow-account-user-info-store"),
    );
    const stores = [
      ...new Set(
        Object.values(userModule).filter(
          (value) =>
            typeof value?.getState === "function" &&
            "userInfo" in value.getState(),
        ),
      ),
    ];
    if (stores.length !== 1) return unavailable();
    const currentAccount = () => stores[0].getState().userInfo?.user_id_str;
    if (currentAccount() !== input.expectedAccountId)
      return unavailable("accountMismatch");
    const service = moduleWith(
      (source) =>
        source.includes('url:"/im/chain/single"') &&
        source.includes("pull_singe_chain_uplink_body") &&
        source.includes("downlinkKey") &&
        source.length < 3000,
    );
    const calls = Object.values(service).filter(
      (value) => typeof value === "function",
    );
    if (calls.length !== 1) return unavailable();
    const result = await calls[0]({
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
      typeof result.data.has_more !== "boolean" ||
      result.data.messages.length > 20
    )
      return unavailable();
    const data = result.data;
    let preserved = true;
    let bytes = 0;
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
      if (
        String(row.conversation_id) !== input.conversationId ||
        ![1, 2].includes(row.user_type)
      ) {
        preserved = false;
        continue;
      }
      const texts = [];
      let images = 0;
      if (Array.isArray(row.content_block) && row.content_block.length) {
        if (row.content_block.length > 10000) {
          preserved = false;
          continue;
        }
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
        typeof row.content === "string" &&
        row.content.length <= 256 * 1024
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
          } else {
            preserved = false;
          }
        } catch {
          preserved = false;
        }
      }
      const text = texts.join("\n");
      if (!text && !images) preserved = false;
      const size = new TextEncoder().encode(text).length;
      if (size > 128 * 1024 || bytes + size > 192 * 1024) {
        preserved = false;
        continue;
      }
      bytes += size;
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
