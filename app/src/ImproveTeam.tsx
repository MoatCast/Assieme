import { useEffect, useState } from "react";
import { agentHint, fieldOf, listTeams, setSetting, teamBringIn, teamImprove, type Finding, type FoundAgent, type Improvement, type Settings, type TeamListing } from "./bridge";
import { CheckRow, Key, Sheet, StatusMark, TextAction } from "./ui";
import { guessSeat } from "./band";
import Musician from "./Musician";
import { names } from "./StopTeamSheet";
import "./ImproveTeam.css";
import { agentsCount, andList, errorText } from "./format";

const RESTART = "This needs a restart, so Assieme won’t change it while they work.";
const AGAIN = "The same agents start again in Assieme, each in its own copy and with the team rules you have on.";

function InPlace({ items }: { items: string[] }) {
  return items.length ? <CheckRow state="done">Already in place: {items.join(", ")}.</CheckRow> : null;
}

/** The row's detail when its key only explains: why it isn't applied here, and what to do instead. */
function ReviewBox() {
  return <p>Assieme leaves your rules and briefs as they are. Change them where the agent reads them; it picks them up at its next start.</p>;
}

/** "Bring notes into Assieme?" (Paper "Improve this team: states"): the same agents start again in Assieme. Return and Escape both
 *  keep them as they are, so the one key that changes anything is chosen with the pointer or Tab. */
function BringIn({ team, agents, roles, onKeep, onBrought }: { team: string; agents: number; roles: string[]; onKeep: () => void; onBrought: () => void }) {
  const one = agents === 1;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const bring = async () => {
    setBusy(true);
    setError("");
    try {
      await teamBringIn(team);
      onBrought();
    } catch (e) {
      setError(fieldOf(e).message);
      setBusy(false);
    }
  };
  return (
    <Sheet title={<>Bring <code>{team}</code> into Assieme?</>} size="sm" onClose={onKeep}
      actions={<>
        <Key disabled={busy} onClick={() => void bring()}>{one ? "Bring 1 agent in" : `Bring ${agents} agents in`}</Key>
        <Key kind="primary" onClick={onKeep}>{one ? "Keep it as it is" : "Keep them as they are"}</Key>
      </>}>
      <div className="improve-confirm" onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); onKeep(); } }}>
        <p>{roles.length ? names(roles) : one ? "The agent" : "The agents"} {one ? "moves" : "move"} into Assieme, {one ? "in its" : "each in its"} own copy and with the team rules you have on. {one ? "Its conversation" : "Their conversations"} and unsaved edits come along.</p>
        <p>{one ? "The old session stops once the new agent runs. If Assieme can’t tell which session it is" : "Each old session stops once its new agent runs. If Assieme can’t tell which session is the old one"}, it leaves it running and tells you.</p>
        {error && <p className="improve-error" role="alert">{error}</p>}
      </div>
    </Sheet>
  );
}

/** "An agent doesn't have the team rules" (Paper "Improve this team: states"): Assieme sends the rules as the agent's next message.
 *  `told`: who has them already, so sending again goes only to the rest. */
function SendRules({ team, f, told, onTold, onClose, onSent }: {
  team: string; f: Finding; told: string[]; onTold: (roles: string[]) => void; onClose: () => void; onSent: () => void;
}) {
  const [all, setAll] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const rules = f.copy!.split("\n").slice(1).filter(Boolean);
  const n = rules.length;
  const who = f.to.filter((role) => !told.includes(role));
  const send = async () => {
    setBusy(true);
    setError("");
    const got = [...told];
    const failed: string[] = [];
    for (const role of who) {
      try {
        await agentHint(team, role, f.copy!);
        got.push(role);
        onTold([...got]);
      } catch (e) {
        failed.push(`Not sent to ${role}: ${fieldOf(e).message}`);
      }
    }
    if (!failed.length) return onSent();
    setError([got.length ? `Sent to ${andList(got)}.` : "", ...failed].filter(Boolean).join(" "));
    setBusy(false);
  };
  return (
    <Sheet size="sm" onClose={onClose}
      title={<>{who.length > 1 ? "Some agents don’t have the team rules" : "An agent doesn’t have the team rules"}
        <span className="improve-sub"><code>{andList(who)}</code> in <code>{team}</code> started outside Assieme and {who.length > 1 ? "don’t" : "doesn’t"} have the team rules.</span></>}
      actions={<>
        <TextAction onClick={onClose}>Not now</TextAction>
        <Key onClick={() => void navigator.clipboard.writeText(f.copy!).then(() => setCopied(true))}>{copied ? "Copied" : "Copy the rules"}</Key>
        {who.length > 0 && <Key kind="primary" disabled={busy} onClick={() => void send()}>{who.length === 1 ? `Send to ${who[0]}` : `Send to ${who.length} agents`}</Key>}
      </>}>
      <div className="improve-confirm">
        <p>Assieme can send the {n} team {n === 1 ? "rule" : "rules"} to {who.map((w, i) => <span key={w}>{i > 0 && ", "}<code>{w}</code></span>)} as {who.length === 1 ? "its" : "their"} next message.{n > 3 && !all ? " The first three:" : ""}</p>
        <pre className="improve-code">{(all ? rules : rules.slice(0, 3)).join("\n")}</pre>
        {n > 3 && <TextAction size="sm" className="improve-left" onClick={() => setAll(!all)}>{all ? "Show the first three" : `Show all ${n} rules`}</TextAction>}
        {error && <p className="improve-error" role="alert">{error}</p>}
      </div>
    </Sheet>
  );
}

