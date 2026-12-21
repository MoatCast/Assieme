import { Key } from "./ui";
import SetupPage from "./SetupPage";
import { useMusicianMode } from "./musicianMode";

/** Paper "1b Why Assieme (first launch, after Welcome)". */
export default function Why({ onBack, onContinue }: { onBack: () => void; onContinue: () => void }) {
  const mode = useMusicianMode();
  return (
    <SetupPage stage={{ step: "why", git: false, tools: {} }} onBack={onBack} position="1 of 3 · Why Assieme" bodyClass="why-body" className={mode === "off" ? "why" : "why art"}
      footer={<>
        <div className="notes">
          <p className="soft">Runs on this Mac, with no account and no AI model of its own. Next: what Assieme found on this Mac.</p>
          <p className="mute">Every fix is listed in Activity with Undo for 24 hours. Any fix can be set to Ask first in Settings › Fixes.</p>
        </div>
        <div className="keys"><Key kind="primary" onClick={onContinue}>Set up my first team</Key></div>
      </>}>
      <div className="setup-head">
        <h1 className="setup-title">Assieme keeps your agents working.</h1>
        <p className="setup-lede">Watching a team of coding agents is a full-time job. Assieme does it for you.</p>
      </div>
      <div className="why-cols">
        <div className="without"><b>Without Assieme</b><p>Agents stall, repeat the same command or fill their memory, and nobody notices until you check on them.</p></div>
        <div className="with"><b>With Assieme</b><p>Assieme notices, gets each agent going again and holds routine messages until it is free. Only decisions reach you.</p></div>
      </div>
    </SetupPage>
  );
}
