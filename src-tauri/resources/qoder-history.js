async function qoderHistory(input) {
  const unavailable = { outcome: "unavailable" };
  let connectionId;
  const q = globalThis.qoderDesktop;
  try {
    if (!q || !["probe", "delete"].includes(input.operation))
      return unavailable;
    const normalize = (value) =>
      typeof value === "string"
        ? value.replaceAll("\\", "/").replace(/\/$/, "")
        : null;
    const startup = await q.getStartupState();
    const profile = await q.getDataDirectory();
    if (
      startup?.productId !== "qoder-cn" ||
      startup.cliConfigDirectoryName !== ".qoder-cn" ||
      normalize(profile?.directory) !== normalize(input.dataDir)
    )
      return unavailable;
    connectionId = `varyai-history-${crypto.randomUUID()}`;
    const invoke = async (method, value) =>
      q.applicationInvoke({
        connectionId,
        requestId: crypto.randomUUID(),
        method,
        input: value,
      });
    const described = await invoke("system.describe", {});
    const info = described?.value;
    if (
      described?.ok !== true ||
      info?.productId !== "qoder-cn" ||
      typeof info.endpointId !== "string" ||
      !Array.isArray(info.domains) ||
      !info.domains.some(
        (d) =>
          d.domain === "chatSessions" &&
          d.capabilities?.includes("chatSessions.delete.v1"),
      )
    )
      return unavailable;
    const session = {
      authorityEndpointId: info.endpointId,
      sessionId: input.id,
    };
    const read = () => invoke("chatSessions.readSummary", { session });
    const before = await read();
    if (before?.ok === false && before.error?.code === "CHAT_SESSION_NOT_FOUND")
      return input.allowMissing && input.operation === "delete"
        ? { outcome: "ok" }
        : unavailable;
    const row = before?.value;
    if (
      before?.ok !== true ||
      row?.session?.sessionId !== input.id ||
      row.session.authorityEndpointId !== info.endpointId ||
      normalize(row.workingDirectory) !== normalize(input.cwd) ||
      row.executionKind !== "local"
    )
      return unavailable;
    if (
      !["cold", "idle", "ready"].includes(row.state) ||
      ["running", "pending", "in_progress"].includes(row.latestTurnStatus)
    )
      return { outcome: "active" };
    if (input.operation === "probe") return { outcome: "ok" };
    const result = await invoke("chatSessions.delete", { session });
    if (
      result?.ok !== true ||
      result.value?.state !== "deleted" ||
      result.value.session?.sessionId !== input.id ||
      result.value.session.authorityEndpointId !== info.endpointId
    )
      return unavailable;
    const after = await read();
    return after?.ok === false && after.error?.code === "CHAT_SESSION_NOT_FOUND"
      ? { outcome: "ok" }
      : unavailable;
  } catch {
    return unavailable;
  } finally {
    if (connectionId) {
      try {
        await q.applicationCloseConnection({ connectionId });
      } catch {}
    }
  }
}
