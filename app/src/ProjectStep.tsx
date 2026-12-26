import { useEffect, useState } from "react";
import { folderCreate, pickFolder, pickNewFolder, projectsList, type ProjectEntry } from "./bridge";
import { keptWhen } from "./newTeamSteps";
import { RemoteProject } from "./RemoteMachine";
import { DropdownLabel, MenuButton, MenuDivider, MenuHeading, MenuItem } from "./ui";
import { errorText } from "./format";

export const shortPath = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");
export const base = (p: string) => p.split("/").filter(Boolean).pop() ?? p;

/** The machine and project chips in Task's field (Paper 4, 4c). The machine chip shows only when a remote machine is
 *  set up; choosing one turns the project into a path typed for that machine and hides bring-over (it reads this Mac
 *  only). The project chip's menu: recent projects, choose or make a folder, a launch script, bring a team over. */
export default function ProjectStep({ machines, machine, project, recent, onMachine, onUse, onScript, onBringOver, onError }: {
  machines: string[]; machine: string | null; project: string; recent: string[];
  onMachine: (m: string | null) => void; onUse: (path: string) => void; onScript: () => void; onBringOver: () => void;
  onError: (m: string) => void;
}) {
  const [typed, setTyped] = useState(project);
  // B3: folders opened recently, then git repositories in the home folder; the team presets' list until it answers.
  const [listed, setListed] = useState<ProjectEntry[] | null>(null);
  useEffect(() => {
    if (machine) return;
    let gone = false;
    Promise.resolve().then(projectsList).then((l) => !gone && setListed(l?.projects ?? null), () => {});
    return () => { gone = true; };
  }, [machine]);
  const entries = listed?.length ? listed.slice(0, 10) : recent.map((path) => ({ path, name: base(path), git: true, last_used: null }));
  const pick = async (f: () => Promise<string | null>, make = false) => {
    onError("");
    try {
      const p = await f();
      if (!p) return;
      if (make) await folderCreate(p);
      onUse(p);
    } catch (e) {
      onError(errorText(e));
    }
  };
  const machineChip = machines.length > 0 && (
    <span className="field-chip"><span className="mute">on</span><span className="ui-dropdown inline">
    <MenuButton className="ui-dropdown-field" width={240} ariaLabel={`Machine: ${machine ?? "This Mac"}`} label={<DropdownLabel>{machine ?? "This Mac"}</DropdownLabel>}>
      <MenuItem checked={machine === null} onSelect={() => onMachine(null)}>This Mac</MenuItem>
      {machines.map((m) => <MenuItem key={m} checked={machine === m} onSelect={() => onMachine(m)}>{m}</MenuItem>)}
    </MenuButton></span></span>
  );
  if (machine) return (
    <>
      {machineChip}
      <span className="field-chip remote">
        <span className="mute">in</span>
        <RemoteProject machine={machine} value={typed} onChange={setTyped} onDone={onUse} />
      </span>
    </>
  );
  return (
    <>
      {machineChip}
      <span className="field-chip">{project && <span className="mute">in</span>}<span className="ui-dropdown inline">
      <MenuButton className="ui-dropdown-field" width={350} ariaLabel={project ? `Project: ${base(project)}` : "Choose a project folder…"}
        label={<DropdownLabel>{project ? <code>{base(project)}</code> : "Choose a project folder…"}</DropdownLabel>}>
        {entries.length > 0 && <>
          <MenuHeading>Recent projects</MenuHeading>
          {entries.map((e) => (
            <MenuItem key={e.path} mono checked={e.path === project} hint={e.last_used ? keptWhen(Date.parse(e.last_used)).replace(/^on /, "") : undefined}
              onSelect={() => onUse(e.path)}>{e.name || base(e.path)}</MenuItem>
          ))}
          <MenuDivider />
        </>}
        <MenuItem onSelect={() => void pick(pickFolder)}>Choose a folder…</MenuItem>
        <MenuItem onSelect={() => void pick(pickNewFolder, true)}>New folder…</MenuItem>
        <MenuItem onSelect={onScript}>Choose a launch script…</MenuItem>
        <MenuDivider />
        <MenuItem onSelect={onBringOver}>Bring your team over from another tool</MenuItem>
      </MenuButton></span></span>
    </>
  );
}
