import { useEffect, useState } from "react";
import { activityUndo, herdrImport, listTeams, teamImprove, teamImproveApply, type Finding, type Improvement, type TeamDraft, type TeamListing } from "./bridge";
import useModal from "./useModal";
import { CheckRow, Key, TextAction } from "./ui";
import "./ImproveTeam.css";

const improvements = (n: number) => (n === 1 ? "1 improvement is available" : `${n} improvements are available`);
const agents = (n: number) => (n === 1 ? "1 agent" : `${n} agents`);
const RESTART = "This needs a restart, so Assieme won’t change it while they work.";

function InPlace({ items }: { items: string[] }) {
  return items.length ? <CheckRow state="done">Already in place: {items.join(", ")}.</CheckRow> : null;
}

/** What Review shows under a finding: why it isn't applied here, and the one thing to do instead. */
function ReviewBox({ f, onOpen }: { f: Finding; onOpen: (f: Finding) => void }) {
  const [copied, setCopied] = useState(false);
  if (f.copy)
    return (
      <div className="improve-review">
        <p>Paste these rules into its next message:</p>
        <pre>{f.copy.split("\n").slice(1).join("\n")}</pre>
        <div><Key size="sm" onClick={() => void navigator.clipboard.writeText(f.copy!).then(() => setCopied(true))}>{copied ? "Copied" : "Copy the rules"}</Key></div>
      </div>
    );
  if (f.restart)
    return (
      <div className="improve-review">
        {f.draft ? (
          <>
            <p>{RESTART} Bring them into Assieme: the same agents start again, each in its own copy and with the team rules you have on. The current agents keep running until you stop them.</p>
            <div><Key size="sm" onClick={() => onOpen(f)}>Bring it into Assieme</Key></div>
          </>
        ) : <p>{RESTART} When they’re done, start the team again from New team: each agent gets its own branch and the team rules you have on.</p>}
      </div>
    );
  return <div className="improve-review"><p>Assieme leaves your rules and briefs as they are. Change them where the agent reads them; it picks them up at its next start.</p></div>;
}

/** Improve this team: a team started outside Assieme against the recommended setup. Paper "Improve this team: review open,
 *  one applied" and "Improve this team: choose, no changes, paste". */
