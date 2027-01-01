import { useEffect, useRef, useState } from "react";
import { folderPreview, folderSave, type FolderPreview, type ProjectCheck } from "./bridge";
import { folderPreviewOn, folderSaveOn } from "./remote";
import type { FileChoice } from "./newTeamHooks";
import { Checkbox, Key, StatusMark, TextAction, Tooltip } from "./ui";
import { errorText } from "./format";

const files = (n: number) => (n === 1 ? "1 file" : `${n} files`);

export type FolderSetupState = { preview: FolderPreview | null; error: string; busy: boolean;
  save: () => Promise<boolean>; retry: () => void };

/** A first saved version (or a new one) for the chosen folder. `folderSave` picks the right commit itself.
 *  `load`: what the note shows of the folder, looked through anew when it changes; false looks at nothing. */
export function useFolderSetup(project: string, machine?: string, load: string | boolean = true): FolderSetupState {
  const [preview, setPreview] = useState<FolderPreview | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const at = `${machine ?? ""}|${project}`;
  const shown = useRef(at); // a slow answer for an earlier folder, or the same one on another machine, never lands
  shown.current = at;
  const look = () => {
    const p = at;
    setPreview(null);
    setError("");
    (machine ? folderPreviewOn(project, machine) : folderPreview(project)).then(
      (got) => { if (shown.current === p) setPreview(got); },
      (e) => { if (shown.current === p) setError(errorText(e)); });
  };
  useEffect(() => { if (load && project) look(); }, [project, machine, load]); // eslint-disable-line react-hooks/exhaustive-deps
  const save = async () => {
    setBusy(true);
    setError("");
    try {
      await (machine ? folderSaveOn(project, machine) : folderSave(project));
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(false);
    }
  };
  return { preview, error, busy, save, retry: () => (preview ? void save() : look()) };
}

export type FolderNoteProps = {
  check: ProjectCheck | null; error: string; setup: FolderSetupState;
  onChoose: () => void; onInstallTools: () => void;
  /** goOn: the person clicked "Save and continue". */
  onSaved: (goOn: boolean) => void;
  /** Which unsaved files the team starts with. */
  files: FileChoice; onFiles: (c: FileChoice) => void;
  /** Opens Add agent for the team already running in this project. */
  onAddAgent?: (team: string) => void;
};

/** Which note a folder needs, or none (the folder can be used as it is). */
export function folderState(check: ProjectCheck | null, setup: FolderSetupState, error: string) {
  if (error) return "error";
  if (!check) return "checking";
  if (check.tools) return "tools";
  if (check.too_large) return "large";
  if (check.setup) return setup.error ? "failed" : !setup.preview ? "looking" : setup.preview.empty ? "empty" : "first";
  if (!check.ok) return "other";
  if (check.running_team) return "running";
  if (check.uncommitted || check.private)
    return setup.error ? "failed" : !setup.preview ? "looking" : setup.preview.files ? "uncommitted" : setup.preview.private?.length ? "private" : null;
  return null;
}

/** Whether the folder's line has a key of its own: Continue then gives up the ivory. */
export const folderHasKey = (f: Pick<FolderNoteProps, "check" | "setup" | "error">) =>
  !([null, "checking", "looking", "uncommitted", "private"] as (string | null)[]).includes(folderState(f.check, f.setup, f.error));

/** Paper 4b: one line about the folder, with its links and its one key; `open` unfolds inside it.
 *  A warning is an alert, the rest a status. */
function Line({ mark, role = "status", children, links, action, open }: {
  mark?: "note" | "needs"; role?: "status" | "alert"; children: React.ReactNode; links?: React.ReactNode; action?: React.ReactNode; open?: React.ReactNode;
}) {
  return (
    <div className={`folder-line${open ? " open" : ""}`}>
      <div className="folder-line-row">
        {mark && <StatusMark state={mark} />}
        <div role={role} className="folder-line-text">{children}</div>
        {links}{action}
      </div>
      {open}
    </div>
  );
}

const Toggle = ({ shown, what = "files", onClick }: { shown: boolean; what?: "files" | "details"; onClick: () => void }) => (
  <TextAction size="sm" aria-expanded={shown} onClick={onClick}>{`${shown ? "Hide" : "Show"} ${what}`}</TextAction>
);

const flip = (list: string[], name: string) => (list.includes(name) ? list.filter((x) => x !== name) : [...list, name]);

/** The files that look private, each to tick. */
function PrivateRows({ names, ticked, onTicked }: { names: string[]; ticked: string[]; onTicked: (names: string[]) => void }) {
  return names.map((name) => (
    <Checkbox key={name} checked={ticked.includes(name)} onChange={() => onTicked(flip(ticked, name))}><code>{name}</code> (looks private)</Checkbox>
  ));
}

/** Only private files are unsaved (Paper 4b): left out unless the person includes them. Continue stays on. */
function PrivateFiles({ names, choice, onChoice }: { names: string[]; choice: FileChoice; onChoice: (c: FileChoice) => void }) {
  const [shown, setShown] = useState(false);
  const ticked = choice.include ? names.filter((n) => choice.private.includes(n)) : [];
  const onTicked = (list: string[]) => onChoice({ ...choice, include: true, private: list });
  const all = ticked.length === names.length;
  if (names.length === 1) return (
    <Line>
      <Tooltip text="Agents get a copy. It is never saved in git.">
        <Checkbox checked={all} onChange={() => onTicked(all ? [] : names)}>Include <code>{names[0]}</code> (looks private)</Checkbox>
      </Tooltip>
    </Line>
  );
  return (
    <Line links={<Toggle shown={shown} onClick={() => setShown(!shown)} />}
      open={shown && <div className="folder-files" role="group" aria-label="Private files"><PrivateRows names={names} ticked={ticked} onTicked={onTicked} /></div>}>
      <Checkbox checked={all} mixed={!all && ticked.length > 0} onChange={() => onTicked(all ? [] : names)}>{`Include ${names.length} files (look private)`}</Checkbox>
    </Line>
  );
}

