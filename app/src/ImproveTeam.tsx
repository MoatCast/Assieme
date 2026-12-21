import { useEffect, useState } from "react";
import { activityUndo, agentHint, fieldOf, listTeams, teamBringIn, teamImprove, teamImproveApply, type Finding, type Improvement, type TeamDraft, type TeamListing } from "./bridge";
import { CheckRow, Key, Sheet, StatusMark, TextAction, Toggle } from "./ui";
import "./ImproveTeam.css";
import { agentsCount, andList } from "./format";

const RESTART = "This needs a restart, so Assieme won’t change it while they work.";
const AGAIN = "The same agents start again in Assieme, each in its own copy and with the team rules you have on.";

function InPlace({ items }: { items: string[] }) {
  return items.length ? <CheckRow state="done">Already in place: {items.join(", ")}.</CheckRow> : null;
}

/** "found 4 improvements; 1 is applied" */
const found = (n: number, applied: number) =>
  `found ${n === 1 ? "1 improvement" : `${n} improvements`}${applied ? `; ${applied} ${applied === 1 ? "is" : "are"} applied` : ""}`;

/** The row's detail when its key only explains: why it isn't applied here, and what to do instead. */
function ReviewBox({ f }: { f: Finding }) {
  if (f.restart) return <p>{RESTART} When they’re done, start the team again from New team: each agent gets its own branch and the team rules you have on.</p>;
  return <p>Assieme leaves your rules and briefs as they are. Change them where the agent reads them; it picks them up at its next start.</p>;
}

/** "Bring notes into Assieme?" (Paper "Improve this team: states"): the same agents start again in Assieme. Return and Escape both
 *  keep them as they are, so the one key that changes anything is chosen with the pointer or Tab. */
function BringIn({ team, agents, onKeep, onBrought }: { team: string; agents: number; onKeep: () => void; onBrought: () => void }) {
  const [stopOld, setStopOld] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const bring = async () => {
    setBusy(true);
    setError("");
    try {
      await teamBringIn(team, stopOld);
      onBrought();
    } catch (e) {
      setError(fieldOf(e).message);
      setBusy(false);
    }
  };
  return (
    <Sheet title={<>Bring <code>{team}</code> into Assieme?</>} size="sm" onClose={onKeep}
      actions={<>
        <Key disabled={busy} onClick={() => void bring()}>{agents === 1 ? "Bring 1 agent in" : `Bring ${agents} agents in`}</Key>
        <Key kind="primary" onClick={onKeep}>Keep them as they are</Key>
      </>}>
      <div className="improve-confirm" onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); onKeep(); } }}>
        <p>{AGAIN.replace("The same agents", "These agents").replace(/^These agents/, "The agents")}</p>
        <div className="improve-switch">
          <div>
            <span className="text">Stop the old agents when the new ones start</span>
            <span className="mute">Off: both sets run on one repository and both use tokens.</span>
          </div>
          <Toggle label="Stop the old agents when the new ones start" checked={stopOld} onChange={setStopOld} />
        </div>
        <p className="text">This cannot be undone.</p>
        {error && <p className="improve-error" role="alert">{error}</p>}
      </div>
    </Sheet>
  );
}

