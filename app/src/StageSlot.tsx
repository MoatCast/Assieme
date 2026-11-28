import type { AgentKind } from "./bridge";
import SetupStage from "./SetupStage";

/** What the setup stage needs to draw: which page the person is on and what is ready on this Mac.
 *  The slot holds S4's SetupStage, positioned by Setup.css. */
export type StageProps = {
  step: "service" | "welcome" | "why" | "ready" | "install";
  /** Apple's developer tools are installed. */
  git: boolean;
  /** Each coding agent known so far and where it is. */
  tools: Partial<Record<AgentKind, "missing" | "installing" | "signin" | "signed_in" | "failed">>;
  /** On the service screens: which one (0a, 0a taking longer, 0b, 0b start didn't work, 0c). */
  service?: "working" | "longer" | "stopped" | "failed" | "move";
};

export default function StageSlot(props: StageProps) {
  return <div className="setup-stage-slot" data-slot="setup-stage" data-step={props.step} aria-hidden="true"><SetupStage {...props} /></div>;
}
