async function workbuddyHistory(input) {
  const unavailable = { outcome: "unavailable" };
  try {
    if (
      !input ||
      !["workbuddy", "workbuddy-ai"].includes(input.edition) ||
      !["probe", "archive", "restore", "delete"].includes(input.operation) ||
      typeof input.id !== "string" ||
      !/^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$/.test(input.id) ||
      typeof input.owner !== "string" ||
      !input.owner ||
      !Number.isSafeInteger(input.created) ||
      input.created <= 0 ||
      typeof globalThis.__wbInvoke !== "function"
    )
      return unavailable;
    const normalize = (value) =>
      typeof value === "string"
        ? value.replaceAll("\\", "/").replace(/\/+$/, "")
        : "";
    const profilePath = (value) =>
      normalize(value).replace(/^\/\/\?\/(?=[A-Za-z]:\/)/, "");
    const nativeRoot = profilePath(globalThis.workbuddyDesktop?.configDir);
    const expectedRoot = profilePath(input.root);
    const windows = /^[A-Za-z]:\//.test(expectedRoot);
    if (
      !nativeRoot ||
      !expectedRoot ||
      (windows
        ? nativeRoot.toLowerCase() !== expectedRoot.toLowerCase()
        : nativeRoot !== expectedRoot)
    )
      return unavailable;
    const invoke = (method, ...args) =>
      globalThis.__wbInvoke(`wb:${method}`, undefined, ...args);
    const valid = (value) =>
      !(
        value &&
        typeof value === "object" &&
        (value.__wbError ||
          value.errorCode ||
          value.error ||
          value.status === "cancelled" ||
          value.status === "failed")
      );
    const accountMatches = async () => {
      const value = await invoke("account:profile");
      return valid(value) && value?.uid === input.owner;
    };
    if (!(await accountMatches())) return unavailable;
    const read = async () => {
      const rows = await invoke("conversations:listByIds", [input.id], {
        transport: "local",
        readOnly: true,
      });
      if (!Array.isArray(rows) || rows.length > 1)
        throw Error("Unsupported native response");
      if (!rows.length) return null;
      const row = rows[0];
      const created =
        typeof row?.createdAt === "number"
          ? row.createdAt
          : Date.parse(row?.createdAt);
      if (
        row?.id !== input.id ||
        created !== input.created ||
        normalize(row.space?.cwd) !== normalize(input.cwd) ||
        row.transport !== "local" ||
        !["active", "completed", "archived"].includes(row.lifecycle) ||
        typeof row.state !== "string"
      )
        throw Error("Native identity changed");
      return row;
    };
    const before = await read();
    if (!before)
      return input.operation === "delete" &&
        input.allowMissing === true &&
        (await accountMatches())
        ? { outcome: "ok", deleted: true }
        : unavailable;
    if (
      ["working", "running", "planning", "in_progress", "pending"].includes(
        before.state,
      )
    )
      return { outcome: "active" };
    if (input.operation === "probe") return { outcome: "ok" };
    if (!(await accountMatches())) return unavailable;
    const method = {
      archive: "archive",
      restore: "unarchive",
      delete: "delete",
    }[input.operation];
    const result = await invoke(`conversations:${method}`, input.id, "local");
    if (
      !valid(result) ||
      (result !== undefined &&
        result !== null &&
        (typeof result !== "object" || Array.isArray(result))) ||
      !(await accountMatches())
    )
      return unavailable;
    const after = await read();
    if (input.operation === "delete")
      return !after ? { outcome: "ok", deleted: true } : unavailable;
    const archived = input.operation === "archive";
    return after && (after.lifecycle === "archived") === archived
      ? { outcome: "ok" }
      : unavailable;
  } catch {
    return unavailable;
  }
}
