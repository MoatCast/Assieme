import { useState } from "react";
import type { AgentKind, SetupStatus } from "./bridge";
import InstallFlow, { type FlowAction } from "./InstallFlow";
import { SetupSheetFrame } from "./SetupSheet";

/** The sheet that installs an agent, or signs in to one (Paper 2b "Setting up this Mac"): InstallFlow in a centred
 *  sheet, for Ready check, Add agent, the agent menu and remote machines. status: a poll that tells when the sign-in
 *  worked. */
export default function InstallSheet({ agent, start, status, onClose, pollMs = 2000, machine, confirmed, onChoose }: {
  agent: AgentKind;
  start: "install" | "signin";
  status: SetupStatus | null;
  onClose: () => void;
  pollMs?: number;
  /** Another machine (step 15): it installs there, in a terminal on that machine. */
  machine?: string;
  /** Already agreed to in the Choose a coding agent sheet: the install begins at once. */
  confirmed?: boolean;
  /** Offers "Choose another coding agent" when the install failed or the plan lacks the agent. */
  onChoose?: () => void;
}) {
  const [primary, setPrimary] = useState<FlowAction>(null); // changes with the flow's step: focus moves to it
  // Escape and × do what Not now does: it stops an installer that is running, then closes.
  const escape = () => {
    const quiet = document.querySelector<HTMLButtonElement>(".setup-sheet [data-escape]");
    if (quiet) quiet.click();
    else onClose();
  };
  return (
    <SetupSheetFrame titleId="install-title" escape={escape} deps={[primary?.label, primary?.busy]}>
      <InstallFlow agent={agent} start={start} status={status} pollMs={pollMs} machine={machine} inSheet confirmed={confirmed}
        onChoose={onChoose} onDone={onClose} onSkip={onClose} onAction={setPrimary} />
    </SetupSheetFrame>
  );
}