/** The folder's unsaved files (Paper 4b): one box includes them or leaves them out, and each can be unticked. */
function UnsavedFiles({ preview: p, choice, onChoice }: { preview: FolderPreview; choice: FileChoice; onChoice: (c: FileChoice) => void }) {
  const [shown, setShown] = useState(false);
  const canLeave = !!p.private; // an older service, on another machine, saves every file whatever it is told
  const total = p.files + (canLeave ? choice.private.length : 0);
  const n = canLeave ? total - choice.without.length : p.files;
  const none = !choice.include || n === 0;
  const mixed = !none && canLeave && choice.without.length > 0;
  const last = p.first && p.files - choice.without.length === 1; // a first version needs a file
  const unsaved = (count: number) => `unsaved ${count === 1 ? "file" : "files"}`;
  const count = none ? p.files : n;
  return (
    <Line links={choice.include && <Toggle shown={shown} onClick={() => setShown(!shown)} />}
      open={shown && choice.include && <>
        <div className="folder-files" role="group" aria-label="Unsaved files" tabIndex={canLeave ? undefined : 0}>
          {p.sample.map((name) => !canLeave ? <code key={name}>{name}</code> : (
            <Checkbox key={name} checked={!choice.without.includes(name)} disabled={last && !choice.without.includes(name)} onChange={() => onChoice({ ...choice, without: flip(choice.without, name) })}>
              <code>{name}</code></Checkbox>
          ))}
          {p.files > p.sample.length && <span>{`and ${p.files - p.sample.length} more`}</span>}
          {p.private && <PrivateRows names={p.private} ticked={choice.private} onTicked={(list) => onChoice({ ...choice, private: list })} />}
        </div>
        <p className="folder-foot">Saved on the branch assieme/start. Your branch and files stay as they are.</p>
      </>}>
      {/* A project with no saved version of its own has none to start from without these files. */}
      <Checkbox checked={!none && !mixed} mixed={mixed} disabled={p.first || !canLeave}
        onChange={() => onChoice(none || mixed ? { ...choice, include: true, without: [] } : { ...choice, include: false })}>
        {mixed ? `Include ${n} of ${total} ${unsaved(total)}` : `Include ${count} ${unsaved(count)}`}
      </Checkbox>
    </Line>
  );
}

/** One line under the task field for a folder that needs something (Paper 4b), with its one key. */
export default function FolderNote({ check, error, setup, onChoose, onInstallTools, onSaved, files: choice, onFiles, onAddAgent }: FolderNoteProps) {
  const [all, setAll] = useState(false);
  const [details, setDetails] = useState(false);
  const state = folderState(check, setup, error);
  const saveThen = (goOn: boolean) => void setup.save().then((ok) => ok && onSaved(goOn));
  const saveHere = () => saveThen(false);
  const key = (label: string, act: () => void) => <Key kind="primary" size="sm" disabled={setup.busy} onClick={act}>{label}</Key>;
  const another = key("Choose another folder", onChoose);
  switch (state) {
    case null: return null;
    case "checking": case "looking": return <p className="folder-checking" role="status">Checking this folder…</p>;
    case "error": return <Line mark="note" role="alert" action={another}>{error}</Line>;
    case "large": return <Line mark="note" role="alert" action={another}>This folder is too large to copy for each agent</Line>;
    case "empty": return <Line action={key("Start project", saveHere)}>This folder is empty</Line>;
    case "tools": return <Line action={key("Install", onInstallTools)}>Apple’s developer tools are needed</Line>;
    case "failed": return (
      <Line mark="needs" role="alert" links={<Toggle what="details" shown={details} onClick={() => setDetails(!details)} />}
        action={key("Try again", setup.preview ? saveHere : setup.retry)}
        open={details && <div className="folder-box" tabIndex={0} role="region" aria-label="Details">{setup.error}</div>}>
        Setting up the folder didn’t work
      </Line>
    );
    case "other": return <Line mark="note" role="alert" action={another}>{check!.reason ?? "This folder can’t be used."}</Line>;
    case "running": {
      const team = check!.running_team!;
      return (
        <Line mark="note" role="alert" action={onAddAgent
          ? <Tooltip text="Or stop the running team first, from the team menu">{key("Add an agent", () => onAddAgent(team))}</Tooltip>
          : another}>
          A team already runs in this project
        </Line>
      );
    }
    case "uncommitted": return <UnsavedFiles preview={setup.preview!} choice={choice} onChoice={onFiles} />;
    case "private": return <PrivateFiles names={setup.preview!.private!} choice={choice} onChoice={onFiles} />;
    case "first": {
      const p = setup.preview!;
      const out = p.private?.length ?? 0;
      return (
        <Line links={<Toggle shown={all} onClick={() => setAll(!all)} />}
          action={<Tooltip text={`Saves ${files(p.files)} on the branch assieme/start. Your files stay as they are.`}>{key("Save and continue", () => saveThen(true))}</Tooltip>}
          open={all && <>
            <div className="folder-box" tabIndex={0} role="region" aria-label="Files in the first version">
              {[...p.sample, ...(p.files > p.sample.length ? [`and ${p.files - p.sample.length} more`] : [])].join("\n")}
            </div>
            {p.left_out.length > 0 && <p className="folder-foot">Left out: {p.left_out.join(", ")}</p>}
          </>}>
          {`No saved version yet.${out ? ` ${out} private ${out === 1 ? "file" : "files"} left out.` : ""}`}
        </Line>
      );
    }
  }
}