/** "An agent doesn't have the team rules" (Paper "Improve this team: states"): Assieme sends the rules as the agent's next message. */
function SendRules({ team, f, onClose, onSent }: { team: string; f: Finding; onClose: () => void; onSent: () => void }) {
  const [all, setAll] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const rules = f.copy!.split("\n").slice(1).filter(Boolean);
  const n = rules.length;
  const who = f.to.length ? f.to : [];
  const send = async () => {
    setBusy(true);
    setError("");
    try {
      for (const role of who) await agentHint(team, role, f.copy!);
      onSent();
    } catch (e) {
      setError(fieldOf(e).message);
      setBusy(false);
    }
  };
  return (
    <Sheet size="sm" onClose={onClose}
      title={<>{who.length > 1 ? "Some agents don’t have the team rules" : "An agent doesn’t have the team rules"}
        <span className="improve-sub"><code>{andList(who)}</code> in <code>{team}</code> started outside Assieme and {who.length > 1 ? "don’t" : "doesn’t"} have the team rules.</span></>}
      actions={<>
        <TextAction size="sm" className="improve-left" onClick={onClose}>Hide</TextAction>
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
 *  one applied" and "Improve this team: states". Each row's key is labelled by what it does (`Finding.action`). `onDraft` is
 *  no longer used: a team is brought in with `team.bring_in`, not through New team. */
export default function ImproveTeam({ onClose }: { onClose: () => void; onDraft?: (d: TeamDraft) => void }) {
  const [teams, setTeams] = useState<TeamListing[] | null>(null);
  const [team, setTeam] = useState<string | null>(null);
  const [got, setGot] = useState<Improvement | null>(null);
  const [applied, setApplied] = useState<Record<string, string>>({});
  const [handled, setHandled] = useState<Record<string, string>>({}); // rows with no Undo: "Brought in", "Sent"
  const [open, setOpen] = useState<string[]>([]);
  const [hidden, setHidden] = useState<string[]>([]);
  const [bringing, setBringing] = useState<Finding | null>(null);
  const [rules, setRules] = useState<Finding | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const check = (name: string) => {
    setTeam(name);
    setError("");
    void teamImprove(name).then(setGot).catch((e) => setError(String(e)));
  };
  useEffect(() => {
    void listTeams().then((r) => {
      const outside = r.teams.filter((t) => t.kind === "found");
      setTeams(outside);
      if (outside.length === 1) check(outside[0].name);
    }).catch((e) => setError(String(e)));
  }, []);

  const apply = async (f: Finding) => {
    if (!team) return;
    setBusy(true);
    try {
      const r = await teamImproveApply(team, [f.id]);
      setApplied((a) => ({ ...a, ...Object.fromEntries(r.applied.map((x) => [x.id, x.entry])) }));
      setError(r.applied.length < 1 ? "Some agents have stopped since, so some improvements were not applied." : "");
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };
  const undo = async (id: string) => {
    const r = await activityUndo(applied[id]).catch((e) => ({ ok: false, detail: String(e) }));
    if (r.ok) setApplied(({ [id]: _, ...rest }) => rest);
    setError(r.ok ? "" : r.detail);
  };
  const act = (f: Finding) => {
    if (f.copy) setRules(f);
    else if (f.restart && f.draft) setBringing(f);
    else if (f.kind === "apply") void apply(f);
    else setOpen((o) => (o.includes(f.id) ? o.filter((x) => x !== f.id) : [...o, f.id]));
  };
  const done = (f: Finding, how: string) => {
    setHandled((h) => ({ ...h, [f.id]: how }));
    setBringing(null);
    setRules(null);
  };

  const err = error && <p className="improve-error" role="alert">{error}</p>;
  const named = (t: string) => <code>{t}</code>;

  if (teams && !team)
    return teams.length ? (
      <Sheet title="Choose a team" onClose={onClose} size="sm" actions={<TextAction onClick={onClose}>Cancel</TextAction>}>
        <p>Teams started outside Assieme can be checked for ways to improve their setup.</p>
        <div className="improve-teams">
          {teams.map((t) => (
            <div className="improve-team" key={t.name}>
              <span className="grow"><b>{t.name}</b><small>{agentsCount(t.agents)}</small></span>
              <Key size="sm" onClick={() => check(t.name)}>Check this team</Key>
            </div>
          ))}
        </div>
        {err}
      </Sheet>
    ) : (
      <Sheet title="Choose a team" onClose={onClose} size="sm" actions={<Key kind="primary" onClick={onClose}>Done</Key>}>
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
          {Object.keys(applied).length > 0 && <p className="mute">Checked after applying improvements.</p>}
          <p>This team already matches the recommended setup.</p>
        </div>
        <InPlace items={got.in_place} />
      </Sheet>
    );

  const count = Object.keys(applied).length;
  return (
    <>
      <Sheet title={<>Improve {named(got.team)}</>} onClose={onClose} size="lg"
        actions={<>
          <span className="improve-note">Rule changes can be undone in Activity.</span>
          <Key kind="primary" onClick={onClose}>Done</Key>
        </>}>
        <div className="improve-head">
          <p className="mute">{named(got.team)} was started outside Assieme.</p>
          <p>Assieme compared your running team with the recommended setup and {found(got.findings.length, count)}. Each applies at the agent’s next task, never mid-work.</p>
        </div>
        <div className="improve-list">
          {got.findings.filter((f) => !hidden.includes(f.id)).map((f) => (
            <div className="improve-row" key={f.id}>
              <div className="grow">
                <b>{f.title}</b>
                <span>{f.detail}</span>
                {f.restart && f.draft && !f.copy && <span>{RESTART} {AGAIN}</span>}
                {open.includes(f.id) && <div className="improve-review"><ReviewBox f={f} /></div>}
              </div>
              <div className="improve-side">
                {applied[f.id] || handled[f.id] ? (
                  <>
                    <span className="improve-applied"><StatusMark state="done" /> {handled[f.id] ?? "Applied"}</span>
                    {applied[f.id] && <TextAction size="sm" onClick={() => void undo(f.id)}>Undo</TextAction>}
                  </>
                ) : (
                  <>
                    <Key kind="secondary" size="sm" disabled={busy} onClick={() => act(f)}>{f.action ?? (f.kind === "apply" ? "Apply" : "Review")}</Key>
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
      {bringing && (
        <BringIn team={got.team} agents={teams?.find((t) => t.name === got.team)?.agents ?? bringing.to.length}
          onKeep={() => setBringing(null)} onBrought={() => done(bringing, "Brought in")} />
      )}
      {rules && <SendRules team={got.team} f={rules} onClose={() => setRules(null)} onSent={() => done(rules, "Sent")} />}
    </>
  );
}
