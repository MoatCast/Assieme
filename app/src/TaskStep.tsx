import { useEffect, useRef, useState, type ReactNode } from "react";
import { projectBoard } from "./bridge";
import FolderNote, { type FolderNoteProps } from "./FolderSetup";
import { PLAIN_TEXT, Key } from "./ui";
import "./Setup.css";
import "./NewTeam.css";

// true of any project: a project whose tests pass was offered "Fix the failing tests"
const STARTERS = ["Review the code for bugs", "Add missing tests", "Bring the README up to date"];

/** The page shell every Setup page shares: the top bar (Back, Cancel), the stage behind, a body and a footer. */
export function SetupPage({ stage, onBack, onCancel, children, footer, className = "" }: {
  stage?: ReactNode; onBack?: () => void; onCancel?: () => void; children: ReactNode; footer?: ReactNode; className?: string;
}) {
  const [scrolled, setScrolled] = useState(false); // at the top the bar is clear, so the stage shows behind it
  return (
    <div className={`setup-page ${className}`.trim()} onScroll={(e) => setScrolled(e.currentTarget.scrollTop > 0)}>
      {stage}
      <div className={`setup-bar${scrolled ? " over" : ""}`} data-tauri-drag-region>
        {onBack && <button type="button" className="setup-bar-action" onClick={onBack}>‹ Back</button>}
        {onCancel && <button type="button" className="setup-bar-action cancel" onClick={onCancel}>Cancel</button>}
      </div>
      {children}
      {footer && <div className="setup-foot">{footer}</div>}
    </div>
  );
}

/** Task (Paper 4, 4c, 4d): one line for the team, the project and machine as chips in the field, then starters, or
 *  the project's Board cards for a later team. A folder that needs something shows one note under the field (4b). */
export default function TaskStep({ first, task, onTask, chips, folder, canContinue, project, stage, onContinue, onSkip, onBack, onCancel }: {
  first: boolean; task: string; onTask: (t: string) => void;
  chips: ReactNode; // the machine and project chips (ProjectStep)
  folder: FolderNoteProps | null; // a folder state to show under the field
  canContinue: boolean; project: string; stage: ReactNode;
  onContinue: () => void; onSkip: () => void; onBack?: () => void; onCancel: () => void;
}) {
  const [cards, setCards] = useState<string[] | null>(null);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => { field.current?.focus(); }, []);
  useEffect(() => {
    setCards(null);
    if (first || !project) return;
    let gone = false;
    Promise.resolve(projectBoard(project)).then((b) => { if (!gone) setCards((b?.cards ?? []).map((c) => c.title)); }, () => { if (!gone) setCards([]); });
    return () => { gone = true; };
  }, [first, project]);
  const board = !first && !!cards?.length;
  const starters = board ? [...new Set(cards)].slice(0, 3) : STARTERS;
  const go = () => canContinue && task.trim() && onContinue();

  return (
    <SetupPage stage={stage} onBack={onBack} onCancel={onCancel}>
      <div className="setup-body">
        <div className="setup-head">
          <h1>{first ? "What should your first team work on?" : "What should the team work on?"}</h1>
          <p>{first ? "One line is enough." : "Agents start on this. It becomes the goal in the team brief."}</p>
        </div>
        <div className="composer-slot">
        <div className="composer">
          <input {...PLAIN_TEXT} ref={field} className="composer-input" aria-label="Task" value={task} onChange={(e) => onTask(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && (e.preventDefault(), go())} />
          <div className="composer-controls">
            <div className="composer-chips">{chips}</div>
            <Key kind="primary" disabled={!canContinue || !task.trim()} onClick={go}>Continue</Key>
          </div>
        </div>
        {folder && <FolderNote {...folder} />}
        </div>
        <div className="starters">
          <div className="starters-label">{board ? "From this project’s Board" : "Or start with one of these"}</div>
          <div className="starters-row">
            {starters.map((s) => (
              <button key={s} type="button" className="starter" aria-pressed={task.trim() === s} onClick={() => onTask(s)}>{s}</button>
            ))}
          </div>
          {!first && (
            <p className="starters-skip">To start without a task, choose{" "}
              <button type="button" className="inline-action" onClick={onSkip}>Skip</button>. Agents start and wait for one.</p>
          )}
        </div>
      </div>
    </SetupPage>
  );
}
