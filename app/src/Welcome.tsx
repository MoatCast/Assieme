import { Key, TextAction } from "./ui";
import SetupPage from "./SetupPage";
import WelcomeStage from "./WelcomeStage";
import { useMusicianMode } from "./musicianMode";
import { useInFront, useMedia, useReducedMotion } from "./motion";

/** Paper "1 Welcome (first launch)": the website's opening scene across the window, with the words in its sky. A tall,
 *  narrow window gets the website's phone scene, which has the taller sky. */
export default function Welcome({ onContinue, onBringOver }: { onContinue: () => void; onBringOver?: () => void }) {
  const mode = useMusicianMode();
  const paused = !useInFront();  // rests while the window is behind others, like the setup stage
  const reduced = useReducedMotion();
  const scene = useMedia("(max-aspect-ratio: 5/6)") ? "phone-opening" : "opening";
  return (
    <SetupPage step="mac" className="welcome" position="1 of 4 · Welcome" bodyClass="welcome-main"
      stage={mode === "off" ? undefined : <WelcomeStage key={scene} name={scene} still={reduced || mode === "still"} paused={paused} />}>
      <h1>Coding agents you<br />don’t have to watch</h1>
      <p>Assieme runs Claude Code and Codex as a team on this Mac, and tells you when an agent needs an answer.</p>
      <div className="keys">
        <Key kind="primary" onClick={onContinue}>Continue</Key>
        {onBringOver && <TextAction onClick={onBringOver}>Moving from another tool?</TextAction>}
      </div>
    </SetupPage>
  );
}
