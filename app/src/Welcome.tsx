import { Key } from "./ui";
import { AssiemeBadge } from "./ui";
import SetupPage from "./SetupPage";
import StageSlot from "./StageSlot";
import { useMusicianMode } from "./musicianMode";
import { useReducedMotion } from "./SetupStage";
import { useInFront } from "./Stage";
import sceneGif from "./assets/setup-pictures/welcome-scene.gif";
import sceneStill from "./assets/setup-pictures/welcome-scene.png";

const STEPS = [
  ["01", "Pick a project, a task and a team.", "Start with one agent or a full team, using Claude Code, Codex or another coding agent."],
  ["02", "Each agent works in its own copy.", "Your files stay as they are until you review and merge an agent’s changes."],
  ["03", "Assieme keeps them working.", "It fixes agents with no progress, blocked commands and full memory on its own, and asks you only when a decision is yours."],
];

/** Paper "1 Welcome (first launch)". The picture on the right is an example, not live: it is inert. */
export default function Welcome({ onContinue, onBringOver, privacy }: { onContinue: () => void; onBringOver?: () => void; privacy: React.ReactNode }) {
  const mode = useMusicianMode();
  const front = useInFront();  // the GIF rests while the window is behind others, like the stage
  const still = useReducedMotion() || mode === "still" || !front;
  const scene = mode === "off" ? undefined : `url(${still ? sceneStill : sceneGif})`;
  return (
    <SetupPage stage={{ step: "welcome", git: false, tools: {} }} position="1 of 3 · Welcome" bodyClass="welcome-main"
      footer={<>
        <div className="notes">
          <p className="soft">You need Apple’s developer tools and one coding agent. Assieme sets up both.</p>
          <p className="mute">Assieme runs on this Mac and has no server of its own. {privacy} shows what it keeps.</p>
        </div>
        <div className="keys">
          {onBringOver && <Key onClick={onBringOver}>Moving from another tool?</Key>}
          <Key kind="primary" onClick={onContinue}>Continue</Key>
        </div>
      </>}>
      <div className="welcome-text">
        <h1>Run a team of coding agents <span>on this Mac</span></h1>
        <p className="setup-lede">Setup is a few short pages: why Assieme, what’s on this Mac, the task and the team.</p>
        <ol className="setup-steps">
          {STEPS.map(([n, b, d]) => <li key={n}><span className="n">{n}</span><div><b>{b}</b><span className="d">{d}</span></div></li>)}
        </ol>
      </div>
      <div className="welcome-demo" aria-hidden="true" inert style={{ backgroundImage: scene }}>
        <StageSlot step="welcome" git={false} tools={{}} />
        <div className="ask">
          <div className="who"><i /><span><code>planner</code> asking you for 12 min</span></div>
          <p>“Ship the retry change behind a flag, or straight to main?”</p>
          <div className="keys"><Key kind="primary" tabIndex={-1}>Behind a flag</Key><Key tabIndex={-1}>To main</Key></div>
        </div>
        <div className="fix">
          <AssiemeBadge />
          <span><code>builder-3</code> made no progress for 9 min → <em>asked it to try another way</em></span>
        </div>
      </div>
    </SetupPage>
  );
}
