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
export default function RoleMoreSheet({ role, roles, ownJob, musician, project, onEdit, onBrief, onInstructions, onClose, onToolPicker, onRemove, ...menus }: {
  role: RoleDraft; roles: RoleDraft[]; musician: Instrument; project: string;
  /** Its job is not one a role or preset comes with. */
  ownJob: boolean;
  onEdit: (c: Partial<RoleDraft>) => void; onBrief: () => void; onInstructions: () => void; onClose: () => void; onToolPicker: () => void;
  /** Left out for the team's last agent. */
  onRemove?: () => void;
} & Pick<MenuProps, "installed" | "models" | "tools" | "listKey" | "onInstall" | "onDefaults">) {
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
  const p: MenuProps = { ...menus, roles, changed: [], onEdit: (_, c) => onEdit(c), onToolPicker };
  const parents = roles.filter((r) => r.name !== role.name).map((r) => r.name);
  return (
    <SidePanel title={<span className="mono">{role.name}</span>} icon={<Musician instrument={musician} state="idle" role={role.name} noDot />}
      subtitle={<>{kind}: {jobLine(role.job, roles)}</>} onClose={onClose}
      footer={<><span className="more-applies">{withCode(`Applies to \`${role.name}\` on this team only.`)}</span><Key kind="primary" onClick={onClose}>Done</Key></>}>
      <dl className="more-rows">
        <div><dt>Coding agent</dt><dd><AgentMenu i={at} p={p} /></dd></div>
        <div><dt>Tools</dt><dd><ToolsButton i={at} p={p} /></dd></div>
        <div><dt>Its job</dt><dd className="more-line"><span>{(ownJob && role.job.trim()) || "Same as the team’s task"}</span><TextAction onClick={onBrief}>Change…</TextAction></dd></div>
        <div><dt>Instructions</dt><dd>
          <p className="more-brief">{role.brief || "None yet."}</p>
          <span className="more-actions">
            <IconButton icon="edit" aria-label="Edit the instructions" onClick={onInstructions} />
            <TextAction disabled={improving} onClick={() => void improve()}>{improving ? `Improving with ${kind}…` : `Improve with ${kind}`}</TextAction>
          </span>
          {error && <p className="row-error" role="alert">{error}</p>}
        </dd></div>
        <div><dt>Files it owns</dt><dd className="soft">{role.owns?.length ? role.owns.join(", ") : "None"}</dd></div>
        <div><dt>Reports to</dt><dd>
          <Dropdown size="inline" label={`${role.name} reports to`} value={role.parent ?? ""}
            options={[{ value: "", label: "You" }, ...parents.map((n) => ({ value: n, label: <code>{n}</code> }))]}
            onChange={(v) => onEdit({ parent: v || null })} />
        </dd></div>
        <div><dt>Runs in</dt><dd className="more-runs">
          <div className="more-line top">
            <span className="tools-two"><span>Run in a container</span>
              <small>{canContain(role.agent) ? withCode(`\`${role.name}\` sees only its copy of \`${name}\`. Needs Docker Desktop, about 1.5 GB.`) : `${kind} can’t run in a container.`}</small></span>
            {(canContain(role.agent) || role.container) && <Toggle label="Run in a container" checked={!!role.container} onChange={(on) => onEdit({ container: on, ...(on ? {} : { share_signin: false }) })} />}
          </div>
          {role.container && docker && !docker.tool && (
            <span><TextAction onClick={() => void openLink(GET_DOCKER)}>Install Docker Desktop…</TextAction></span>
          )}
          {role.container && canShareSignin(role.agent) && (
            <div className="more-line top">
              <span className="tools-two"><span>{`Let it use my ${kind} sign-in`}</span>
                <small>{`The container gets your ${kind} sign-in, read only, so the agent doesn’t sign in again. Leave it off to keep your sign-in outside the container.`}</small></span>
              <Toggle label={`Let it use my ${kind} sign-in`} checked={!!role.share_signin} onChange={(on) => onEdit({ share_signin: on })} />
            </div>
          )}
        </dd></div>
      </dl>
      {onRemove && <div className="more-remove"><TextAction align="start" onClick={onRemove}>Remove from team</TextAction></div>}
    </SidePanel>
  );
}
