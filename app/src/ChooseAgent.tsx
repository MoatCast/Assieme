import { useEffect, useRef, useState } from "react";
import { setupCommands, type AgentKind, type SetupCommands, type SetupStatus } from "./bridge";
import { kindName } from "./kinds";
import { USABLE } from "./SetupPage";
import { Key, Sheet, TextAction, Tooltip } from "./ui";
import { errorText } from "./format";

/** The plan each agent needs, at the end of its row (Paper 2a). */
const PLAN: Record<AgentKind, string> = {
  claude: "Paid Claude plan",
  codex: "ChatGPT plan, free or paid",
  gemini: "Paid Google key",
  antigravity: "Google plan, free or paid",
  opencode: "Your own API keys",
  cursor: "SpaceX plan, free or paid",
};
/** What pressing Install runs, on pointing at it. */
const RUNS: Record<AgentKind, string> = {
  claude: "Runs Anthropic’s installer from claude.ai, in your home folder",
  codex: "Runs OpenAI’s installer from chatgpt.com, in your home folder",
  antigravity: "Runs Google’s installer from antigravity.google, in your home folder",
  cursor: "Runs Grok Build’s installer from x.ai, in your home folder",
  gemini: "Installs Google’s Gemini CLI with npm, which comes with Node.js",
  opencode: "Installs OpenCode with npm, which comes with Node.js",
};
const FIRST: AgentKind[] = ["claude", "codex"];
const OTHERS: AgentKind[] = ["gemini", "antigravity", "opencode", "cursor"];
const ARROWS: Record<string, number> = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 };

/** Paper 2a "Choose a coding agent", which is also the confirmation: nothing installs until Install is pressed. Claude
 *  Code and Codex are listed; the other four fold into one row. An agent that is installed and signed in is left out. */
export default function ChooseAgent({ initial = "claude", status, onSignIn, onInstall, onClose }: {
  initial?: AgentKind;
  status: SetupStatus | null;
  onSignIn: (agent: AgentKind) => void;
  onInstall: (agent: AgentKind) => void;
  onClose: () => void;
}) {
  const [picked, setPicked] = useState<AgentKind>(initial);
  const [more, setMore] = useState(false);
  const [shown, setShown] = useState(false); // the exact command
  const [commands, setCommands] = useState<SetupCommands | null>(null);
  const [error, setError] = useState("");
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => { setupCommands().then(setCommands, (e) => setError(errorText(e))); }, []);
  const usable = [...FIRST, ...OTHERS].filter((k) => !(status?.agents[k]?.installed && status.agents[k]?.signed_in));
  const chosen = usable.includes(picked) ? picked : usable[0];
  const open = more || (!!chosen && OTHERS.includes(chosen));
  const listed = usable.filter((k) => open || FIRST.includes(k));
  const others = usable.filter((k) => OTHERS.includes(k));
  const signedOut = !!chosen && !!status?.agents[chosen]?.installed; // only its sign-in is missing
  const radio = (k: AgentKind) => list.current?.querySelector<HTMLElement>(`[data-agent="${k}"]`);
  // Install has the focus once its command has loaded, unless the person has moved on.
  useEffect(() => {
    const dialog = list.current?.closest<HTMLElement>('[role="dialog"]');
    if (commands && document.activeElement === dialog) dialog?.querySelector<HTMLElement>(`.sheet-actions .ui-key-primary${USABLE}`)?.focus();
  }, [commands]);
  const unfolded = useRef(false);
  useEffect(() => {
    if (unfolded.current) radio(others[0])?.focus();
    unfolded.current = false;
  }, [more]); // eslint-disable-line react-hooks/exhaustive-deps
  const onKeyDown = (e: React.KeyboardEvent) => {
    const step = ARROWS[e.key];
    if (!step) return;
    e.preventDefault();
    const on = (e.target as HTMLElement).dataset.agent as AgentKind;
    const next = listed[(listed.indexOf(on) + step + listed.length) % listed.length];
    setPicked(next);
    radio(next)?.focus();
  };
  const row = (k: AgentKind) => {
    const button = (
      <button type="button" role="radio" data-agent={k} className="choose-pick" aria-checked={k === chosen}
        tabIndex={k === chosen ? 0 : -1} onClick={() => setPicked(k)}>
        <b>{kindName(k)}</b>{k === "claude" && <em>Recommended</em>}<span>{PLAN[k]}</span>
      </button>
    );
    return k === "codex" ? <Tooltip key={k} text="Limited on the free plan">{button}</Tooltip> : <div key={k}>{button}</div>;
  };
  const key = !chosen ? null : signedOut
    ? <Key kind="primary" onClick={() => onSignIn(chosen)}>Sign in to {kindName(chosen)}</Key>
    : <Tooltip text={RUNS[chosen]}><Key kind="primary" disabled={!commands} onClick={() => onInstall(chosen)}>Install {kindName(chosen)}</Key></Tooltip>;
  return (
    <Sheet size="md" title="Choose a coding agent" close onClose={onClose}
      actions={<>
        {chosen && !signedOut && <TextAction align="start" className="choose-show" aria-expanded={shown} onClick={() => setShown((s) => !s)}>
          {shown ? "Hide command" : "Show command"}
        </TextAction>}
        {key}
      </>}>
      <div ref={list} className="choose-list">
        <div role="radiogroup" aria-label="Coding agent" onKeyDown={onKeyDown}>{listed.map(row)}</div>
        {!open && others.length > 0 && (
          <button type="button" className="choose-pick more" onClick={() => { unfolded.current = true; setMore(true); }}>
            Other coding agents<span>{others.length} ›</span>
          </button>
        )}
      </div>
      {shown && chosen && !signedOut && <>
        <pre className="choose-command">{commands?.[chosen]?.install ?? "…"}</pre>
        {chosen === "cursor" && (
          <p className="choose-note">Works with a SpaceXSI or Cursor account. The older Cursor CLI stays as cursor-agent; the agent command opens Grok Build.</p>
        )}
      </>}
      {error && <p className="ready-error" role="alert">{error}</p>}
    </Sheet>
  );
}
