import { useEffect, useState } from "react";
import Musician from "../Musician";
import { guessSeat, useBand } from "../band";
import { listTeams, setSetting, setTeamDefaults, stopTeam, type Level, type Settings as Values, type TeamDefaults, type TeamListing } from "../bridge";
import { agentsCount, errorText, upperFirst } from "../format";
import { AGENT_KINDS, kindName } from "../kinds";
import { Dropdown, Key, Segmented, Sheet, TextField, Toggle } from "../ui";
import StopTeamSheet from "../StopTeamSheet";
import { Head, Row } from "./parts";

/** A team's musicians: each agent's own seat, as in the main window's list. */
function TeamBand({ team, roles }: { team: string; roles: string[] }) {
  const band = useBand(team);
  return roles.map((role, i) => <Musician key={`${role}${i}`} instrument={(band[role] ?? guessSeat(role)).musician} state="idle" role={role} noDot />);
}

/** One line for a team: where it started and who is on it. */
function teamLine(t: TeamListing) {
  const n = agentsCount(t.agents);
  if (t.host) return `On ${t.host}: ${n} working`;
  if (t.kind !== "assieme") return `Started outside Assieme: ${n}`;
  return `Started in Assieme: ${n}`;
}

const DEFAULT_ROWS = {
  agent: (d?: TeamDefaults) => d?.agent || d?.model ? `${kindName(d.agent ?? "claude")}${d?.model ? `, ${(d.agent ?? "claude") === "claude" ? upperFirst(d.model) : d.model}` : ""}` : "Claude Code chooses the model",
  level: (d?: TeamDefaults) => (d?.level ? LEVEL_WORDS[d.level] : "Safe for agents that edit; Read only for reviewers and planners"),
};
const QUEUE = "Full tests and builds on this Mac";
const LEVEL_WORDS: Record<Level, string> = { safe: "Safe", "read-only": "Read only", trusted: "Trusted", full: "Full control" };

/** Change… for the agent, model and permissions a new team starts with. */
function DefaultsSheet({ field, current, onClose, onSaved }: { field: "agent" | "level"; current: TeamDefaults; onClose: () => void; onSaved: (v: Values) => void }) {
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
    <Sheet title={field === "agent" ? "Coding agent and model" : "Permissions"} onClose={onClose}
      actions={<><Key onClick={onClose}>Cancel</Key><Key kind="primary" onClick={save}>Save</Key></>}>
      {field === "agent" ? (
        <div className="set-block">
          {/* Model names belong to one coding agent. */}
          <Dropdown label="Coding agent" value={agent} options={AGENT_KINDS.map((k) => ({ value: k.id, label: k.name }))}
            onChange={(to) => setDraft({ ...draft, agent: to, model: to === agent ? draft.model : null })} />
          <TextField mono label="Model" value={draft.model ?? ""} placeholder="The agent’s default"
            onChange={(model) => setDraft({ ...draft, model: model || null })} />
        </div>
      ) : (
        <Segmented<Level> label="Permissions" value={draft.level ?? "safe"}
          options={(Object.keys(LEVEL_WORDS) as Level[]).map((value) => ({ value, label: LEVEL_WORDS[value] }))} onChange={(level) => setDraft({ ...draft, level })} />
      )}
      {error && <p className="set-error">{error}</p>}
    </Sheet>
  );
}