export default function ImproveTeam({ onClose, onDraft }: { onClose: () => void; onDraft: (d: TeamDraft) => void }) {
  const [teams, setTeams] = useState<TeamListing[] | null>(null);
  const [team, setTeam] = useState<string | null>(null);
  const [got, setGot] = useState<Improvement | null>(null);
  const [applied, setApplied] = useState<Record<string, string>>({});
  const [open, setOpen] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const { ref, onKeyDown } = useModal(onClose, [teams, got]);

  const check = (name: string) => {
    setTeam(name);
    setError("");
    void teamImprove(name).then(setGot).catch((e) => setError(String(e)));
  };
  useEffect(() => {
    void listTeams().then((r) => {
      const found = r.teams.filter((t) => t.kind === "found");
      setTeams(found);
      if (found.length === 1) check(found[0].name);
    }).catch((e) => setError(String(e)));
  }, []);

  const apply = async (ids: string[]) => {
    if (!team || !ids.length) return;
    setBusy(true);
    try {
      const r = await teamImproveApply(team, ids);
      setApplied((a) => ({ ...a, ...Object.fromEntries(r.applied.map((x) => [x.id, x.entry])) }));
      setError(r.applied.length < ids.length ? "Some agents have stopped since, so some improvements were not applied." : "");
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
  const openDraft = async (f: Finding) => {
    try {
      const d = await herdrImport(f.draft!);
      // The fix this finding asks for: its reviewer starts read-only. The rest is the import as it is.
      const reviewer = f.id.startsWith("reviewer:") ? f.id.slice("reviewer:".length) : null;
      onDraft({ ...d, roles: d.roles.map((r) => (r.name === reviewer ? { ...r, checkout: "read-only" } : r)) });
    } catch (e) {
      setError(String(e));
    }
  };
  const toggle = (id: string) => setOpen((o) => (o.includes(id) ? o.filter((x) => x !== id) : [...o, id]));

  const shell = (cls: string, label: string, body: React.ReactNode) => (
    <div className="ui-scrim" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className={`improve ${cls}`} role="dialog" aria-modal="true" aria-label={label} ref={ref} tabIndex={-1} onKeyDown={onKeyDown}>{body}</div>
    </div>
  );
  const err = error && <p className="improve-error" role="alert">{error}</p>;
  const named = (t: string) => <code>{t}</code>;

  if (teams && !team)
    return teams.length ? shell("small", "Choose a team", (
      <>
        <div className="improve-head">
          <h2>Choose a team</h2>
          <p>Teams started outside Assieme can be checked for ways to improve their setup.</p>
        </div>
        <div className="improve-teams">
          {teams.map((t) => (
            <div className="improve-team" key={t.name}>
              <span className="grow"><b>{t.name}</b><small>{agents(t.agents)}</small></span>
              <Key size="sm" onClick={() => check(t.name)}>Check</Key>
            </div>
          ))}
        </div>
        {err}
        <div className="improve-actions"><TextAction onClick={onClose}>Not now</TextAction></div>
      </>
    )) : shell("small", "No team to improve", (
      <>
        <div className="improve-head">
          <h2>No team to improve</h2>
          <p>No team started outside Assieme is running right now. Teams you start in Assieme already follow the team rules.</p>
        </div>
        <div className="improve-actions sheet-actions"><Key kind="primary" onClick={onClose}>Done</Key></div>
      </>
    ));

  if (!got)
    return shell("small", "Improve this team", (
      <>
        <div className="improve-head"><h2>Improve this team</h2><p>{team ? `Comparing ${team} with the recommended setup…` : "Looking for teams started outside Assieme…"}</p></div>
        {err}
        {error && <div className="improve-actions"><TextAction onClick={onClose}>Close</TextAction></div>}
      </>
    ));

  if (!got.findings.length)
    return shell("small", "No improvements to suggest", (
      <>
        <div className="improve-head">
          <h2>No improvements to suggest for {named(got.team)}</h2>
          {Object.keys(applied).length > 0 && <p>Checked after applying improvements.</p>}
          <p>This team already matches the recommended setup.</p>
        </div>
        <InPlace items={got.in_place} />
        <div className="improve-actions sheet-actions"><Key kind="primary" onClick={onClose}>Done</Key></div>
      </>
    ));

  const toApply = got.findings.filter((f) => f.kind === "apply" && !applied[f.id]).map((f) => f.id);
  const reviews = got.findings.filter((f) => f.kind === "review");
  // Once one row was applied by hand, the footer says it applies the others, not a count to read against the rows.
  const some = Object.keys(applied).length > 0;
  const applyAll = some ? (toApply.length === 1 ? "Apply the other improvement" : `Apply the other ${toApply.length} improvements`)
    : toApply.length === 1 ? "Apply the improvement" : `Apply ${toApply.length} improvements`;
  const primary = toApply.length && reviews.length && !open.length ? `${applyAll} and review ${reviews.length}`
    : toApply.length ? applyAll : reviews.length && !open.length ? `Review ${reviews.length}` : "Done";
  const go = async () => {
    if (primary === "Done") return onClose();
    await apply(toApply);
    if (reviews.length && !open.includes(reviews[0].id)) setOpen((o) => [...o, reviews[0].id]);
  };
  return shell("wide", "Improve this team", (
    <>
      <div className="improve-head">
        <h2>Improve {named(got.team)}</h2>
        <p>Started outside Assieme.</p>
        <p>Assieme compared your running team with the recommended setup. {improvements(got.findings.length)}. Each applies at the agent’s next task, never mid-work.</p>
      </div>
      <div className="improve-list">
        {got.findings.map((f) => (
          <div className="improve-row" key={f.id}>
            <div className="grow">
              <b>{f.title}</b>
              <span>{f.detail}</span>
              {open.includes(f.id) && <ReviewBox f={f} onOpen={(x) => void openDraft(x)} />}
            </div>
            {applied[f.id] ? (
              <span className="improve-applied">
                <span className="improve-done">✓ Applied</span>
                <TextAction onClick={() => void undo(f.id)}>Undo</TextAction>
              </span>
            ) : f.kind === "apply" ? (
              <Key size="sm" disabled={busy} onClick={() => void apply([f.id])}>Apply</Key>
            ) : (
              <Key size="sm" className={open.includes(f.id) ? "improve-hide" : ""} aria-expanded={open.includes(f.id)} onClick={() => toggle(f.id)}>
                {open.includes(f.id) ? "Hide" : "Review"}
              </Key>
            )}
          </div>
        ))}
      </div>
      <InPlace items={got.in_place} />
      {err}
      <div className="improve-foot sheet-actions">
        <span className="grow">Each is logged in Activity and can be undone.</span>
        <TextAction onClick={onClose}>Not now</TextAction>
        <Key kind="primary" disabled={busy} onClick={() => void go()}>{primary}</Key>
      </div>
    </>
  ));
}
