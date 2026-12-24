import { useEffect, useRef, useState } from "react";
import { folderPreview, folderSave, type FolderPreview, type ProjectCheck } from "./bridge";
import { folderPreviewOn, folderSaveOn } from "./remote";
import type { FileChoice } from "./newTeamHooks";
import { Checkbox, Key, TextAction } from "./ui";
import { errorText } from "./format";

const files = (n: number) => (n === 1 ? "1 file" : `${n} files`);
const NAMES = 2;

export type FolderSetupState = { preview: FolderPreview | null; error: string; busy: boolean;
  save: () => Promise<boolean>; retry: () => void };

/** A first saved version (or a new one) for the chosen folder. `folderSave` picks the right commit itself.
 *  `load`: what the note shows of the folder, looked through anew when it changes; false looks at nothing. */
export function useFolderSetup(project: string, machine?: string, load: string | boolean = true): FolderSetupState {
  const [preview, setPreview] = useState<FolderPreview | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const shown = useRef(project); // a slow answer for an earlier folder never lands
  shown.current = project;
  const look = () => {
    const p = project;
    setPreview(null);
    setError("");
    (machine ? folderPreviewOn(p, machine) : folderPreview(p)).then(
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
  name: string; check: ProjectCheck | null; error: string; setup: FolderSetupState;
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
  if (check.uncommitted) return setup.error ? "failed" : !setup.preview ? "looking" : setup.preview.files ? "uncommitted" : null;
  return null;
}

function Note({ warm, lead, rest, action, detail }: { warm?: boolean; lead: string; rest?: string; action?: React.ReactNode; detail?: string }) {
  return (
    <div className={`folder-note${warm ? " warm" : ""}`} role={warm ? "alert" : "status"}>
      <div className="folder-note-text">
        <span><strong>{lead}</strong>{rest}</span>
        {detail && <span className="folder-note-detail">Details: <code>{detail}</code></span>}
      </div>
      {action}
    </div>
  );
}

/** The folder's unsaved files (Paper 4b, 4g): included unless the person leaves some or all of them out. Continue stays on. */
function UnsavedFiles({ preview: p, choice, onChoice }: { preview: FolderPreview; choice: FileChoice; onChoice: (c: FileChoice) => void }) {
  const [shown, setShown] = useState(false);
  const n = p.files - choice.without.length + choice.private.length;
  const included = choice.include && n > 0;
  const say = (count: number, left: string) => `${count} unsaved ${count === 1 ? "file is" : "files are"} ${left}`;
  const flip = (list: string[], name: string) => (list.includes(name) ? list.filter((x) => x !== name) : [...list, name]);
  return (
    <div className="folder-note unsaved">
      <div className="folder-note-row">
        <span role="status">{included ? <><strong>{say(n, "included,")}</strong> so agents see your latest work.</>
          : <><strong>{say(p.files, "left out.")}</strong> Agents start from the last saved version.</>}</span>
        <div className="folder-note-links">
          {choice.include && <TextAction size="sm" aria-expanded={shown} onClick={() => setShown(!shown)}>{shown ? "Hide files" : "Show files"}</TextAction>}
          {!included ? <TextAction size="sm" align="end" onClick={() => onChoice({ ...choice, include: true, without: [] })}>Include them</TextAction>
            : !p.first && <TextAction size="sm" align="end" onClick={() => onChoice({ ...choice, include: false })}>Leave them out</TextAction>}
        </div>
      </div>
      {shown && choice.include && <>
        <div className="folder-files" role="group" aria-label="Unsaved files">
          {p.sample.map((name) => (
            <Checkbox key={name} checked={!choice.without.includes(name)} onChange={() => onChoice({ ...choice, without: flip(choice.without, name) })}>
              <code>{name}</code></Checkbox>
          ))}
          {p.files > p.sample.length && <span>{`and ${p.files - p.sample.length} more`}</span>}
          {p.private?.map((name) => (
            <div className="folder-private" key={name}>
              <Checkbox checked={choice.private.includes(name)} onChange={() => onChoice({ ...choice, private: flip(choice.private, name) })}>
                <code>{name}</code></Checkbox>
              {!choice.private.includes(name) && <span>Left out: looks private</span>}
            </div>
          ))}
        </div>
        <span>Saved on a separate branch, <code>assieme/start</code>. Your branch and files stay as they are.</span>
      </>}
    </div>
  );
}

/** One note under the task field for a folder that needs something (Paper 4b), with its one action. */
export default function FolderNote({ name, check, error, setup, onChoose, onInstallTools, onSaved, files: choice, onFiles, onAddAgent }: FolderNoteProps) {
  const [all, setAll] = useState(false);
  const state = folderState(check, setup, error);
  const saveThen = (goOn: boolean) => void setup.save().then((ok) => ok && onSaved(goOn));
  const saveHere = () => saveThen(false);
  const small = (label: string, act: () => void) => <Key kind="primary" size="sm" disabled={setup.busy} onClick={act}>{label}</Key>;
  switch (state) {
    case null: return null;
    case "checking": case "looking": return <p className="folder-checking" role="status">Checking this folder…</p>;
    case "error": return <Note warm lead={error} action={small("Choose another folder", onChoose)} />;
    case "large": return <Note warm lead="This folder is too large to copy for each agent." rest=" Choose the project folder inside it."
      action={small("Choose another folder", onChoose)} />;
    case "empty": return <Note lead="This folder is empty." rest=" Assieme starts a project in it, so agents have somewhere to work."
      action={small("Start project", saveHere)} />;
    case "tools": return <Note lead="Apple’s developer tools are needed for this folder." rest=" Assieme checks the folder again once they’re installed."
      action={small("Install developer tools", onInstallTools)} />;
    case "failed": return <Note warm lead="Setting up the folder didn’t work." rest=" Your files stay as they are." detail={setup.error}
      action={small("Try again", setup.preview ? saveHere : setup.retry)} />;
    case "other": return <Note warm lead={check!.reason ?? "This folder can’t be used."} action={small("Choose another folder", onChoose)} />;
    case "running": {
      const t = check!.running_team!;
      return <Note warm lead={`This project already has a running team: ${t}.`}
        rest={onAddAgent ? " Add an agent to it, or stop it first from the team menu." : " Stop it first from the team menu."}
        action={onAddAgent ? small(`Add an agent to ${t}`, () => onAddAgent(t)) : small("Choose another folder", onChoose)} />;
    }
    case "uncommitted": return <UnsavedFiles preview={setup.preview!} choice={choice} onChoice={onFiles} />;
    case "first": {
      const p = setup.preview!;
      const out = p.left_out;
      return (
        <div className="folder-note large first" role="status">
          <div className="folder-note-row">
            <div className="folder-note-text">
              <strong className="folder-note-title"><code>{name}</code> has no saved version yet</strong>
              <span>Agents start from a saved version of your project, so Assieme saves one on a separate branch, <code>assieme/start</code>. Your files stay as they are.</span>
            </div>
            <Key kind="primary" disabled={setup.busy} onClick={() => saveThen(true)}>Save and continue</Key>
          </div>
          <div className="folder-note-files">
            <span>{`${files(p.files)}.`}{out.length > 0 && <> Left out: {out.slice(0, NAMES).map((n, i) => <span key={n}>{i ? ", " : ""}<code>{n}</code></span>)}
              {out.length > NAMES ? ` and ${out.length - NAMES} more` : ""}.</>}{" "}
              <TextAction size="sm" onClick={() => setAll(!all)}>{all ? "Hide files" : "Show all files"}</TextAction></span>
            <span className="mute">Uses git to save the version.</span>
          </div>
          {all && (
            <div className="folder-box" tabIndex={0} role="region" aria-label="Files in the first version">
              {[...p.sample, ...(p.files > p.sample.length ? [`and ${p.files - p.sample.length} more`] : [])].join("\n")}
            </div>
          )}
        </div>
      );
    }
  }
}
