import type { AgentKind } from "./bridge";

/** Every kind, in menu order, with the name people know it by, who makes it and the plan it needs. */
export const AGENT_KINDS: { id: AgentKind; name: string; maker: string }[] = [
  { id: "claude", name: "Claude Code", maker: "Anthropic, Claude plan" },
  { id: "codex", name: "Codex", maker: "OpenAI, limited on ChatGPT’s free plan" },
  { id: "antigravity", name: "Antigravity", maker: "Google, free plan" },
  { id: "gemini", name: "Gemini CLI", maker: "Google, paid key only" },  // personal accounts were cut off in June 2026
  { id: "opencode", name: "OpenCode", maker: "Open source" },
  { id: "cursor", name: "Grok Build", maker: "SpaceX, formerly Cursor" },
];
export const kindName = (k: AgentKind) => AGENT_KINDS.find((x) => x.id === k)?.name ?? k;
/** Antigravity isn't in the container recipe (runtime/crates/assieme-brain/assets/container/Dockerfile). */
export const canContain = (k: AgentKind) => k !== "antigravity";
/** Kinds whose sign-in is a file a container can read; Claude Code and Grok Build keep theirs in the Mac's Keychain. */
export const canShareSignin = (k: AgentKind) => ["codex", "gemini", "opencode"].includes(k);
/** Kinds that continue their conversation after a restart (`resumes` in launch.rs), and whose own auto mode decides
 *  what no permission rule names. The others start a new conversation, and ask the person. */
export const isFullKind = (k: string) => k === "claude" || k === "codex";
/** Which kinds are installed, from a snapshot's clis (null until the service has said). */
export const installedOf = (clis: Record<string, boolean> | null | undefined) =>
  clis ? Object.fromEntries(AGENT_KINDS.map((k) => [k.id, !!clis[k.id]])) as Record<AgentKind, boolean> : null;
