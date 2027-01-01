import { useEffect, useState, type ReactNode } from "react";
import Musician from "../Musician";
import { guessSeat, useBand } from "../band";
import { listTeams, setSetting, setTeamDefaults, type Settings as Values, type TeamDefaults, type TeamListing } from "../bridge";
import { agentsCount, errorText, upperFirst } from "../format";
import { AGENT_KINDS, kindName } from "../kinds";
import { MoreMenu } from "../AgentPanelMenu";
import { Dropdown, Key, MenuItem, Sheet, TextField, Toggle } from "../ui";
import StopTeamSheet from "../StopTeamSheet";
import { Group, Head, Row, Section } from "./parts";

/** A team's musicians: each agent's own seat, as in the main window's list. */
function TeamBand({ team }: { team: TeamListing }) {
  const band = useBand(team.name);
  return (team.roles ?? []).map((role, i) => (
    <Musician key={`${role}${i}`} instrument={(band[role] ?? guessSeat(role)).musician} role={role} noDot
      state={team.asking?.includes(role) ? "asking" : team.working?.includes(role) ? "working" : "idle"} />
  ));
}

/** One line for a team: the most useful fact about it. A service older than this app does not say who works. */
export function teamLine(t: TeamListing): ReactNode {
  const n = agentsCount(t.agents);
  if (t.kind !== "assieme") return "Started outside Assieme. Stop it in its terminal.";
  if (t.host) return <>{n} on <code>{t.host}</code></>;
  if (t.need) return <>{n}, <span className="team-need">{t.need} {t.need === 1 ? "needs" : "need"} you</span></>;
  return t.working ? `${n}, ${t.working.length || "none"} working` : n;
}

const agentLine = (d?: TeamDefaults) => d?.agent || d?.model ? `${kindName(d.agent ?? "claude")}${d?.model ? `, ${(d.agent ?? "claude") === "claude" ? upperFirst(d.model) : d.model}` : ""}` : "Claude Code chooses the model";

/** Change… for the agent and model a new team starts with. */
function DefaultsSheet({ current, onClose, onSaved }: { current: TeamDefaults; onClose: () => void; onSaved: (v: Values) => void }) {
  const [draft, setDraft] = useState<TeamDefaults>(current);
  const [error, setError] = useState("");
  const agent = draft.agent ?? "claude";
  const save = async () => {
    try {
      onSaved(await setTeamDefaults(draft));
    } catch (e) {
      setError(errorText(e));
    }
  };
  return (
    <Sheet title="Coding agent and model" onClose={onClose}
      actions={<><Key onClick={onClose}>Cancel</Key><Key kind="primary" onClick={save}>Save</Key></>}>
      <div className="set-block">
        {/* Model names belong to one coding agent. */}
        <Dropdown label="Coding agent" value={agent} options={AGENT_KINDS.map((k) => ({ value: k.id, label: k.name }))}
          onChange={(to) => setDraft({ ...draft, agent: to, model: to === agent ? draft.model : null })} />
        <TextField mono label="Model" value={draft.model ?? ""} placeholder="The agent’s default"
          onChange={(model) => setDraft({ ...draft, model: model || null })} />
      </div>
      {error && <p className="set-error">{error}</p>}
    </Sheet>
  );
}

export function Teams({ values, onValues, onChangeGroups }: { values: Values | null; onValues: (v: Values) => void; onChangeGroups: () => void }) {
  const [teams, setTeams] = useState<TeamListing[] | null>(null);
  const [stopping, setStopping] = useState<TeamListing | null>(null);
  const [editing, setEditing] = useState(false);
  const [error, setError] = useState("");
  const load = () => listTeams().then((r) => setTeams(r.teams)).catch((e) => setError(String(e)));
  useEffect(() => { void load(); }, []);
  const showFound = (on: boolean) => {
    void setSetting("show_found_teams", on).then((v) => { onValues(v); setError(""); void load(); }).catch((e) => setError(String(e)));
  };
  const defaults = values?.defaults ?? { agent: null, model: null, level: null, container: false };
  return (
    <>
      <Head title="Teams">Every team Assieme can see.</Head>
      {teams && (teams.length ? (
        <div className="set-grid tiles">
          {teams.map((t) => (
            <div className="set-team" key={t.name}>
              <div className="set-band"><TeamBand team={t} /></div>
              <div className="set-team-foot">
                <div className="set-text"><code>{t.name}</code><span>{teamLine(t)}</span></div>
                {t.kind === "assieme" && (
                  <MoreMenu label={`More for ${t.name}`}>
                    <MenuItem detail="Its agents end. Their copies stay." onSelect={() => setStopping(t)}>Stop team…</MenuItem>
                  </MoreMenu>
                )}
              </div>
            </div>
          ))}
        </div>
      ) : <p className="set-empty">No teams are running.</p>)}
      <Section title="Agents started outside Assieme">
        <Group>
          <Row title="Show them as teams" sub="You can watch Claude Code and Codex sessions you started yourself.">
            <Toggle label="Show them as teams" checked={values?.show_found_teams === true} disabled={!values} onChange={showFound} />
          </Row>
          {values?.show_found_teams && (
            <Row title="Groups" sub="By project folder.">
              <Key size="sm" onClick={onChangeGroups}>Change the groups</Key>
            </Row>
          )}
        </Group>
      </Section>
      <Section title="Defaults for new teams">
        <Group>
          <Row title="Coding agent and model" sub={`${agentLine(values?.defaults)}.`}>
            <Key size="sm" disabled={!values} onClick={() => setEditing(true)}>Change model…</Key>
          </Row>
          <Row title="Tools" sub="Suggested for each role. Tools you install later are turned on." />
        </Group>
      </Section>
      {error && <p className="set-error">{error}</p>}
      {editing && <DefaultsSheet current={defaults} onClose={() => setEditing(false)} onSaved={(v) => { onValues(v); setEditing(false); }} />}
      {stopping && (
        <StopTeamSheet team={stopping.name} agents={stopping.agents} asking={stopping.asking ?? []}
          others={(teams ?? []).filter((t) => !t.host && t.name !== stopping.name).map((t) => t.name)}
          onStopped={() => void load()} onClose={() => setStopping(null)} />
      )}
    </>
  );
}
