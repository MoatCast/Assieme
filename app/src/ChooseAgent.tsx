import { useEffect, useState } from "react";
import { setupCommands, type AgentKind, type SetupCommands } from "./bridge";
import { CONFIRM } from "./InstallFlow";
import { AGENT_KINDS } from "./kinds";
import { Key, Sheet, TextAction } from "./ui";
import { errorText } from "./format";

/** Who makes each agent and what it needs, from Paper 2a (the line at the right of each row). */
const PLAN: Record<AgentKind, string> = {
  claude: "Anthropic: paid Claude plan, recommended",
  codex: "OpenAI: ChatGPT plan, limited on the free plan",
  gemini: "Google: paid key only",
  antigravity: "Google: free plan available",
  opencode: "Open source: you supply the API keys",
  cursor: "SpaceX: limited on the free plan",
};
const FIRST: AgentKind[] = ["claude", "codex"];
const OTHERS: AgentKind[] = ["gemini", "antigravity", "opencode", "cursor"];

/** Paper 2a "Choose a coding agent": a 560 sheet. Claude Code and Codex are shown; the other four fold into one row.
 *  Choosing a row opens it as a card with how it installs, and nothing installs until the person presses Install. */
export default function ChooseAgent({ initial = "claude", signin, onSignIn, onInstall, onClose }: {
  initial?: AgentKind;
  /** Installed already: only its sign-in is missing. */
  signin?: (agent: AgentKind) => boolean;
  onSignIn?: (agent: AgentKind) => void;
  onInstall: (agent: AgentKind) => void;
  onClose: () => void;
}) {
  const [picked, setPicked] = useState<AgentKind>(initial);
  const [more, setMore] = useState(OTHERS.includes(initial));
  const [commands, setCommands] = useState<SetupCommands | null>(null);
  const [error, setError] = useState("");
  useEffect(() => { setupCommands().then(setCommands, (e) => setError(errorText(e))); }, []);
  const name = (k: AgentKind) => AGENT_KINDS.find((a) => a.id === k)!.name;
  const c = CONFIRM[picked];
  const item = (k: AgentKind) => {
    const open = k === picked;
    const pick = (
      <button type="button" className="choose-pick" aria-expanded={open} onClick={() => setPicked(k)}>
        <b>{name(k)}</b><span>{PLAN[k]}</span>
      </button>
    );
    return (
      <div key={k} className={`choose-item${open ? " open" : ""}`}>
        {open ? (
          <div className="choose-card">
            {pick}
            {signin?.(k) ? <>
              <p>{name(k)} is installed. It needs its sign-in.</p>
              <div className="where"><Key kind="primary" onClick={() => onSignIn?.(k)}>Sign in to {name(k)}</Key></div>
            </> : <>
              <p>{c.body}</p>
              <div className="command">
                <small>The exact command, if you want to check it</small>
                <pre>{commands?.[k]?.install ?? "…"}</pre>
              </div>
              {error && <p className="ready-error" role="alert">{error}</p>}
              <div className="where"><Key kind="primary" disabled={!commands} onClick={() => onInstall(k)}>Install {name(k)}</Key></div>
            </>}
          </div>
        ) : pick}
      </div>
    );
  };
  return (
    <Sheet size="md" title="Which coding agent should your team use?" close onClose={onClose}
      actions={<TextAction align="end" onClick={onClose}>Not now</TextAction>}>
      <div className="setup-sheet-content">
        <p>Assieme runs it for you. Choosing one shows how it installs; it installs only when you say so. New to coding agents: Claude Code works with a paid Claude plan, and Codex works with a free ChatGPT account, with limits.</p>
        <div className="choose-list">
          {FIRST.map(item)}
          <div className="choose-item">
            <button type="button" className="choose-pick" aria-expanded={more} onClick={() => setMore((m) => !m)}>
              <b>Other coding agents ({OTHERS.length}){more ? "" : " ›"}</b><span>{OTHERS.map(name).join(", ")}</span>
            </button>
          </div>
          {more && OTHERS.map(item)}
        </div>
      </div>
    </Sheet>
  );
}