export function Teams({ values, onValues, onChangeGroups }: { values: Values | null; onValues: (v: Values) => void; onChangeGroups: () => void }) {
  const [teams, setTeams] = useState<TeamListing[] | null>(null);
  const [stopping, setStopping] = useState<TeamListing | null>(null);
  const [editing, setEditing] = useState<"agent" | "level" | null>(null);
  const [error, setError] = useState("");
  const load = () => listTeams().then((r) => setTeams(r.teams)).catch((e) => setError(String(e)));
  useEffect(() => { void load(); }, []);
  const showFound = (on: boolean) => {
    void setSetting("show_found_teams", on).then((v) => { onValues(v); setError(""); void load(); }).catch((e) => setError(String(e)));
  };
  const defaults = values?.defaults ?? { agent: null, model: null, level: null, container: false };
  return (
    <>
      <Head title="Teams">Every team Assieme can see. Stopping a team ends its agents; their copies stay.</Head>
      {teams && (teams.length ? (
        <div className="set-list">
          {teams.map((t) => (
            <div className="team-row" key={t.name}>
              <div className="set-text">
                <b>{t.name}</b>
                <span>{teamLine(t)}{t.need ? <> · <span className="team-need">{t.need} needs you</span></> : null}</span>
              </div>
              <div className="team-band">
                <TeamBand team={t.name} roles={t.roles ?? []} />
              </div>
              <span className="team-stop">
                {t.kind === "assieme" ? <Key size="sm" aria-label={`Stop ${t.name}`} onClick={() => setStopping(t)}>Stop team…</Key>
                  : <span className="outside">Started outside Assieme: stop it in its terminal</span>}
              </span>
            </div>
          ))}
        </div>
      ) : <p className="set-empty">No teams are running.</p>)}
      <div className="set-list">
        <Row title="Show agents started outside Assieme" sub="Claude Code and Codex sessions you started yourself appear as teams you can watch.">
          <Toggle label="Show agents started outside Assieme" checked={values?.show_found_teams === true} disabled={!values} onChange={showFound} />
        </Row>
      </div>
      {values?.show_found_teams && <div className="note-row">
        <span className="grow">Agents you started yourself are grouped by project folder.</span>
        <Key size="sm" onClick={onChangeGroups}>Change the groups</Key>
      </div>}
      <div className="set-list">
        <Row title={QUEUE} sub="All teams share one queue. After 9 minutes a waiting job starts anyway. Works for Claude Code and Codex; other agents are asked to wait.">
          <Segmented<"0" | "1" | "2"> size="sm" label={QUEUE} disabled={!values} value={`${values?.heavy_jobs ?? 1}`}
            options={[{ value: "1", label: "One at a time" }, { value: "2", label: "Two" }, { value: "0", label: "No limit" }]}
            onChange={(n) => void setSetting("heavy_jobs", Number(n)).then((v) => { onValues(v); setError(""); }).catch((e) => setError(errorText(e)))} />
        </Row>
      </div>
      <div className="set-block">
        <div className="set-sub small">
          <h2>Defaults for new teams</h2>
          <p>Used by every new team. Set them here, or with “Set as default for new teams” while you set up a team.</p>
        </div>
        <div className="set-list">
          <div className="default-row"><span className="what">Coding agent and model</span><span className="is">{DEFAULT_ROWS.agent(values?.defaults)}</span>
            <Key size="sm" disabled={!values} onClick={() => setEditing("agent")}>Change model…</Key></div>
          <div className="default-row"><span className="what">Permissions</span><span className="is">{DEFAULT_ROWS.level(values?.defaults)}</span>
            <Key size="sm" disabled={!values} onClick={() => setEditing("level")}>Change permissions…</Key></div>
          <div className="default-row"><span className="what">Tools</span><span className="is">Each role’s suggested tools; tools you install later are turned on</span></div>
        </div>
      </div>
      {error && <p className="set-error">{error}</p>}
      {editing && <DefaultsSheet field={editing} current={defaults} onClose={() => setEditing(null)} onSaved={(v) => { onValues(v); setEditing(null); }} />}
      {stopping && (
        <StopTeamSheet team={stopping.name} agents={stopping.agents} asking={stopping.asking ?? []}
          others={(teams ?? []).filter((t) => !t.host && t.name !== stopping.name).map((t) => t.name)}
          stop={async () => { await stopTeam(stopping.name); setStopping(null); void load(); }} onClose={() => setStopping(null)} />
      )}
    </>
  );
}
