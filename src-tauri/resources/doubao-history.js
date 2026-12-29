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
    const imageAttachmentKeys = [];
    const imageSrcShapes = [];
    const imageFieldShapes = [];
    const imageExtraInnerShapes = [];
    const genImageShapes = [];
    const richMediaLayoutShapes = [];
    const otherBlockKeys = [];
    const KNOWN_BLOCK_KEYS = new Set([
      "text_block",
      "markdown_block",
      "attachment_block",
      "code_block",
      "svg_block",
      "thinking_block",
      "generic_tool_block",
    ]);
    let richMediaCards = 0;
    let resolvedImages = 0;
    let failedImages = 0;
    const imageFailureReasons = {};
    const countFailure = (reason) => {
      failedImages += 1;
      imageFailureReasons[reason] = (imageFailureReasons[reason] || 0) + 1;
    };
    const RICH_MEDIA_CARD_RE = /<RichMediaCard>([\s\S]*?)<\/RichMediaCard>/gi;
    const extractRichMediaCard = (rawText) => {
      const refs = [];
      let matched = false;
      const cleaned = rawText.replace(RICH_MEDIA_CARD_RE, (full, payload) => {
        const parsed = safeParseObject(payload);
        if (!parsed || !Array.isArray(parsed.refs)) return full;
        const urls = parsed.refs
          .filter((item) => typeof item === "string" && item.trim())
          .map((item) => item.trim());
        if (!urls.length) return full;
        matched = true;
        richMediaCards += 1;
        refs.push(...urls);
        return "";
      });
      return {
        text: matched ? cleaned.replace(/\n{3,}/g, "\n\n").trim() : rawText,
        refs,
      };
    };
    const isImageAttachment = (value) =>
      value?.type === "image" || value?.type === 8 || value?.type === "8";
    // The desktop client stores older repository-linked user prompts as
    // Composite (10), SamanthaText (2001), or CodeAssistantInput (2070).
    const legacyUserTextTypes = new Set([10, 2001, 2070]);
    const repositoryLink = (candidate) => {
      const metadata = safeParseObject(candidate?.extra) ?? candidate;
      if (!(typeof metadata?.repo_id === "string" && metadata.repo_id) &&
          !Number.isSafeInteger(metadata?.repo_id) &&
          !(typeof metadata?.repo_name === "string" && metadata.repo_name)) return null;
      if (typeof candidate?.url !== "string" || candidate.url.length > 1024) return null;
      const url = /^https:\/\/github\.com\/([a-z\d-]{1,39})\/([a-z\d_.-]{1,100})\/?$/i.exec(candidate.url);
      if (!url || [".", ".."].includes(url[2])) return null;
      const name = url[1] + "/" + url[2];
      const branch = typeof metadata.ref === "string" && /^[a-z\d_./-]{1,96}$/i.test(metadata.ref)
        ? " · " + metadata.ref
        : "";
      return { key: name.toLowerCase(), text: "[" + name + "](https://github.com/" + name + ")" + branch };
    };
    const safeRasterDataUrl = (url) =>
      typeof url === "string" &&
      /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/=]+$/.test(url);
    const sniffRasterMime = (bytes) => {
      if (
        bytes.length >= 8 &&
        bytes[0] === 0x89 &&
        bytes[1] === 0x50 &&
        bytes[2] === 0x4e &&
        bytes[3] === 0x47 &&
        bytes[4] === 0x0d &&
        bytes[5] === 0x0a &&
        bytes[6] === 0x1a &&
        bytes[7] === 0x0a
      ) {
        return "image/png";
      }
      if (
        bytes.length >= 3 &&
        bytes[0] === 0xff &&
        bytes[1] === 0xd8 &&
        bytes[2] === 0xff
      ) {
        return "image/jpeg";
      }
      if (
        bytes.length >= 6 &&
        bytes[0] === 0x47 &&
        bytes[1] === 0x49 &&
        bytes[2] === 0x46 &&
        bytes[3] === 0x38 &&
        (bytes[4] === 0x37 || bytes[4] === 0x39) &&
        bytes[5] === 0x61
      ) {
        return "image/gif";
      }
      if (
        bytes.length >= 12 &&
        bytes[0] === 0x52 &&
        bytes[1] === 0x49 &&
        bytes[2] === 0x46 &&
        bytes[3] === 0x46 &&
        bytes[8] === 0x57 &&
        bytes[9] === 0x45 &&
        bytes[10] === 0x42 &&
        bytes[11] === 0x50
      ) {
        return "image/webp";
      }
      return null;
    };
    const bytesToBase64 = (bytes) => {
      if (typeof btoa !== "function") return null;
      let binary = "";
      const step = 0x8000;
      for (let i = 0; i < bytes.length; i += step) {
        binary += String.fromCharCode(...bytes.subarray(i, i + step));
      }
      return btoa(binary);
    };
    const describeSrcShape = (value) => {
      if (value == null) return "null";
      if (typeof value === "string") {
        if (!value.trim()) return "string:empty";
        if (value.startsWith("data:image/")) return "string:data-image";
        if (value.startsWith("https://")) return "string:https";
        if (value.startsWith("http://")) return "string:http";
        if (value.startsWith("blob:")) return "string:blob";
        if (value.startsWith("/")) return "string:path";
        return "string:other";
      }
      if (typeof value === "object") {
        const keys = Object.keys(value)
          .slice(0, 8)
          .map((k) => safeText(k, 40))
          .filter(Boolean);
        return `object:${keys.join(",")}`;
      }
      return typeof value;
    };
    const safeParseObject = (value) => {
      if (value && typeof value === "object") return value;
      if (typeof value === "string" && value.trim().startsWith("{")) {
        try {
          const parsed = JSON.parse(value);
          return parsed && typeof parsed === "object" ? parsed : null;
        } catch {
          return null;
        }
      }
      return null;
    };
    const describeNestedShape = (value) => {
      if (value == null) return "null";
      if (typeof value === "string") {
        const trimmed = value.trim();
        if (!trimmed) return "string:empty";
        if (trimmed.startsWith("{")) {
          const parsed = safeParseObject(trimmed);
          if (parsed) return `json-object:${Object.keys(parsed).slice(0, 10).map((k) => safeText(k, 32)).filter(Boolean).join(",")}`;
        }
        return describeSrcShape(trimmed);
      }
      if (typeof value === "object") {
        const keys = Object.keys(value)
          .slice(0, 10)
          .map((k) => safeText(k, 32))
          .filter(Boolean);
        return `object:${keys.join(",")}`;
      }
      return typeof value;
    };
    const IMAGE_KEY_RE =
      /(url|uri|src|image|thumb|preview|origin|main|cover|poster)/i;
    const findNestedImageUrl = (node, depth = 0) => {
      if (!node || depth > 3) return null;
      if (typeof node === "string") {
        const trimmed = node.trim();
        if (
          trimmed.startsWith("data:image/") ||
          trimmed.startsWith("https://")
        ) {
          return trimmed;
        }
        const parsed = safeParseObject(trimmed);
        return parsed ? findNestedImageUrl(parsed, depth + 1) : null;
      }
      if (typeof node !== "object") return null;
      const entries = Object.entries(node);
      for (const [key, val] of entries) {
        if (!IMAGE_KEY_RE.test(key)) continue;
        if (typeof val === "string") {
          const trimmed = val.trim();
          if (
            trimmed.startsWith("data:image/") ||
            trimmed.startsWith("https://")
          ) {
            return trimmed;
          }
        }
      }
      for (const [key, val] of entries) {
        if (typeof val === "object" && val !== null) {
          const found = findNestedImageUrl(val, depth + 1);
          if (found) return found;
        } else if (
          typeof val === "string" &&
          val.trim().startsWith("{") &&
          IMAGE_KEY_RE.test(key)
        ) {
          const found = findNestedImageUrl(val, depth + 1);
          if (found) return found;
        }
      }
      return null;
    };
    const describeMediaShape = (node, depth = 0) => {
      if (node == null) return "null";
      if (Array.isArray(node)) {
        return node.length
          ? `array(${node.length})[${describeMediaShape(node[0], depth + 1)}]`
          : "array(0)";
      }
      if (typeof node === "string") {
        const trimmed = node.trim();
        if (
          depth < 3 &&
          (trimmed.startsWith("{") || trimmed.startsWith("["))
        ) {
          try {
            return `json(${describeMediaShape(JSON.parse(trimmed), depth + 1)})`;
          } catch {
            return "string:invalid-json";
          }
        }
        return describeSrcShape(trimmed);
      }
      if (typeof node === "object") {
        if (depth >= 3) return "object(...)";
        const body = Object.entries(node)
          .slice(0, 10)
          .map(
            ([k, v]) =>
              `${safeText(k, 32)}:${describeMediaShape(v, depth + 1)}`,
          )
          .join(",");
        return `{${body}}`;
      }
      return typeof node;
    };
    const PREFERRED_MEDIA_KEYS = [
      "image_ori",
      "image_raw",
      "origin_url",
      "ori_url",
      "main_url",
      "image_url",
      "url",
      "uri",
      "src",
      "preview_url",
      "image_thumb",
      "thumb_url",
    ];
    const MEDIA_ARRAY_KEYS = [
      "creations",
      "images",
      "image_list",
      "items",
      "refs",
      "cards",
      "media_list",
      "list",
      "assets",
      "data",
    ];
    const pickImageUrl = (node, depth = 0) => {
      if (!node || depth > 4) return null;
      if (typeof node === "string") {
        const trimmed = node.trim();
        if (
          trimmed.startsWith("data:image/") ||
          trimmed.startsWith("https://")
        ) {
          return trimmed;
        }
        const parsed = safeParseObject(trimmed);
        return parsed ? pickImageUrl(parsed, depth + 1) : null;
      }
      if (Array.isArray(node)) {
        for (const item of node) {
          const found = pickImageUrl(item, depth + 1);
          if (found) return found;
        }
        return null;
      }
      if (typeof node !== "object") return null;
      for (const key of PREFERRED_MEDIA_KEYS) {
        if (key in node) {
          const found = pickImageUrl(node[key], depth + 1);
          if (found) return found;
        }
      }
      return findNestedImageUrl(node, depth);
    };
    const extractMediaBlockUrls = (rawNode, out = [], seen = new Set(), depth = 0) => {
      if (!rawNode || depth > 4 || out.length >= 8) return out;
      let node = rawNode;
      if (typeof node === "string") {
        const trimmed = node.trim();
        if (trimmed.startsWith("{") || trimmed.startsWith("[")) {
          try {
            node = JSON.parse(trimmed);
          } catch {
            return out;
          }
        } else {
          if (
            (trimmed.startsWith("data:image/") ||
              trimmed.startsWith("https://")) &&
            !seen.has(trimmed)
          ) {
            seen.add(trimmed);
            out.push(trimmed);
          }
          return out;
        }
      }
      if (Array.isArray(node)) {
        for (const item of node) {
          if (out.length >= 8) break;
          const url = pickImageUrl(item, depth + 1);
          if (url && !seen.has(url)) {
            seen.add(url);
            out.push(url);
          }
        }
        return out;
      }
      if (typeof node !== "object") return out;
      let foundContainer = false;
      for (const key of MEDIA_ARRAY_KEYS) {
        if (!(key in node)) continue;
        const val = node[key];
        if (
          Array.isArray(val) ||
          (typeof val === "string" && val.trim().startsWith("["))
        ) {
          foundContainer = true;
          extractMediaBlockUrls(val, out, seen, depth + 1);
        }
      }
      if (!foundContainer) {
        const single = pickImageUrl(node, depth);
        if (single && !seen.has(single)) {
          seen.add(single);
          out.push(single);
        }
      }
      return out;
    };
    const inlineSvg = (value) => typeof value === "string" &&
      value.startsWith("data:image/svg+xml;base64,");
    const imageSources = (attachment) => {
      const candidates = [
        attachment?.src,
        attachment?.src?.url,
        attachment?.src?.src,
        attachment?.src?.main_url,
        attachment?.src?.origin_url,
        attachment?.src?.preview_url,
        attachment?.src?.thumb_url,
        attachment?.local_item?.src,
        attachment?.local_item?.url,
        attachment?.image?.url,
        attachment?.url,
      ];
      // Desktop can keep an opaque upload ID or an expired URL alongside a
      // usable thumbnail. Only try distinct image representations of this item.
      candidates.push(
        attachment?.image_url,
        attachment?.preview_url,
        attachment?.thumb_url,
        findNestedImageUrl(attachment?.local_item),
        findNestedImageUrl(attachment?.extra),
        findNestedImageUrl(attachment?.extra?.extra),
        findNestedImageUrl(attachment?.src),
      );
      const sources = candidates
        .filter((v) => typeof v === "string")
        .map((v) => v.trim())
        .filter((v) => safeRasterDataUrl(v) || inlineSvg(v) || v.startsWith("https://"));
      // Prefer an embedded preview over a potentially expired signed URL.
      return [...new Set(sources)].sort((a, b) =>
        Number(a.startsWith("https://")) - Number(b.startsWith("https://")));

    };
    const resolveImage = async (source, assistant) => {
      if (!source) {
        countFailure("missing_src");
        return null;
      }
      // SVG data is sanitized by the Rust projector before reaching the UI.
      if (safeRasterDataUrl(source) || (assistant && inlineSvg(source))) {
        resolvedImages += 1;
        return source;
      }
      if (!source.startsWith("https://")) {
        countFailure("unsupported_scheme");
        return null;
      }
      if (typeof fetch !== "function") {
        countFailure("no_fetch");
        return null;
      }
      let timer;
      try {
        const controller =
          typeof AbortController === "function" ? new AbortController() : null;
        if (controller) {
          timer = setTimeout(() => controller.abort(), 5000);
        }
        const response = await fetch(source, {
          credentials: "omit",
          ...(controller ? { signal: controller.signal } : {}),
        });
        if (!response?.ok) {
          countFailure(`http_${response?.status ?? "err"}`);
          return null;
        }
        const buffer = await response.arrayBuffer();
        const bytes = new Uint8Array(buffer);
        if (bytes.length === 0) {
          countFailure("image_size");
          return null;
        }
        const mime = sniffRasterMime(bytes);
        if (!mime) {
          countFailure("non_raster");
          return null;
        }
        const base64 = bytesToBase64(bytes);
        if (!base64) {
          countFailure("no_btoa");
          return null;
        }
        const dataUrl = `data:${mime};base64,${base64}`;
        resolvedImages += 1;
        return dataUrl;
      } catch (err) {
        countFailure(err?.name === "AbortError" ? "timeout" : "fetch_error");
        return null;
      } finally {
        if (timer !== undefined) clearTimeout(timer);
      }
    };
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
    let previousSend;
    for (const row of rows) {
      const send = row?.ext?.reply_unique_key;
      const sameSend = row?.user_type === 1 && previousSend === send &&
        typeof send === "string" && send.length > 0 && send.length <= 128;
      previousSend = undefined;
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
      const steps = [];
      const imageUrls = [];
      const localImagePaths = [];
      const repositories = new Map();
      const addRepository = (value) => {
        const repository = repositoryLink(value);
        if (repository && !repositories.has(repository.key) && repositories.size < 8) {
          repositories.set(repository.key, repository.text);
        }
      };
      const completedSvgs = new Set();
      let images = 0;
      let richMediaCardImages = 0;
      let genBlockImages = 0;
      let hasSvg = false;
      const layoutFallbackBlocks = [];
      if (Array.isArray(row.content_block) && row.content_block.length) {
        const thinkingParents = new Set(row.content_block.filter(b => b?.content?.thinking_block && b.block_id).map(b => b.block_id));
        const lastText = row.content_block.findLastIndex((block) =>
          [block?.content?.text_block, block?.content?.markdown_block].some(
            (part) => typeof part?.text === "string" && part.text.trim(),
          ),
        );
        for (const [index, block] of row.content_block.entries()) {
          if (block?.content && typeof block.content === "object") {
            for (const key of Object.keys(block.content)) {
              if (KNOWN_BLOCK_KEYS.has(key) || otherBlockKeys.length >= 12) {
                continue;
              }
              const safeKey = safeText(key, 40);
              if (safeKey && !otherBlockKeys.includes(safeKey)) {
                otherBlockKeys.push(safeKey);
              }
            }
          }
          if (row.user_type === 2 && block?.content && steps.length < 2048) {
            const { thinking_block, generic_tool_block, file_operation_block, elapsed_block } = block.content;
            if (elapsed_block?.visible === true) {
              const seconds = Number(elapsed_block.end_time_s) - Number(elapsed_block.start_time_s);
              if (Number.isInteger(seconds) && seconds > 0 && seconds <= 86400) steps.push({kind:"elapsed",seconds});
            }
            const tool = generic_tool_block || file_operation_block;
            if (thinking_block || tool) {
              const progress = texts.join("\n");
              if (index <= lastText && progress && !hasSvg && !/!\[|<svg|data:image\//i.test(progress) &&
                  encoder.encode(progress).length <= 65536) {
                steps.push({ kind: "progress", text: progress });
                texts.length = 0;
              }
              if (thinking_block && !steps.some(step => step.kind === "elapsed")) steps.push({ kind: "thinking" });
              const file = file_operation_block?.file_name;
              if (file_operation_block?.operation_type === 1 && typeof file === "string" &&
                  file.length > 0 && file.length <= 180 && !/[\/\\:\x00-\x1f]/.test(file) &&
                  (block.is_finish === true || block.is_finish === "1")) {
                steps.push({kind:"fileRead",file,failed:tool.is_error === true || tool.status === "failed"});
              } else if (tool) {
                const raw = tool.name ?? tool.tool_name;
                const name = typeof raw === "string" && /^[A-Za-z0-9_.-]{1,100}$/.test(raw) ? raw : "";
                steps.push({ kind: "toolCall", name });
                if (block.is_finish === true || block.is_finish === "1") {
                  steps.push({ kind: "toolResult", name, failed: tool.is_error === true || tool.status === "failed" });
                }
              }
            }
          }
          // Nested thought text belongs to the private reasoning container.
          if (row.user_type === 2 && thinkingParents.has(block?.parent_id) &&
              (block.content?.text_block || block.content?.markdown_block)) continue;
          for (const kind of ["text_block", "markdown_block"]) {
            const value = block?.content?.[kind]?.text;
            if (typeof value === "string" && value.trim()) {
              const card = extractRichMediaCard(value);
              if (card.text) texts.push(card.text);
              for (const ref of card.refs) {
                images += 1;
                richMediaCardImages += 1;
                const resolved = await resolveImage(ref, row.user_type === 2);
                if (resolved) imageUrls.push(resolved);
              }
            }
          }
          if (row.user_type === 2) {
            const operation = block?.content?.file_operation_block;
            if (
              (block.is_finish === true || block.is_finish === "1") &&
              operation?.file_type !== "shell" &&
              typeof operation?.path === "string" &&
              operation.path.length <= 4096 &&
              /\.svg$/i.test(operation.path) && completedSvgs.size < 8
            ) {
              completedSvgs.add(operation.path);
            }
            const code = block?.content?.code_block;
            const svg = block?.content?.svg_block?.svg ??
              (typeof code?.language === "string" && code.language.toLowerCase() === "svg" ? code.code ?? code.text : null);
            if (typeof svg === "string" &&
                /^<svg[\s>]/i.test(svg.trim()) && svg.trim().endsWith("</svg>")) {
              hasSvg = true;
              texts.push(svg.trim());
            }
          }
          if (block?.content?.gen_image_block) {
            const rawGen = block.content.gen_image_block;
            if (genImageShapes.length < 4) {
              const shape = describeMediaShape(rawGen);
              if (!genImageShapes.includes(shape)) genImageShapes.push(shape);
            }
            for (const url of extractMediaBlockUrls(rawGen)) {
              images += 1;
              genBlockImages += 1;
              const resolved = await resolveImage(url, row.user_type === 2);
              if (resolved) imageUrls.push(resolved);
            }
          }
          if (block?.content?.rich_media_layout_block) {
            const rawLayout = block.content.rich_media_layout_block;
            if (richMediaLayoutShapes.length < 4) {
              const shape = describeMediaShape(rawLayout);
              if (!richMediaLayoutShapes.includes(shape)) {
                richMediaLayoutShapes.push(shape);
              }
            }
            layoutFallbackBlocks.push(rawLayout);
          }
          const attachments = block?.content?.attachment_block?.attachments;
          if (Array.isArray(attachments)) {
            for (const value of attachments) {
              if (row.user_type === 1 && value?.type === "link") addRepository(value);
              if (!isImageAttachment(value)) continue;
              images += 1;
              if (
                imageAttachmentKeys.length < 5 &&
                value &&
                typeof value === "object"
              ) {
                const keys = Object.keys(value)
                  .slice(0, 12)
                  .map((k) => safeText(k, 40))
                  .filter(Boolean);
                const sig = keys.join(",");
                if (!imageAttachmentKeys.some((item) => item.join(",") === sig)) {
                  imageAttachmentKeys.push(keys);
                }
              }
              if (imageSrcShapes.length < 8) {
                const srcShape = describeSrcShape(value?.src);
                if (!imageSrcShapes.includes(srcShape)) {
                  imageSrcShapes.push(srcShape);
                }
              }
              if (imageFieldShapes.length < 5) {
                imageFieldShapes.push({
                  src: describeNestedShape(value?.src),
                  local_item: describeNestedShape(value?.local_item),
                  extra: describeNestedShape(value?.extra),
                  identifier: describeNestedShape(value?.identifier),
                });
              }
              if (imageExtraInnerShapes.length < 5) {
                const inner = describeNestedShape(value?.extra?.extra);
                if (!imageExtraInnerShapes.includes(inner)) {
                  imageExtraInnerShapes.push(inner);
                }
              }
              const sources = imageSources(value);
              const local = safeParseObject(value.local_item);
              let resolved = null;
              for (const source of sources.slice(0, 3)) {
                resolved = await resolveImage(source, row.user_type === 2);
                if (resolved) break;
              }
              if (resolved) {
                imageUrls.push(resolved);
              } else if (
                typeof local?.abs_path === "string" &&
                local.abs_path.trim()
              ) {
                localImagePaths.push(local.abs_path.trim());
                countFailure("local_path_pending");
              } else if (!sources.length) {
                countFailure("missing_src");
              }
            }
          }
        }
      }
      const legacyUser = row.user_type === 1 && legacyUserTextTypes.has(row.content_type);
      if (legacyUser) {
        const plain = safeParseObject(row.content);
        const parsed = safeParseObject(row.content_obj);
        const caption = [parsed?.text, plain?.text].find(
          (value) => typeof value === "string" && value.trim(),
        );
        if (!texts.length && caption) {
          texts.push(caption);
        }
        addRepository(parsed?.link_model);
        addRepository(plain?.link_model);
      }
      if (row.user_type === 1 && Array.isArray(row.attachments)) {
        for (const attachment of row.attachments.slice(0, 32)) {
          if (attachment?.type === "link") addRepository(attachment);
        }
      }
      if (
        !texts.length &&
        !steps.some((step) => step.kind === "progress") &&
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
            const card = extractRichMediaCard(content.text);
            if (card.text) texts.push(card.text);
            for (const ref of card.refs) {
              images += 1;
              const resolved = await resolveImage(ref, row.user_type === 2);
              if (resolved) imageUrls.push(resolved);
            }
          }
        } catch {
          jsonParseErrors += 1;
        }
      }
      if (
        !genBlockImages &&
        !richMediaCardImages &&
        layoutFallbackBlocks.length
      ) {
        const seenLayout = new Set();
        for (const rawLayout of layoutFallbackBlocks) {
          for (const url of extractMediaBlockUrls(rawLayout, [], seenLayout)) {
            images += 1;
            const resolved = await resolveImage(url, row.user_type === 2);
            if (resolved) imageUrls.push(resolved);
          }
        }
      }
      let text = texts.join(hasSvg ? "\n\n" : "\n");
      if (repositories.size) text = [...repositories.values(), text].filter(Boolean).join("\n\n");
      const showOutputs = !images && !hasSvg && completedSvgs.size === 1 &&
        layoutFallbackBlocks.some((layout) => Array.isArray(layout?.media) &&
          layout.media.some((item) => item?.image_item && typeof item.image_item === "object"));
      if (showOutputs) images += 1;
      if (text || images || steps.length) {
        totalTextBytes += encoder.encode(text).length;
        const previous = messages.at(-1);
        if (row.user_type === 1) previousSend = send;
        if (sameSend && previous?.role === "user" && previous.images > 0 &&
            !previous.text && text && !images) {
          previous.text = text;
          continue;
        }
        messages.push({
          role: row.user_type === 1 ? "user" : "assistant",
          text,
          images,
          ...(steps.length ? { steps } : {}),
          ...(imageUrls.length ? { imageUrls } : {}),
          ...(localImagePaths.length ? { localImagePaths } : {}),
          ...(showOutputs ? { svgOutputs: [...completedSvgs] } : {}),
        });
      } else {
        skippedEmpty += 1;
        preserved = false;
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
        ...(imageAttachmentKeys.length ? { imageAttachmentKeys } : {}),
        ...(imageSrcShapes.length ? { imageSrcShapes } : {}),
        ...(imageFieldShapes.length ? { imageFieldShapes } : {}),
        ...(imageExtraInnerShapes.length ? { imageExtraInnerShapes } : {}),
        ...(genImageShapes.length ? { genImageShapes } : {}),
        ...(richMediaLayoutShapes.length ? { richMediaLayoutShapes } : {}),
        ...(otherBlockKeys.length ? { otherBlockKeys } : {}),
        ...(richMediaCards ? { richMediaCards } : {}),
        ...(resolvedImages || failedImages
          ? {
              imageResolve: {
                resolved: resolvedImages,
                failed: failedImages,
                ...(Object.keys(imageFailureReasons).length
                  ? { reasons: imageFailureReasons }
                  : {}),
              },
            }
          : {}),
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
