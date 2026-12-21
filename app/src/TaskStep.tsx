import { useEffect, useRef, useState, type ReactNode } from "react";
import { projectBoard } from "./bridge";
import FolderNote, { type FolderNoteProps } from "./FolderSetup";
import SetupPage from "./SetupPage";
import { PLAIN_TEXT, Key, TextAction } from "./ui";
import "./Setup.css";
import "./NewTeam.css";

const STARTERS = ["Fix the failing tests", "Add missing tests", "Bring the README up to date"];

export { SetupPage }; // the one page shell lives in SetupPage.tsx

/** Task (Paper 4, 4c, 4d, 4e, 4f): one line for the team, the project and machine as chips in the field, Skip and
 *  Continue, then starters, or the project's Board cards for a later team. The field grows to six lines, then scrolls;
 *  Return continues. A folder that needs something shows one note under the field (4b). */
export default function TaskStep({ first, task, onTask, chips, folder, canContinue, project, stage, position, onContinue, onSkip, onBack, onCancel }: {
  first: boolean; task: string; onTask: (t: string) => void;
  chips: ReactNode; // the machine and project chips (ProjectStep)
  folder: FolderNoteProps | null; // a folder state to show under the field
  canContinue: boolean; project: string; stage: ReactNode;
  position?: string; // "3 of 3 · First team" in the first-run pages
  onContinue: () => void; onSkip: () => void; onBack?: () => void; onCancel: () => void;
}) {
  const [cards, setCards] = useState<string[] | null>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  useEffect(() => { field.current?.focus(); }, [project]); // choosing a project leads back to the task, not to the menu button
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
    <SetupPage stage={stage} position={position} onBack={onBack} onCancel={onCancel}>
      <div className="setup-body">
        <div className="setup-head">
          <h1>{first ? "What should your first team work on?" : "What should the team work on?"}</h1>
          <p>{first ? "One line is enough." : "Agents start on this. It becomes the goal in the team brief."}</p>
        </div>
        <div className="composer-slot">
        <div className="composer">
          <textarea {...PLAIN_TEXT} ref={field} rows={1} className="composer-input" aria-label="Task" value={task} onChange={(e) => onTask(e.target.value)}
            placeholder="Describe the task in one line, for example “Fix the failing tests”"
            onKeyDown={(e) => e.key === "Enter" && (e.preventDefault(), go())} />
          <div className="composer-controls">
            <div className="composer-chips">{chips}</div>
            <TextAction disabled={!canContinue} onClick={onSkip}>Skip</TextAction>
            <Key kind="primary" disabled={!canContinue || !task.trim()} onClick={go}>Continue</Key>
          </div>
          {!project && <p className="composer-reason">Choose a project folder to continue. Assieme lists folders you opened recently and git repositories in your home folder.</p>}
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
          {!first && <p className="starters-skip">Skip starts the team without a task. Agents start and wait for one.</p>}
        </div>
      </div>
    </SetupPage>
  );
}
