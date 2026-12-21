// Paper "Main window: first team, getting started" and "Getting started: states" (20 Dec): a card above the views with
// seven steps. A step is ticked when it is used, the card closes itself at 7 of 7, Hide keeps it away until
// Help › Getting started, and it folds to one row when the agents need the space.
import { useEffect, useRef, useState } from "react";
import { getSettings, onGettingStarted, setSetting, type GettingStartedStep } from "./bridge";
import { TextAction } from "./ui";
import "./GettingStarted.css";

export const STEPS: { step: GettingStartedStep; label: string; when?: string }[] = [
  { step: "first_team", label: "Start your first team" },
  { step: "review", label: "Review, preview and merge its work", when: "When an agent finishes" },
  { step: "board", label: "Add a task to the Board" },
  { step: "rules", label: "Read the team rules in Team brief" },
  { step: "steer", label: "Steer the team from Claude Code" },
  { step: "agent_window", label: "Open an agent in its own window" },
  { step: "folders", label: "Sort your teams into folders" },
];

const TICKED = "assieme-getting-started-ticked";

/** A step was used: kept in settings once, in the order ticked. Only a convenience, so a failure is let go. */
export async function tickStep(step: GettingStartedStep) {
  try {
    const done = (await getSettings())?.getting_started_done ?? [];
    if (done.includes(step)) return;
    await setSetting("getting_started_done", [...done, step]);
    window.dispatchEvent(new Event(TICKED));
  } catch {
    // the next use ticks it
  }
}

/** `open`: what a step's › does, for the steps that lead somewhere; `folded`: the agents need the space. */
export default function GettingStarted({ open, folded: tight }: {
  open: Partial<Record<GettingStartedStep, () => void>>;
  folded: boolean;
}) {
  const [done, setDone] = useState<GettingStartedStep[] | null>(null); // null until settings answer
  const [hidden, setHidden] = useState(true);
  const [unfolded, setUnfolded] = useState(false);
  useEffect(() => {
    const read = () => Promise.resolve().then(getSettings).then((s) => { setDone(s?.getting_started_done ?? []); setHidden(!!s?.getting_started_hidden); }, () => {});
    read();
    window.addEventListener(TICKED, read);
    const off = onGettingStarted(() => { setHidden(false); setUnfolded(true); void Promise.resolve().then(() => setSetting("getting_started_hidden", false)).catch(() => {}); });
    return () => { window.removeEventListener(TICKED, read); void Promise.resolve(off).then((f) => f?.()); };
  }, []);
  // the team on screen started: the first step is done
  const asked = useRef(false); // once: a service that doesn't keep it must not be asked again and again
  useEffect(() => {
    if (!done || done.includes("first_team") || asked.current) return;
    asked.current = true;
    void tickStep("first_team");
  }, [done]);

  if (!done || hidden) return null;
  const count = STEPS.filter((s) => done.includes(s.step)).length;
  if (count === STEPS.length) return null;
  const hide = () => { setHidden(true); void Promise.resolve().then(() => setSetting("getting_started_hidden", true)).catch(() => {}); };
  const head = <><span className="gs-title">Getting started</span> <span className="gs-count">{count} of {STEPS.length}</span></>;
  if (tight && !unfolded)
    return (
      <button type="button" className="getting-started folded" aria-expanded="false" onClick={() => setUnfolded(true)}>
        {head}
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M2 6.5l3-3 3 3" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" /></svg>
      </button>
    );
  return (
    <section className="getting-started" aria-label="Getting started">
      <div className="gs-head"><div>{head}</div><TextAction size="sm" onClick={hide}>Hide</TextAction></div>
      <ul>
        {STEPS.map(({ step, label, when }) => {
          const ticked = done.includes(step);
          const go = !ticked && open[step];
          const mark = ticked
            ? <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="8" fill="var(--color-working)" /><path d="M4.8 8.2l2.1 2.1 4.3-4.5" fill="none" stroke="var(--color-ground)" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" /></svg>
            : <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="7.25" fill="none" stroke="var(--color-control-edge)" strokeWidth="1.5" /></svg>;
          return (
            <li key={step} className={ticked ? "done" : undefined}>
              {go ? (
                <button type="button" onClick={go}>{mark}<span className="gs-label">{label}</span><span className="gs-go" aria-hidden="true">›</span></button>
              ) : <span className={when && !ticked ? "gs-row waiting" : "gs-row"}>{mark}<span className="gs-label">{label}{ticked ? <span className="sr-only">, done</span> : when && <small>{when}</small>}</span></span>}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
