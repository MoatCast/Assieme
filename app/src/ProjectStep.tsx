import { useState } from "react";
import { folderCreate, pickFolder, pickNewFolder } from "./bridge";
import { RemoteProject } from "./RemoteMachine";
import { MenuButton, MenuDivider, MenuHeading, MenuItem } from "./ui";

export const shortPath = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");
export const base = (p: string) => p.split("/").filter(Boolean).pop() ?? p;
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** The machine and project chips in Task's field (Paper 4, 4c). The machine chip shows only when a remote machine is
 *  set up; choosing one turns the project into a path typed for that machine and hides bring-over (it reads this Mac
 *  only). The project chip's menu: recent projects, choose or make a folder, a launch script, bring a team over. */
export default function ProjectStep({ machines, machine, project, recent, onMachine, onUse, onScript, onBringOver, onError }: {
  machines: string[]; machine: string | null; project: string; recent: string[];
  onMachine: (m: string | null) => void; onUse: (path: string) => void; onScript: () => void; onBringOver: () => void;
  onError: (m: string) => void;
}) {
  const [typed, setTyped] = useState(project);
  const pick = async (f: () => Promise<string | null>, make = false) => {
    onError("");
    try {
      const p = await f();
      if (!p) return;
      if (make) await folderCreate(p);
      onUse(p);
    } catch (e) {
      onError(message(e));
    }
  };
  const machineChip = machines.length > 0 && (
    <MenuButton className="field-chip" width={240} ariaLabel={`Machine: ${machine ?? "This Mac"}`}
      label={<><span className="field-chip-pre mute">on</span><span>{machine ?? "This Mac"}</span><span className="caret">▾</span></>}>
      <MenuItem checked={machine === null} onSelect={() => onMachine(null)}>This Mac</MenuItem>
      {machines.map((m) => <MenuItem key={m} checked={machine === m} onSelect={() => onMachine(m)}>{m}</MenuItem>)}
    </MenuButton>
  );
  if (machine) return (
    <>
      {machineChip}
      <span className="field-chip remote">
        <span className="field-chip-pre">in</span>
        <RemoteProject machine={machine} value={typed} onChange={setTyped} onDone={onUse} />
      </span>
    </>
  );
  return (
    <>
      {machineChip}
      <MenuButton className="field-chip" width={350} ariaLabel={project ? `Project: ${base(project)}` : "Choose a project"}
        label={<><span className="field-chip-pre">in</span>{project ? <code>{base(project)}</code> : <span>a project</span>}<span className="caret">▾</span></>}>
        {recent.length > 0 && <>
          <MenuHeading>Recent projects</MenuHeading>
          {recent.slice(0, 5).map((p) => (
            <MenuItem key={p} mono checked={p === project} onSelect={() => onUse(p)}>{base(p)}</MenuItem>
          ))}
          <MenuDivider />
        </>}
        <MenuItem onSelect={() => void pick(pickFolder)}>Choose a folder…</MenuItem>
        <MenuItem onSelect={() => void pick(pickNewFolder, true)}>New folder…</MenuItem>
        <MenuItem onSelect={onScript}>Choose a launch script…</MenuItem>
        <MenuDivider />
        <MenuItem onSelect={onBringOver}><span>Bring your team over</span><span className="soft"> from another tool</span></MenuItem>
      </MenuButton>
    </>
  );
}
