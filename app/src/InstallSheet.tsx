import { useEffect, useState } from "react";
import type { AgentKind, SetupStatus } from "./bridge";
import ChooseAgent from "./ChooseAgent";
import InstallFlow from "./InstallFlow";
import type { ToolState } from "./setupScene";

/** The sheets that install an agent, or sign in to one, for Ready check, Add agent, the agent menu and remote machines.
 *  An install is confirmed in Choose a coding agent (Paper 2a), then InstallFlow draws every step (2b).
 *  status: a poll that tells when Apple's tools are there and when the sign-in worked. */
export default function InstallSheet({ agent, start, status, onClose, pollMs = 2000, machine, onStage }: {
  agent: AgentKind;
  start: "install" | "signin";
  status: SetupStatus | null;
  onClose: () => void;
  pollMs?: number;
  /** Another machine (step 15): it installs there, in a terminal on that machine. */
  machine?: string;
  /** null while the person chooses. */
  onStage?: (state: ToolState | null, agent: AgentKind) => void;
}) {
  const [at, setAt] = useState<{ agent: AgentKind; step: "choose" | "install" | "signin" }>({ agent, step: start === "install" ? "choose" : "signin" });
  useEffect(() => { if (at.step === "choose") onStage?.(null, at.agent); }, [at.step]); // eslint-disable-line react-hooks/exhaustive-deps
  if (at.step === "choose") {
    // What this Mac has installed says nothing about another machine.
    return <ChooseAgent initial={at.agent} status={machine ? null : status} onClose={onClose}
      onInstall={(a) => setAt({ agent: a, step: "install" })} onSignIn={(a) => setAt({ agent: a, step: "signin" })} />;
  }
  return <InstallFlow key={at.agent + at.step} agent={at.agent} start={at.step} status={status} pollMs={pollMs} machine={machine}
    onChoose={() => setAt({ agent: at.agent === "claude" ? "codex" : "claude", step: "choose" })}
    onStage={(state) => onStage?.(state, at.agent)} onDone={onClose} onSkip={onClose} />;
}
