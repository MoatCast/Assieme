import type { AgentKind } from "./bridge";

/** What the setup stage needs to draw: which page the person is on and what is ready on this Mac.
 *  The slot is S4's SetupStage: replace this body with it (same props); until then the page shows only the ground. */
export type StageProps = {
  step: "service" | "welcome" | "why" | "ready" | "install";
  /** Apple's developer tools are installed. */
  git: boolean;
  /** Each coding agent known so far and where it is. */
  tools: Partial<Record<AgentKind, "missing" | "installing" | "signin" | "signed_in" | "failed">>;
};

export default function StageSlot(props: StageProps) {
  return <div className="setup-stage-slot" data-slot="setup-stage" data-step={props.step} aria-hidden="true" />;
}
