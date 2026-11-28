import { useEffect, useState } from "react";
import { containerStatus, improveBrief, openLink, type ContainerState, type RoleDraft } from "./bridge";
import { kindName } from "./kinds";
import Musician from "./Musician";
import type { Instrument } from "./musicians.gen";
import { jobPhrase } from "./newTeamSteps";
import { Key, MenuButton, MenuItem, SidePanel, TextAction, Toggle } from "./ui";

export const GET_DOCKER = "https://docs.docker.com/desktop/setup/install/mac-install/";
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Whether Docker Desktop (or Apple's container tool) is on this Mac, for agents that run in a container. */
export function useContainer(on: boolean, agent: RoleDraft["agent"]) {
  const [state, setState] = useState<ContainerState | null>(null);
  useEffect(() => {
    if (!on) return setState(null);
    let gone = false;
    Promise.resolve(containerStatus(agent)).then((s) => { if (!gone) setState(s ?? null); }, () => {});
    return () => { gone = true; };
  }, [on, agent]);
  return state;
}

/** More › for one agent (Paper 5b): its job, instructions, files, who it reports to and where it runs. Changes apply
 *  as they are made, to this agent on this team only. */
export default function AgentMore({ role, roles, musician, project, onEdit, onBrief, onClose }: {
  role: RoleDraft; roles: RoleDraft[]; musician: Instrument; project: string;
  onEdit: (c: Partial<RoleDraft>) => void; onBrief: () => void; onClose: () => void;
}) {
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
      setError(message(e));
    } finally {
      setImproving(false);
    }
  };
  const parents = roles.filter((r) => r.name !== role.name).map((r) => r.name);
  return (
    <SidePanel title={<span className="more-title"><Musician instrument={musician} state="idle" role={role.name} scale={1} noDot /><code>{role.name}</code></span>}
      subtitle={`${kind}: ${jobPhrase(role.job)}`} onClose={onClose}
      footer={<><span className="more-applies">{`Applies to ${role.name} on this team only.`}</span><Key kind="primary" onClick={onClose}>Done</Key></>}>
      <dl className="more-rows">
        <div><dt>Its job</dt><dd className="more-line"><span>Same as the team’s task</span><TextAction onClick={onBrief}>Change…</TextAction></dd></div>
        <div><dt>Instructions</dt><dd>
          <p className="more-brief">{role.brief || "None yet."}</p>
          <span className="more-actions">
            <TextAction onClick={onBrief}>Edit</TextAction>
            <TextAction disabled={improving} onClick={() => void improve()}>{improving ? `Improving with ${kind}…` : `Improve with ${kind}`}</TextAction>
          </span>
          {error && <p className="row-error" role="alert">{error}</p>}
        </dd></div>
        <div><dt>Files it owns</dt><dd className="soft">{role.owns?.length ? role.owns.join(", ") : "None"}</dd></div>
        <div><dt>Reports to</dt><dd>
          <MenuButton className="plain-menu" width={240} label={<>{role.parent ?? "You"}<span className="caret"> ▾</span></>} ariaLabel={`${role.name} reports to ${role.parent ?? "you"}`}>
            <MenuItem checked={!role.parent} onSelect={() => onEdit({ parent: null })}>You</MenuItem>
            {parents.map((n) => <MenuItem key={n} mono checked={role.parent === n} onSelect={() => onEdit({ parent: n })}>{n}</MenuItem>)}
          </MenuButton>
        </dd></div>
        <div><dt>Runs in</dt><dd className="more-runs">
          <div className="more-line top">
            <span className="tools-two"><span>Run in a container</span>
              <small>{`${role.name} sees only its copy of ${name}. Needs Docker Desktop, about 1.5 GB.`}</small></span>
            <Toggle label="Run in a container" checked={!!role.container} onChange={(on) => onEdit({ container: on, ...(on ? {} : { share_signin: false }) })} />
          </div>
          {role.container && docker && !docker.tool && (
            <span className="tools-two">
              <TextAction onClick={() => void openLink(GET_DOCKER)}>Install Docker Desktop…</TextAction>
              <small>{`${role.name} can start after Docker Desktop is installed.`}</small>
            </span>
          )}
          {role.container && (
            <label className="more-check">
              <input type="checkbox" checked={!!role.share_signin} onChange={(e) => onEdit({ share_signin: e.target.checked })} />
              <span className="tools-two"><b>{`Let it use my ${kind} sign-in`}</b>
                <small>{`The container gets your ${kind} sign-in, read only, so the agent doesn’t sign in again. Leave it off to keep your sign-in outside the container.`}</small></span>
            </label>
          )}
        </dd></div>
      </dl>
    </SidePanel>
  );
}
