import { useEffect, useRef, useState } from "react";
import type { AgentKind, SetupStatus } from "./bridge";
import ConnectSheet from "./ConnectSheet";
import InstallFlow, { type FlowAction } from "./InstallFlow";
import { AGENT_KINDS } from "./kinds";
import StepPanel, { type PanelProps } from "./StepPanel";

const LOCAL_NOTE = "Assieme runs on this Mac and has no server of its own.";
/** Where the setup steps come back after "Set up later". */
const LATER_NOTE = "Set up later: New team, or Settings, General, Show First run, brings these steps back.";

const PLAN: Record<AgentKind, string> = {
  claude: "Anthropic · paid Claude plan", codex: "OpenAI · ChatGPT, limits on the free plan",
  antigravity: "Google · works on the free plan", gemini: "Google · paid key only",
  opencode: "Open source · your own model keys", cursor: "Anysphere · Cursor plan",
};

/** First run, Agent: which agent the person pays for. Choosing one shows how it installs, inside the panel; it moves on
 *  once any agent kind becomes signed in (the end of a deliberate install, or a sign-in done elsewhere), or on Skip for
 *  now or Set up later.
 *  Paper "v3 — First run: Agent (Claude Code chosen)". */
export function AgentStep({ panel, status, onNext, onBack, onLater }: { panel: PanelProps; status: SetupStatus | null; onNext: () => void; onBack: () => void; onLater?: () => void }) {
  const [chosen, setChosen] = useState<AgentKind | null>(null);
  const [action, setAction] = useState<FlowAction>(null);
  // The kinds already signed in when the step first heard: only a new sign-in moves on (Back to this step stays).
  const before = useRef<Set<string> | null>(null);
  const signedIn = Object.entries(status?.agents ?? {}).filter(([, a]) => a?.signed_in).map(([k]) => k);
  if (status && !before.current) before.current = new Set(signedIn);
  const fresh = signedIn.find((k) => !before.current?.has(k));
  const ready = fresh ?? (chosen && status?.agents[chosen]?.signed_in ? chosen : undefined);
  const connect = ready === "antigravity" && !status?.agents.antigravity?.connected;
  useEffect(() => { if (ready && !connect) onNext(); }, [ready, connect]); // eslint-disable-line react-hooks/exhaustive-deps
  // The chosen card replaces the button that had focus: focus moves to the card, not to the page.
  const card = useRef<HTMLDivElement>(null);
  const pick = (k: AgentKind) => {
    setAction(null);
    setChosen(k);
    requestAnimationFrame(() => card.current?.focus());
  };
  return (
    <StepPanel {...panel} title="Which agent do you pay for?"
      hint="Assieme runs it for you. Choosing one shows how it installs; it installs only when you say so." footer={<>
        <span className="safe">{LOCAL_NOTE}</span>
        <button type="button" className="quiet" onClick={onBack}>Back</button>
        {onLater && <button type="button" className="quiet" title={LATER_NOTE} onClick={onLater}>Set up later</button>}
        {chosen && action && <button type="button" className="primary" disabled={action.busy} onClick={action.act}>{action.label}</button>}
      </>}>
      <div className="kinds">
        {AGENT_KINDS.map((k) => chosen === k.id ? (
          <div className="kind-card" key={k.id} ref={card} tabIndex={-1} aria-label={`${k.name}, chosen`}>
            <div className="kind-head"><b>{k.name}</b><small>{PLAN[k.id]}</small></div>
            <InstallFlow key={k.id} agent={k.id} start={status?.agents[k.id]?.installed ? "signin" : "install"} status={status}
              onAction={setAction} onDone={onNext} onSkip={onNext} />
          </div>
        ) : (
          <button type="button" className="option" key={k.id} onClick={() => pick(k.id)}>
            <b className="grow">{k.name}</b><small>{PLAN[k.id]}</small>
          </button>
        ))}
      </div>
      {onLater && <p className="later-note">{LATER_NOTE}</p>}
      {connect && <ConnectSheet onConnected={onNext} onClose={onNext} />}
    </StepPanel>
  );
}