/** Improve this team: a team started outside Assieme against the recommended setup. Paper "Improve this team: review open,
 *  one applied" and "Improve this team: states". Each row's key is labelled by what it does (`Finding.action`). `outside`: Settings › Teams shows agents
 *  started outside Assieme; while it doesn't, the service looks for none. */
export default function ImproveTeam({ onClose, outside, onValues }: { onClose: () => void; outside: boolean; onValues: (v: Settings) => void }) {
  const [teams, setTeams] = useState<TeamListing[] | null>(null);
  const [agents, setAgents] = useState<FoundAgent[]>([]);
  const [team, setTeam] = useState<string | null>(null);
  const [got, setGot] = useState<Improvement | null>(null);
  const [handled, setHandled] = useState<Record<string, string>>({}); // by finding: "Brought in", "Sent"
  const [open, setOpen] = useState<string[]>([]);
  const [hidden, setHidden] = useState<string[]>([]);
  const [bringing, setBringing] = useState<Finding | null>(null);
  const [rules, setRules] = useState<Finding | null>(null);
  const [told, setTold] = useState<Record<string, string[]>>({}); // by finding: a Send that reached only some agents
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const check = (name: string) => {
    setTeam(name);
    setError("");
    void teamImprove(name).then(setGot).catch((e) => setError(String(e)));
  };
  useEffect(() => {
    void listTeams().then((r) => {
      const found = r.teams.filter((t) => t.kind === "found");
      setTeams(found);
      setAgents(r.found_agents);
      if (found.length === 1) check(found[0].name);
    }).catch((e) => setError(String(e)));
  }, [outside]);
  const showOutside = async () => {
    setBusy(true);
    setError("");
    try {
      const values = await setSetting("show_found_teams", true);
      setTeams(null);
      onValues(values); // `outside` changes with it, and the teams are read again
    } catch (e) {
      setError(errorText(e));
    }
    setBusy(false);
  };

  const act = (f: Finding) => {
    if (f.copy) setRules(f);
    else if (f.restart) setBringing(f);
    else setOpen((o) => (o.includes(f.id) ? o.filter((x) => x !== f.id) : [...o, f.id]));
  };
  const [again, setAgain] = useState(false); // checked after an improvement, and none is left
  const done = (fs: Finding[], how: string) => {
    void teamImprove(got!.team).then((r) => { if (!r.findings.length) { setGot(r); setAgain(true); } }, () => {}); // the rows stay as they are
    setHandled((h) => ({ ...h, ...Object.fromEntries(fs.map((f) => [f.id, how])) }));
    setBringing(null);
    setRules(null);
  };

  const applied = got?.findings.filter((f) => handled[f.id]).length ?? 0;
  const rolesOf = (t: string) => agents.filter((a) => a.group === t).map((a) => a.name);
  const err = error && <p className="improve-error" role="alert">{error}</p>;
  const named = (t: string) => <code>{t}</code>;

  if (teams && !team)
    return teams.length ? (
      <Sheet title="Choose a team" onClose={onClose} size="md" close actions={<TextAction onClick={onClose}>Cancel</TextAction>}>
        <p>Teams started outside Assieme can be checked for ways to improve their setup.</p>
        <div className="improve-teams">
          {teams.map((t) => (
            <div className="improve-team" key={t.name}>
              <span className="grow"><b>{t.name}</b><span className="improve-band">
                {rolesOf(t.name).map((r) => <span key={r} className="improve-face"><Musician instrument={guessSeat(r).musician} role={r} state="idle" noDot /></span>)}
                <small>{agentsCount(t.agents)}</small></span></span>
              <Key size="sm" onClick={() => check(t.name)}>Check this team</Key>
            </div>
          ))}
        </div>
        {err}
      </Sheet>
    ) : !outside ? (
      <Sheet title="Choose a team" onClose={onClose} size="sm"
        actions={<><TextAction onClick={onClose}>Cancel</TextAction><Key kind="primary" disabled={busy} onClick={() => void showOutside()}>Turn it on</Key></>}>
        <p>Assieme isn’t looking for teams started outside it, because “Show agents started outside Assieme” is off in Settings › Teams. When it is on, you can check them here, and they also appear as teams you can watch.</p>
        {err}
      </Sheet>
    ) : (
      <Sheet title="Choose a team" onClose={onClose} size="md" close actions={<Key kind="primary" onClick={onClose}>Done</Key>}>
        <p>No teams started outside Assieme are running on this Mac. A team appears here while its agents are running.</p>
      </Sheet>
    );

  if (!got)
    return (
      <Sheet title="Improve this team" onClose={onClose} size="sm" actions={error ? <TextAction onClick={onClose}>Close</TextAction> : undefined}>
        <p>{team ? `Comparing ${team} with the recommended setup…` : "Looking for teams started outside Assieme…"}</p>
        {err}
      </Sheet>
    );

  if (!got.findings.length)
    return (
      <Sheet title={<>No improvements to suggest for {named(got.team)}</>} onClose={onClose} size="sm" actions={<Key kind="primary" onClick={onClose}>Done</Key>}>
        <div className="improve-head">
          {again && <p className="mute">Checked after applying improvements.</p>}
          <p>This team already matches the recommended setup.</p>
        </div>
        <InPlace items={got.in_place} />
      </Sheet>
    );

  return (
    <>
      <Sheet title={<>Improve {named(got.team)}</>} onClose={onClose} size="lg"
        actions={<>
          <Key kind="primary" onClick={onClose}>Done</Key>
        </>}>
        <div className="improve-head">
          <p className="mute">{named(got.team)} was started outside Assieme.</p>
          <p>Assieme compared your running team with the recommended setup and found {got.findings.length === 1 ? "1 improvement" : `${got.findings.length} improvements`}{applied > 0 && `; ${applied} ${applied === 1 ? "is" : "are"} applied`}. Each applies at the agent’s next task unless its row says otherwise.</p>
        </div>
        <div className="improve-list">
          {got.findings.filter((f) => !hidden.includes(f.id)).map((f) => (
            <div className="improve-row" key={f.id}>
              <div className="grow">
                <b>{f.title}</b>
                <span>{f.detail}</span>
                {f.restart && <span>{RESTART} {AGAIN}</span>}
                {open.includes(f.id) && <div className="improve-review"><ReviewBox /></div>}
              </div>
              <div className="improve-side">
                {handled[f.id] ? (
                  <span className="improve-applied"><StatusMark state="done" /> {handled[f.id]}</span>
                ) : (
                  <>
                    <Key kind="secondary" size="sm" onClick={() => act(f)}>{f.action}</Key>
                    <TextAction size="sm" onClick={() => setHidden((h) => [...h, f.id])}>Hide</TextAction>
                  </>
                )}
              </div>
            </div>
          ))}
        </div>
        <InPlace items={got.in_place} />
        {err}
      </Sheet>
      {bringing && ( // the whole team comes in, so no other row may bring it in again
        <BringIn team={got.team} agents={teams?.find((t) => t.name === got.team)?.agents ?? bringing.to.length}
          roles={rolesOf(got.team)}
          onKeep={() => setBringing(null)} onBrought={() => done(got.findings.filter((f) => f.restart), "Brought in")} />
      )}
      {rules && <SendRules team={got.team} f={rules} told={told[rules.id] ?? []} onTold={(roles) => setTold((t) => ({ ...t, [rules.id]: roles }))}
        onClose={() => setRules(null)} onSent={() => done([rules], "Sent")} />}
    </>
  );
}
