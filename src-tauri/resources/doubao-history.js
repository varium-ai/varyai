// Read only supported visible text through the signed-in desktop SDK.
async function varyaiDoubaoHistory(input) {
  const safeText = (value, max = 300) => {
    if (value == null) return undefined;
    return String(value).replace(/[\u0000-\u001f\u007f]+/g, " ").slice(0, max);
  };
  const safeError = (err) => ({
    errorName: safeText(err?.name, 80),
    errorMessage: safeText(err?.message ?? err, 300),
  });
  const unavailable = (reason, diagnostics) => ({
    outcome: "unavailable",
    ...(reason ? { reason } : {}),
    ...(diagnostics ? { diagnostics } : {}),
  });
  try {
    if (
      !/^\d{1,32}$/.test(input.conversationId || "") ||
      typeof input.expectedAccountId !== "string" ||
      (input.cursor !== null && !/^\d{1,32}$/.test(input.cursor || ""))
    ) {
      return unavailable(undefined, {
        stage: "invalid_input",
        validConversationId: /^\d{1,32}$/.test(input.conversationId || ""),
        hasExpectedAccountId: typeof input.expectedAccountId === "string",
        cursor: input.cursor === null ? null : safeText(input.cursor, 40),
      });
    }
    const chunkKeyNames = [
      ...new Set(
        [
          "chunk_@flow-web/desktop",
          "@flow-web/desktop:stable",
          ...Object.keys(globalThis).filter((key) => key.startsWith("chunk_")),
        ].filter((key) => Array.isArray(globalThis[key])),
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
      } catch (err) {
        return { error: safeError(err) };
      }
      return req?.m ? { req } : { error: { errorMessage: "missing require.m" } };
    };
    const findStore = (req) => {
      const candidates = [];
      const errors = [];
      let moduleHits = 0;
      for (const [id, fn] of Object.entries(req.m)) {
        if (!fn.toString().includes("flow-account-user-info-store")) continue;
        moduleHits += 1;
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
        } catch (err) {
          if (errors.length < 3) errors.push(safeError(err));
        }
      }
      return {
        store: candidates[0] || null,
        moduleHits,
        candidateCount: candidates.length,
        errors,
      };
    };
    const findHistoryCall = (req) => {
      const entries = Object.entries(req.m).map(([id, fn]) => [
        id,
        fn.toString(),
      ]);
      const tiers = [
        [
          "strict",
          (src) =>
            /\/im\/chain\/single/.test(src) &&
            src.includes("pull_singe_chain_uplink_body") &&
            src.includes("downlinkKey"),
        ],
        [
          "uplink_body",
          (src) =>
            /\/im\/chain\/single/.test(src) &&
            src.includes("pull_singe_chain_uplink_body"),
        ],
        ["url_only", (src) => /\/im\/chain\/single/.test(src)],
      ];
      const errors = [];
      const hits = {};
      for (const [tier, predicate] of tiers) {
        let count = 0;
        for (const [id, src] of entries) {
          if (!predicate(src)) continue;
          count += 1;
          try {
            const mod = req(id);
            const calls = Object.values(mod || {}).filter(
              (value) => typeof value === "function",
            );
            if (calls.length === 1) {
              hits[tier] = count;
              return { call: calls[0], tier, hits, errors };
            }
            if (errors.length < 3) {
              errors.push({
                tier,
                fnExportCount: calls.length,
                moduleSize: src.length,
              });
            }
          } catch (err) {
            if (errors.length < 3) errors.push({ tier, ...safeError(err) });
          }
        }
        hits[tier] = count;
      }
      return { call: null, tier: null, hits, errors };
    };
    let store = null;
    let historyCall = null;
    let selectedRuntimeKey = null;
    let selectedCallTier = null;
    const discoveryAttempts = [];
    const seenArrays = new Set();
    for (const key of chunkKeyNames) {
      const chunks = globalThis[key];
      if (seenArrays.has(chunks)) continue;
      seenArrays.add(chunks);
      const extracted = extractRequire(chunks);
      if (!extracted.req) {
        if (discoveryAttempts.length < 10) {
          discoveryAttempts.push({ key, requireError: extracted.error });
        }
        continue;
      }
      const foundStore = findStore(extracted.req);
      const foundCall = findHistoryCall(extracted.req);
      if (discoveryAttempts.length < 10) {
        discoveryAttempts.push({
          key,
          moduleCount: Object.keys(extracted.req.m).length,
          storeHits: foundStore.moduleHits,
          storeCandidates: foundStore.candidateCount,
          storeErrors: foundStore.errors,
          callTier: foundCall.tier,
          callHits: foundCall.hits,
          callErrors: foundCall.errors,
        });
      }
      if (foundStore.store && foundCall.call) {
        store = foundStore.store;
        historyCall = foundCall.call;
        selectedRuntimeKey = key;
        selectedCallTier = foundCall.tier;
        break;
      }
    }
    if (!store || !historyCall) {
      return unavailable(undefined, {
        stage: "runtime_discovery",
        chunkKeys: chunkKeyNames.slice(0, 20),
        attempts: discoveryAttempts,
      });
    }
    const currentAccount = () => store.getState().userInfo?.user_id_str;
    if (currentAccount() !== input.expectedAccountId) {
      return unavailable("accountMismatch", {
        stage: "account_check_before",
        hasCurrentAccount: Boolean(currentAccount()),
        runtimeKey: selectedRuntimeKey,
      });
    }
    let result;
    try {
      result = await historyCall({
        conversation_id: input.conversationId,
        anchor_index:
          input.cursor === null ? Number.MAX_SAFE_INTEGER : Number(input.cursor),
        conversation_type: 3,
        direction: 1,
        limit: 20,
        ext: {},
        filter: { index_list: [] },
      });
    } catch (err) {
      return unavailable(undefined, {
        stage: "sdk_call_error",
        runtimeKey: selectedRuntimeKey,
        callTier: selectedCallTier,
        cursor: input.cursor,
        ...safeError(err),
      });
    }
    if (currentAccount() !== input.expectedAccountId) {
      return unavailable("accountMismatch", {
        stage: "account_check_after",
        hasCurrentAccount: Boolean(currentAccount()),
        runtimeKey: selectedRuntimeKey,
      });
    }
    if (
      result?.code !== 0 ||
      !Array.isArray(result.data?.messages) ||
      typeof result.data.has_more !== "boolean"
    ) {
      return unavailable(undefined, {
        stage: "sdk_bad_response",
        runtimeKey: selectedRuntimeKey,
        callTier: selectedCallTier,
        cursor: input.cursor,
        sdkCode: result?.code,
        sdkMessage: safeText(
          result?.message ?? result?.msg ?? result?.error?.message,
          300,
        ),
        hasData: Boolean(result?.data),
        messagesIsArray: Array.isArray(result?.data?.messages),
        hasMoreType: typeof result?.data?.has_more,
        rawCount: Array.isArray(result?.data?.messages)
          ? result.data.messages.length
          : null,
      });
    }
    const data = result.data;
    let preserved = true;
    let skippedForeign = 0;
    let skippedRole = 0;
    let skippedEmpty = 0;
    let jsonParseErrors = 0;
    let totalTextBytes = 0;
    const skippedShapes = [];
    const encoder = new TextEncoder();
    const messages = [];
    const badIndexRow = data.messages.find(
      (row) => !row || !/^\d{1,20}$/.test(String(row.index_in_conv)),
    );
    if (badIndexRow !== undefined) {
      return unavailable(undefined, {
        stage: "invalid_index_in_conv",
        runtimeKey: selectedRuntimeKey,
        callTier: selectedCallTier,
        cursor: input.cursor,
        rawCount: data.messages.length,
        badIndexSample: safeText(badIndexRow?.index_in_conv, 40),
      });
    }
    const rows = [...data.messages].sort((a, b) => {
      const x = BigInt(a.index_in_conv),
        y = BigInt(b.index_in_conv);
      return x < y ? -1 : x > y ? 1 : 0;
    });
    for (const row of rows) {
      if (String(row.conversation_id) !== input.conversationId) {
        preserved = false;
        skippedForeign += 1;
        continue;
      }
      if (![1, 2].includes(row.user_type)) {
        skippedRole += 1;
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
          jsonParseErrors += 1;
        }
      }
      const text = texts.join("\n");
      if (text || images) {
        totalTextBytes += encoder.encode(text).length;
        messages.push({
          role: row.user_type === 1 ? "user" : "assistant",
          text,
          images,
        });
      } else {
        skippedEmpty += 1;
        if (skippedShapes.length < 10) {
          const blockKeys = Array.isArray(row.content_block)
            ? [
                ...new Set(
                  row.content_block.flatMap((block) =>
                    block?.content && typeof block.content === "object"
                      ? Object.keys(block.content)
                      : [],
                  ),
                ),
              ].slice(0, 8)
            : [];
          const attachmentTypes = Array.isArray(row.content_block)
            ? [
                ...new Set(
                  row.content_block.flatMap((block) =>
                    Array.isArray(block?.content?.attachment_block?.attachments)
                      ? block.content.attachment_block.attachments.map((a) =>
                          safeText(a?.type, 40),
                        )
                      : [],
                  ),
                ),
              ]
                .filter(Boolean)
                .slice(0, 8)
            : [];
          skippedShapes.push({
            userType: row.user_type,
            contentType: row.content_type ?? null,
            hasContent: Boolean(
              typeof row.content === "string" && row.content.trim(),
            ),
            blockCount: Array.isArray(row.content_block)
              ? row.content_block.length
              : 0,
            blockKeys,
            attachmentTypes,
          });
        }
      }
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
    ) {
      return unavailable(undefined, {
        stage: "invalid_next_cursor",
        runtimeKey: selectedRuntimeKey,
        callTier: selectedCallTier,
        cursor: input.cursor,
        next: safeText(next, 40),
        nextIndex: safeText(data.next_index, 40),
        fallback: safeText(fallback, 40),
        hasMore: data.has_more,
        rawCount: data.messages.length,
        emittedCount: messages.length,
      });
    }
    if (currentAccount() !== input.expectedAccountId) {
      return unavailable("accountMismatch", {
        stage: "account_check_final",
        hasCurrentAccount: Boolean(currentAccount()),
        runtimeKey: selectedRuntimeKey,
      });
    }
    return {
      outcome: "ok",
      messages,
      next,
      complete: !data.has_more && preserved,
      preserved,
      diagnostics: {
        runtimeKey: selectedRuntimeKey,
        callTier: selectedCallTier,
        sdkCode: result.code,
        rawCount: data.messages.length,
        emittedCount: messages.length,
        skippedForeign,
        skippedRole,
        skippedEmpty,
        ...(skippedShapes.length ? { skippedShapes } : {}),
        jsonParseErrors,
        hasMore: data.has_more,
        nextIndex: safeText(data.next_index, 40),
        fallback: safeText(fallback, 40),
        next,
        preserved,
        complete: !data.has_more && preserved,
        totalTextBytes,
      },
    };
  } catch (err) {
    return unavailable(undefined, {
      stage: "exception",
      ...safeError(err),
    });
  }
}
