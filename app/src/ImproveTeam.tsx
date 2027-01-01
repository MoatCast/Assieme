import { useEffect, useState } from "react";
import { fieldOf, listTeams, setSetting, teamBringIn, teamImprove, type Finding, type FoundAgent, type Improvement, type Settings, type TeamListing } from "./bridge";
import AgentFace from "./AgentFace";
import { IconButton, Key, Sheet, StatusMark, TextAction, Tooltip, withCode } from "./ui";
import { guessSeat, useBand } from "./band";
import Musician from "./Musician";
import { useMusicianMode } from "./musicianMode";
import improvePicture from "./assets/sheets/improve.png";
import nonePicture from "./assets/sheets/none.png";
import okPicture from "./assets/sheets/ok.png";
import "./ImproveTeam.css";
import { agentsCount, andList, errorText } from "./format";

/** What a suggestion's key does, on pointing. */
const TIPS: Record<string, string> = {
  "Bring into Assieme…": "Bring into Assieme: their conversations and unsaved edits come along",
  "Review the rule": "Review the rule: allow it, or change the team brief",
  "Add stop rules": "Add stop rules: it asks you after five fixes, from its next task",
};
const tipped = (action: string, key: React.ReactElement) => (TIPS[action] ? <Tooltip text={TIPS[action]}>{key}</Tooltip> : key);

const Applied = () => <span className="improve-applied"><StatusMark state="done" /> Applied</span>;

/** What the evidence counts, drawn: a mark for each refusal or failure, a square for each message, filled for those with
 *  work. Beyond 14 the words say it alone. */
function Marks({ marks }: { marks: NonNullable<Finding["marks"]> }) {
  const total = marks.total ?? marks.count;
  if (total > 14) return null;
  return (
    <span className="improve-marks" aria-hidden="true">
      {Array.from({ length: total }, (_, i) => marks.kind === "messages"
        ? <span key={i} className={`improve-square${i < marks.count ? " on" : ""}`} />
        : <StatusMark key={i} state={marks.kind === "refused" ? "limit" : "failed"} />)}
    </span>
  );
}

/** "Bring notes into Assieme?" (Paper "Improve this team: states"): the same agents start again in Assieme. Return and Escape both
 *  keep them as they are, so the one key that changes anything is chosen with the pointer or Tab. */
function BringIn({ team, agents, onKeep, onBrought }: { team: string; agents: number; onKeep: () => void; onBrought: () => void }) {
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
        <p>{one ? "It restarts in its own copy. Its conversation and unsaved edits come along, and the old session stops."
          : `${agents === 2 ? "Both" : "All"} restart, each in its own copy. Their conversations and unsaved edits come along, and the old sessions stop.`}</p>
        {error && <p className="improve-error" role="alert">{error}</p>}
      </div>
    </Sheet>
  );
}

/** Rules to paste (Paper "Improve this team: states"): the person sends them as the agent's next message, as Assieme can't
 *  write to an agent started outside it. */
function PasteRules({ f, onClose, onCopied }: { f: Finding; onClose: () => void; onCopied: () => void }) {
  const [all, setAll] = useState(false);
  const [error, setError] = useState("");
  const rules = f.copy!.split("\n").slice(1).filter(Boolean);
  const n = rules.length;
  const several = f.to.length > 1;
  const who = withCode(andList(f.to.map((w) => `\`${w}\``)));
  return (
    <Sheet size="sm" onClose={onClose} close
      title={f.id === "practices" ? <>{who} {several ? "lack" : "lacks"} Assieme’s instructions</> : f.title}
      actions={<>
        {n > 3 && <TextAction size="sm" align="start" className="improve-left" onClick={() => setAll(!all)}>{all ? "Show the first three" : `Show all ${n} lines`}</TextAction>}
        <Key kind="primary" onClick={() => void navigator.clipboard.writeText(f.copy!).then(onCopied, (e) => setError(errorText(e)))}>{n === 1 ? "Copy the line" : "Copy the lines"}</Key>
      </>}>
      <div className="improve-confirm">
        <p>Paste {n === 1 ? "it" : "them"} to {who} as {several ? "their" : "its"} next message.</p>
        <pre className="improve-code">{(all ? rules : rules.slice(0, 3)).join("\n")}</pre>
        {error && <p className="improve-error" role="alert">{error}</p>}
      </div>
    </Sheet>
  );
}

