import { Key } from "./ui";
import { AssiemeBadge } from "./ui";
import SetupPage from "./SetupPage";
import StageSlot from "./StageSlot";
import { useMusicianMode } from "./musicianMode";
import { useReducedMotion } from "./SetupStage";
import { useInFront } from "./Stage";
import sceneGif from "./assets/setup-pictures/welcome-scene.gif";
import sceneStill from "./assets/setup-pictures/welcome-scene.png";

const GROUPS: { label: string; features: [string, string][] }[] = [
  { label: "Assieme runs the team", features: [
    ["Claude Code and Codex", "One agent or a full team, each in its own terminal."],
    ["A copy for each agent", "Your files change only when you merge."],
    ["Help for stalled agents", "Assieme asks a stalled agent to try another way."],
    ["Back after a quit", "Each agent returns to its own conversation."],
    ["Scheduled and remote runs", "Start a team at a set time, here or on a server."],
  ] },
  { label: "You make the decisions", features: [
    ["Only decisions reach you", "Routine messages wait for the agent’s next turn."],
    ["Your typing comes first", "Messages wait while you type to an agent."],
    ["Review, then merge", "See what changed and whether the tests ran."],
    ["A board of tasks", "Hand out work and follow each task."],
    ["A daily token limit", "The team pauses at the limit until you allow more."],
  ] },
];

/** Paper "1 Welcome (first launch)". The picture on the right is an example, not live: it is inert. */
export default function Welcome({ onContinue, onBringOver }: { onContinue: () => void; onBringOver?: () => void }) {
  const mode = useMusicianMode();
  const front = useInFront();  // the GIF rests while the window is behind others, like the stage
  const still = useReducedMotion() || mode === "still" || !front;
  const scene = mode === "off" ? undefined : `url(${still ? sceneStill : sceneGif})`;
  return (
    <SetupPage stage={{ step: "welcome", git: false, tools: {} }} position="1 of 3 · Welcome" bodyClass="welcome-main"
      footer={<>
        <div className="notes">
          <p className="soft">You need Apple’s developer tools and one coding agent. Assieme sets up both.</p>
          <p className="mute">Assieme runs on this Mac, with no account and no server of its own. Every fix is listed in Activity with Undo for 24 hours.</p>
        </div>
        <div className="keys">
          {onBringOver && <Key onClick={onBringOver}>Moving from another tool?</Key>}
          <Key kind="primary" onClick={onContinue}>Continue</Key>
        </div>
      </>}>
      <div className="welcome-text">
        <h1>Run a team of coding agents <span>on this Mac</span></h1>
        <p className="setup-lede">Setup takes three short pages: this one, what’s on this Mac, and the task and team.</p>
        <div className="welcome-features">
          {GROUPS.map((g) => (
            <section key={g.label} className="welcome-group" aria-label={g.label}>
              <h2>{g.label}</h2>
              {g.features.map(([title, line]) => <div key={title} className="welcome-feature"><b>{title}</b><span>{line}</span></div>)}
            </section>
          ))}
        </div>
      </div>
      <div className="welcome-demo" aria-hidden="true" inert style={{ backgroundImage: scene }}>
        <StageSlot step="welcome" git={false} tools={{}} />
        <div className="ask">
          <div className="who"><i /><span><code>planner</code> asking you for 12 min</span><span className="example">Example</span></div>
          <p>“Ship the retry change behind a flag, or straight to main?”</p>
          <div className="keys"><Key tabIndex={-1}>Behind a flag</Key><Key tabIndex={-1}>To main</Key></div>
        </div>
        <div className="fix">
          <AssiemeBadge />
          <span><code>builder-3</code> made no progress for 9 min → <em>asked it to try another way</em></span>
        </div>
      </div>
    </SetupPage>
  );
}
