import type { AgentKind, SetupStatus } from "./bridge";
import InstallFlow from "./InstallFlow";
import type { ToolState } from "./setupScene";

/** The sheet that installs an agent, or signs in to one (Paper 2b "Setting up this Mac"): InstallFlow, which draws the
 *  one 560 sheet for every step, for Ready check, Add agent, the agent menu and remote machines. status: a poll that
 *  tells when Apple's tools are there and when the sign-in worked. */
export default function InstallSheet({ agent, start, status, onClose, pollMs = 2000, machine, confirmed, onChoose, onStage }: {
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
  onStage?: (state: ToolState) => void;
}) {
  return <InstallFlow agent={agent} start={start} status={status} pollMs={pollMs} machine={machine} confirmed={confirmed}
    onChoose={onChoose} onStage={onStage} onDone={onClose} onSkip={onClose} />;
}
