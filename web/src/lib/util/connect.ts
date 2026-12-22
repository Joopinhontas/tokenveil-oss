/** The coding agents that a script of this server can connect. */
export type Agent = "claude-code" | "codex";

export const isWindows = /Windows/.test(navigator.userAgent);

/** A key must not travel in clear, except on the machine of the server itself. */
export function isProtected(at: { protocol: string; hostname: string }): boolean {
  return at.protocol === "https:" || ["localhost", "127.0.0.1", "[::1]"].includes(at.hostname);
}

export function connectCommand(
  action: "connect" | "disconnect",
  client: Agent,
  system: "unix" | "windows",
  origin = location.origin,
): { script: string; command: string } {
  const script = `${origin}/${action}/${client}.${system === "windows" ? "ps1" : "sh"}`;
  return { script, command: system === "windows" ? `irm ${script} | iex` : `curl -fsSL ${script} | sh` };
}
