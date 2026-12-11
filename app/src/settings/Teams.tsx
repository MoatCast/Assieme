import { useEffect, useState } from "react";
import Musician from "../Musician";
import { guessSeat } from "../band";
import { listTeams, setSetting, setTeamDefaults, stopTeam, type AgentKind, type Level, type Settings as Values, type TeamDefaults, type TeamListing } from "../bridge";
import { agentsCount, errorText } from "../format";
import { PLAIN_TEXT, Key, Segmented, Sheet, Toggle } from "../ui";
import { Head, Row } from "./parts";

/** One line for a team: where it started and who is on it. */
function teamLine(t: TeamListing) {
  const n = agentsCount(t.agents);
  if (t.host) return `On ${t.host}: ${t.agents === 1 ? "1 agent" : n} working`;
  if (t.kind !== "assieme") return `Started outside Assieme: ${n}`;
  return `Started in Assieme: ${n}`;
}

const DEFAULT_ROWS = {
  agent: (d?: TeamDefaults) => d?.agent || d?.model ? `${d?.agent ? KIND_NAMES[d.agent] : "Claude Code"}${d?.model ? `, ${d.model}` : ""}` : "Claude Code, Opus, high effort; reviewers use Sonnet",
  level: (d?: TeamDefaults) => (d?.level ? LEVEL_WORDS[d.level] : "Safe for agents that edit; Read only for reviewers and planners"),
};
const KIND_NAMES: Partial<Record<AgentKind, string>> = { claude: "Claude Code", codex: "Codex" };
const LEVEL_WORDS: Record<Level, string> = { safe: "Safe", "read-only": "Read only", trusted: "Trusted" };

/** Change… for the agent, model and permissions a new team starts with. */
function DefaultsSheet({ field, current, onClose, onSaved }: { field: "agent" | "level"; current: TeamDefaults; onClose: () => void; onSaved: (v: Values) => void }) {
  const [draft, setDraft] = useState<TeamDefaults>(current);
  const [error, setError] = useState("");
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
          <Segmented<"claude" | "codex"> label="Coding agent" value={draft.agent === "codex" ? "codex" : "claude"}
            options={[{ value: "claude", label: "Claude Code" }, { value: "codex", label: "Codex" }]} onChange={(agent) => setDraft({ ...draft, agent })} />
          <label className="set-text"><span>Model</span>
            <input {...PLAIN_TEXT} className="threshold" style={{ textAlign: "left", width: "100%" }} aria-label="Model" value={draft.model ?? ""} placeholder="The agent’s default"
              onChange={(e) => setDraft({ ...draft, model: e.target.value || null })} />
          </label>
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
  const [stoppingNow, setStoppingNow] = useState(false);
  const stop = async () => {
    setStoppingNow(true);
    try {
      await stopTeam(stopping!.name);
    } catch (e) {
      setError(String(e));
    }
    setStoppingNow(false);
    setStopping(null);
    void load();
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
                <span>{teamLine(t)}{t.need ? <> · <span className="team-need">{t.need} needs you</span></> : t.kind === "assieme" && !t.host && t.need === 0 ? ", all quiet" : null}</span>
              </div>
              <div className="team-band">
                {(t.roles ?? []).map((role, i) => <Musician key={`${role}${i}`} instrument={guessSeat(role).musician} state="idle" role={role} scale={1} noDot />)}
              </div>
              <span className="team-stop">
                {t.kind === "assieme" && !t.host && <Key size="sm" aria-label={`Stop ${t.name}`} onClick={() => setStopping(t)}>Stop…</Key>}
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
      <div className="set-block">
        <div className="set-sub">
          <h2>Defaults for new teams</h2>
          <p>Used by every new team. Set them here, or with “Set as default for new teams” while you set up a team.</p>
        </div>
        <div className="set-list">
          <div className="default-row"><span className="what">Coding agent and model</span><span className="is">{DEFAULT_ROWS.agent(values?.defaults)}</span>
            <Key size="sm" disabled={!values} onClick={() => setEditing("agent")}>Change…</Key></div>
          <div className="default-row"><span className="what">Permissions</span><span className="is">{DEFAULT_ROWS.level(values?.defaults)}</span>
            <Key size="sm" disabled={!values} onClick={() => setEditing("level")}>Change…</Key></div>
          <div className="default-row"><span className="what">Tools</span><span className="is">Each role’s suggested tools; tools you install later are turned on</span>
            <Key size="sm" disabled title="Set these while you set up a team">Change…</Key></div>
        </div>
      </div>
      {error && <p className="set-error">{error}</p>}
      {editing && <DefaultsSheet field={editing} current={defaults} onClose={() => setEditing(null)} onSaved={(v) => { onValues(v); setEditing(null); }} />}
      {stopping && (
        <Sheet title={`Stop ${stopping.name}?`} onClose={() => setStopping(null)}
          actions={<><Key onClick={() => setStopping(null)}>Keep it running</Key><Key kind="primary" disabled={stoppingNow} onClick={stop}>Stop the team</Key></>}>
          <p className="set-empty">This ends its {agentsCount(stopping.agents)} and anything they’re doing right now. Their copies and files stay, so no committed or saved work is lost.</p>
        </Sheet>
      )}
    </>
  );
}
