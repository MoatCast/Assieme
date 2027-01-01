import { useState } from "react";
import { improveBrief, openLink, type RoleDraft } from "./bridge";
import { GET_DOCKER, useContainer } from "./container";
import { canContain, canShareSignin, kindName } from "./kinds";
import Musician from "./Musician";
import type { Instrument } from "./instruments";
import { AgentMenu, jobLine, ToolsButton, type MenuProps } from "./EditAgents";
import { Dropdown, IconButton, Key, SidePanel, TextAction, Toggle, withCode } from "./ui";
import { errorText } from "./format";

/** More › for one agent (Paper 5b): its coding agent, tools, job, instructions, files, who it reports to and where it runs. Changes apply
 *  as they are made, to this agent on this team only. */
export default function RoleMoreSheet({ role, roles, ownJob, musician, project, onEdit, onBrief, onInstructions, onClose, onRemove, ...menus }: {
  role: RoleDraft; roles: RoleDraft[]; musician: Instrument; project: string;
  /** Its job is not one a role or preset comes with. */
  ownJob: boolean;
  onEdit: (c: Partial<RoleDraft>) => void; onBrief: () => void; onInstructions: () => void; onClose: () => void;
  /** Left out for the team's last agent. */
  onRemove?: () => void;
} & Pick<MenuProps, "installed" | "models" | "tools" | "listKey" | "onInstall" | "suggested" | "onDefaults">) {
  const [improving, setImproving] = useState(false);
  const [error, setError] = useState("");
  const docker = useContainer(!!role.container, role.agent);
  const kind = kindName(role.agent);
  const name = project.split("/").filter(Boolean).pop() ?? project;
  const improve = async () => {
    setImproving(true);
    setError("");
    try {
      onEdit({ brief: (await improveBrief(project, role)).brief });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setImproving(false);
    }
  };
  const at = roles.indexOf(role);
  const p: MenuProps = { ...menus, roles, changed: [], onEdit: (_, c) => onEdit(c) };
  const parents = roles.filter((r) => r.name !== role.name).map((r) => r.name);
  return (
    <SidePanel title={<span className="mono">{role.name}</span>} icon={<Musician instrument={musician} state="idle" role={role.name} noDot />}
      subtitle={jobLine(role.job, roles, true)} onClose={onClose}
      footer={<>
        {onRemove && <span className="more-remove"><TextAction align="start" onClick={onRemove}>Remove from team</TextAction></span>}
        <Key kind="primary" onClick={onClose}>Done</Key>
      </>}>
      <dl className="more-rows">
        <div><dt>Coding agent</dt><dd><AgentMenu i={at} p={p} /></dd></div>
        <div><dt>Tools</dt><dd><ToolsButton i={at} p={p} /></dd></div>
        <div><dt>Reports to</dt><dd>
          <Dropdown size="inline" label={`${role.name} reports to`} value={role.parent ?? ""}
            options={[{ value: "", label: "You" }, ...parents.map((n) => ({ value: n, label: <code>{n}</code> }))]}
            onChange={(v) => onEdit({ parent: v || null })} />
        </dd></div>
        <div><dt>Its job</dt>
          <dd><IconButton icon="edit" aria-label={`Change what ${role.name} works on`} onClick={onBrief} /></dd>
          <dd className="under">{(ownJob && role.job.trim()) || "Same as the team’s task"}</dd>
        </div>
        <div><dt>Instructions</dt>
          <dd>
            <TextAction size="sm" disabled={improving} onClick={() => void improve()}>{improving ? `Improving with ${kind}…` : `Improve with ${kind}`}</TextAction>
            <IconButton icon="edit" aria-label="Edit the instructions" onClick={onInstructions} />
          </dd>
          <dd className="under">
            <span className="more-brief">{role.brief || "None yet."}</span>
            {error && <span className="row-error" role="alert">{error}</span>}
          </dd>
        </div>
        <div><dt>Run in a container</dt>
          {(canContain(role.agent) || role.container) && <dd><Toggle label="Run in a container" checked={!!role.container} onChange={(on) => onEdit({ container: on, ...(on ? {} : { share_signin: false }) })} /></dd>}
          <dd className="under">
            <span>{canContain(role.agent) ? withCode(`\`${role.name}\` sees only its copy of \`${name}\`.`) : `${kind} can’t run in a container.`}</span>
            {role.container && docker && !docker.tool && (
              <span className="more-line"><span>Needs Docker Desktop, about 1.5 GB.</span>
                <TextAction size="sm" align="end" onClick={() => void openLink(GET_DOCKER)}>Install…</TextAction></span>
            )}
          </dd>
        </div>
        {role.container && canShareSignin(role.agent) && (
          <div><dt>{`Let it use my ${kind} sign-in`}</dt>
            <dd><Toggle label={`Let it use my ${kind} sign-in`} checked={!!role.share_signin} onChange={(on) => onEdit({ share_signin: on })} /></dd>
            <dd className="under">When on, the container gets your sign-in, read only.</dd>
          </div>
        )}
      </dl>
    </SidePanel>
  );
}
