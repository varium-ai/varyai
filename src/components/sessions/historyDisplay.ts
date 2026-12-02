export const agentNames = { codex: "Codex", claude: "Claude Code" };
export const basename = (path: string) =>
  path.split(/[\\/]/).filter(Boolean).at(-1) || path;
export function historyError(error: unknown) {
  const key = String(error);
  return /^sessionHistory\.[a-zA-Z]+$/.test(key)
    ? key
    : "sessionHistory.readFailed";
}