/** Improve this team: a team started outside Assieme against the recommended setup. Paper "Improve this team: review open,
 *  one applied" and "Improve this team: states". Each suggestion's key is labelled by what it does (`Finding.action`).
 *  `outside`: Settings › Teams shows agents started outside Assieme; while it doesn't, the service looks for none. */
export default function ImproveTeam({ onClose, outside, onValues }: { onClose: () => void; outside: boolean; onValues: (v: Settings) => void }) {
  const [teams, setTeams] = useState<TeamListing[] | null>(null);
  const [agents, setAgents] = useState<FoundAgent[]>([]);
  const [team, setTeam] = useState<string | null>(null);
  const [got, setGot] = useState<Improvement | null>(null);
  const [handled, setHandled] = useState<string[]>([]); // findings applied from here
  const [open, setOpen] = useState<string[]>([]);
  const [hidden, setHidden] = useState<string[]>([]);
  const [bringing, setBringing] = useState<Finding | null>(null);
  const [rules, setRules] = useState<Finding | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const band = useBand(team);
  const musicians = useMusicianMode() !== "off";
  useEffect(() => { // a hidden or applied row took the focus with it: Escape must still reach the sheet
    if (document.activeElement === document.body) document.querySelector<HTMLElement>(".ui-sheet")?.focus();
  }, [hidden.length, handled.length]);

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
  const done = (fs: Finding[]) => {
    void teamImprove(got!.team).then((r) => { if (!r.findings.length) setGot(r); }, () => {}); // the rows stay as they are
    setHandled((h) => [...h, ...fs.map((f) => f.id)]);
    setBringing(null);
    setRules(null);
  };

  const rolesOf = (t: string) => agents.filter((a) => a.group === t).map((a) => a.name);
  const face = (role: string) => <AgentFace key={role} instrument={band[role]?.musician ?? guessSeat(role).musician} />;
  const hide = (f: Finding) => <IconButton icon="close" aria-label="Hide this suggestion" onClick={() => setHidden((h) => [...h, f.id])} />;
  const err = error && <p className="improve-error" role="alert">{error}</p>;
  /** A small sheet under a picture, with one key: nothing to choose. */
  const nothing = (picture: string, title: React.ReactNode, line: string) => (
    <Sheet size="sm" onClose={onClose} picture={{ src: picture, height: 140 }} title={<span className="improve-small">{title}</span>} subtitle={line}
      titleEnd={<Key kind="primary" onClick={onClose}>Done</Key>} />
  );

  if (teams && !team)
    return teams.length ? (
      <Sheet title="Choose a team to improve" onClose={onClose} size="sm" close>
        <div className="improve-teams">
          {teams.map((t) => (
            <button type="button" className="improve-team" key={t.name} aria-label={`${t.name}, ${agentsCount(t.agents)}`} onClick={() => check(t.name)}>
              <code>{t.name}</code>
              <span className="improve-band" aria-hidden="true">
                {musicians ? rolesOf(t.name).map((r) => <span key={r} className="improve-face"><Musician instrument={guessSeat(r).musician} role={r} state="idle" noDot /></span>)
                  : agentsCount(t.agents)}
              </span>
              <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M4.5 3 7.5 6l-3 3" /></svg>
            </button>
          ))}
        </div>
        {err}
      </Sheet>
    ) : !outside ? (
      <Sheet title="Choose a team" onClose={onClose} size="sm"
        actions={<><TextAction onClick={onClose}>Cancel</TextAction><Key kind="primary" disabled={busy} onClick={() => void showOutside()}>Turn it on</Key></>}>
        <p>Assieme isn’t looking for teams started outside it, because “Show them as teams” is off in Settings › Teams, under “Agents started outside Assieme”. When it is on, you can check them here, and they also appear as teams you can watch.</p>
        {err}
      </Sheet>
    ) : nothing(nonePicture, "No teams outside Assieme", "A team appears here while its agents run.");

  if (!got)
    return (
      <Sheet title="Improve this team" onClose={onClose} size="sm" actions={error ? <TextAction onClick={onClose}>Close</TextAction> : undefined}>
        <p>{team ? `Comparing ${team} with the recommended setup…` : "Looking for teams started outside Assieme…"}</p>
        {err}
      </Sheet>
    );

  if (!got.findings.length) return nothing(okPicture, <><code>{got.team}</code> needs no changes</>, "It matches the recommended setup.");

  const shown = got.findings.filter((f) => !hidden.includes(f.id));
  const main = shown.find((f) => f.restart); // the one that takes a restart, drawn as before and after
  const applied = got.findings.filter((f) => handled.includes(f.id)).length;
  const inMain = main ? main.agents ?? (main.to.length ? main.to : rolesOf(got.team)) : [];
  return (
    <>
      <Sheet title={<>Improve <code>{got.team}</code></>} onClose={onClose} size="md" picture={{ src: improvePicture, height: 216 }}
        subtitle={`Started outside Assieme. ${got.findings.length === 1 ? "1 suggestion" : `${got.findings.length} suggestions`}${applied ? `, ${applied} applied` : ""}.`}>
        {main && (
          <div className="improve-main">
            <div className="improve-main-head">
              <div><b>{main.title}</b><span className="soft">{withCode((handled.includes(main.id) && main.after) || main.short || main.detail)}</span></div>
              {!handled.includes(main.id) && hide(main)}
            </div>
            <div className="improve-main-foot">
              <div><small>Now</small><span className="improve-box">{inMain.map(face)}</span></div>
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="var(--color-text-soft)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M5 12h14M12 5l7 7-7 7" /></svg>
              <div><small>In Assieme</small><span className="improve-boxes">{inMain.map((r) => <span className="improve-box" key={r}>{face(r)}</span>)}</span></div>
              <span className="end">{handled.includes(main.id) ? <Applied />
                : tipped(main.action, <Key kind="primary" onClick={() => act(main)}>{main.action}</Key>)}</span>
            </div>
          </div>
        )}
        <div className="improve-list">
          {shown.filter((f) => f !== main).map((f) => {
            const over = handled.includes(f.id);
            const review = !f.copy && !f.restart;
            const reviewing = open.includes(f.id);
            return (
              <div className="improve-row" key={f.id}>
                {face(f.agent ?? f.agents?.[0] ?? f.to[0] ?? "")}
                <div className="grow">
                  <b>{f.title}</b>
                  <span className="soft">{withCode((over && f.after) || f.short || f.detail)}</span>
                  {(f.marks || f.evidence) && <span className="improve-evidence">{f.marks && <Marks marks={f.marks} />}{f.evidence}</span>}
                  {reviewing && <div className="improve-review"><p>{withCode(f.detail)}</p><p>Assieme leaves your rules and briefs as they are. Change them where the agent reads them; it picks them up at its next start.</p></div>}
                </div>
                {over ? <Applied /> : (
                  <div className="improve-side">
                    {tipped(f.action, <Key size="sm" aria-expanded={review ? reviewing : undefined} onClick={() => act(f)}>{f.action}</Key>)}
                    {hide(f)}
                  </div>
                )}
              </div>
            );
          })}
        </div>
        {err}
      </Sheet>
      {bringing && ( // the whole team comes in, so no other row may bring it in again
        <BringIn team={got.team} agents={teams?.find((t) => t.name === got.team)?.agents ?? rolesOf(got.team).length}
          onKeep={() => setBringing(null)} onBrought={() => done(got.findings.filter((f) => f.restart))} />
      )}
      {rules && <PasteRules f={rules} onClose={() => setRules(null)} onCopied={() => done([rules])} />}
    </>
  );
}
