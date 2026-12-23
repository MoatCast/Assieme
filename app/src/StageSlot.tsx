import SetupStage from "./SetupStage";
import type { StageProps } from "./setupScene";

export type { StageProps };

/** The slot that holds the setup stage, positioned by Setup.css. */
export default function StageSlot(props: StageProps) {
  return <div className="setup-stage-slot" data-slot="setup-stage" data-step={props.step} aria-hidden="true"><SetupStage {...props} /></div>;
}
