import { useEffect, useId, useState } from "react";
import { openLink, setupCommands, type AgentKind, type SetupCommands } from "./bridge";
import { CONFIRM } from "./InstallFlow";
import { AGENT_KINDS } from "./kinds";
import { SetupSheetFrame, SheetHead } from "./SetupSheet";
import { Key, TextAction } from "./ui";
import { errorText } from "./format";

/** Who makes each agent and what it needs, from Paper 2a (the line at the right of each row). */
const PLAN: Record<AgentKind, string> = {
  claude: "Anthropic: paid Claude plan, recommended",
  codex: "OpenAI: ChatGPT plan, limited on the free plan",
  gemini: "Google: paid key only",
  antigravity: "Google: free plan available",
  opencode: "Open source: you supply the API keys",
  cursor: "Anysphere: Cursor plan",
};
const ORDER: AgentKind[] = ["claude", "codex", "gemini", "antigravity", "opencode", "cursor"];

/** Paper 2a "Choose a coding agent": a centred sheet; choosing a row shows how it installs, and nothing installs until
 *  the person presses Install. */
export default function ChooseAgent({ initial = "claude", onInstall, onClose }: {
  initial?: AgentKind;
  onInstall: (agent: AgentKind) => void;
  onClose: () => void;
}) {
  const [picked, setPicked] = useState<AgentKind>(initial);
  const [commands, setCommands] = useState<SetupCommands | null>(null);
  const [error, setError] = useState("");
  const id = useId();
  useEffect(() => { setupCommands().then(setCommands, (e) => setError(errorText(e))); }, []);
  const name = (k: AgentKind) => AGENT_KINDS.find((a) => a.id === k)!.name;
  const c = CONFIRM[picked];
  return (
    <SetupSheetFrame titleId={id} escape={onClose} deps={[picked, !!commands]}>
      <SheetHead id={id} title="Which coding agent should your team use?" onClose={onClose}
        subtitle="Assieme runs it for you. Choosing one shows how it installs; it installs only when you say so. New to coding agents: Claude Code works with a paid Claude plan, and Codex works with a free ChatGPT account, with limits." />
      <div className="choose-list">
        {ORDER.map((k) => (
          <div key={k} className={`choose-item${k === picked ? " open" : ""}`}>
            <button type="button" className="choose-pick" aria-expanded={k === picked} onClick={() => setPicked(k)}>
              <b>{k === picked ? `✓${"  "}${name(k)}` : name(k)}</b><span>{PLAN[k]}</span>
            </button>
            {k === picked && (
              <div className="setup-card">
                <p>{c.body}</p>
                <div className="command">
                  <small>The exact command, if you want to check it</small>
                  <pre>{commands?.[k]?.install ?? "…"}</pre>
                </div>
                <p><TextAction onClick={() => openLink(c.guide)}>{c.guideName}</TextAction>. Prefer another way? Install it yourself and Assieme will find it.</p>
                {error && <p className="ready-error" role="alert">{error}</p>}
                <div className="where sheet-actions"><Key kind="primary" disabled={!commands} onClick={() => onInstall(k)}>Install {name(k)}</Key></div>
              </div>
            )}
          </div>
        ))}
      </div>
      <div className="setup-sheet-foot"><div className="setup-foot-links"><TextAction className="soft" onClick={onClose}>Not now</TextAction></div></div>
    </SetupSheetFrame>
  );
}
