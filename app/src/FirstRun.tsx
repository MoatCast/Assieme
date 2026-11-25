import { useEffect, useRef, useState } from "react";
import { bringOverFind, serviceInstalling, snapshot, type Agent, type BringOverProject, type Snapshot, type TeamDraft } from "./bridge";
import { installedOf } from "./kinds";
import ChangeGroups from "./ChangeGroups";
import BringOver, { TOOL_NAMES } from "./BringOver";
import NewTeam from "./NewTeam";
import Offline from "./Offline";
import Terminal from "./Terminal";
import "./FirstRun.css";

type Open = { session: string; address: string; name: string };

const STATES: Record<string, string> = {
  starting: "Starting…", running: "Running", "needs-you": "Needs you", "not-reporting": "Not reporting",
  exited: "Exited", "already-running": "Already running",
};
const plural = (n: number) => (n === 1 ? "1 agent" : `${n} agents`);
const folderName = (cwd: string | null) => (cwd ? cwd.replace(/\/+$/, "").split("/").pop() || cwd : "Other folders");
const groupName = (a: Agent) => a.group ?? folderName(a.cwd);

function Check({ ok }: { ok: boolean }) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      {ok ? (
        <path d="M3 8.5l3 3 7-7" fill="none" stroke="var(--quiet-working)" strokeWidth="1.8" strokeLinecap="round" />
      ) : (
        <circle cx="8" cy="8" r="5.5" fill="none" stroke="var(--quiet-control)" strokeWidth="1.5" />
      )}
    </svg>
  );
}

/** First run: the agents found on this Mac, grouped by project folder, and a live terminal for any of them. */
/** onSnapshot: the shell reuses this poll for its team list (one snapshot poll for the whole app). */
export default function FirstRun({ pollMs = 5000, onSnapshot, onOpenTeam, onOpenSettings, onCovering, shown = true }: {
  pollMs?: number;
  /** false while the shell keeps this screen mounted behind another one: the checklist then stops polling. */
  shown?: boolean;
  onSnapshot?: (s: Snapshot) => void;
  onOpenTeam?: () => void;
  onOpenSettings?: (section: string) => void;
  /** True while setup or a sheet covers this screen: the shell's Settings strip behind it is then inert. */
  onCovering?: (covering: boolean) => void;
}) {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [offline, setOffline] = useState(false);
  // The service is still being installed (the app moved or updated): that is not a fault to offer a fix for.
  const [readying, setReadying] = useState(false);
  const [open, setOpen] = useState<Open | null>(null);
  const [creating, setCreating] = useState(false);
  const [grouping, setGrouping] = useState(false);
  // Moving from herdr: the import sheet, then New team filled in from what was picked.
  const [importing, setImporting] = useState(false);
  const [imported, setImported] = useState<TeamDraft | null>(null);
  // Agent work in other tools, looked for once when the screen opens; nothing found shows no rows.
  const [others, setOthers] = useState<BringOverProject[] | null>(null);
  useEffect(() => {
    if (shown) bringOverFind().then((f) => setOthers(f.projects), () => setOthers([]));
  }, [shown]);
  // A new user who closed the steps sees this screen, with its New team button.
  const [dismissed, setDismissed] = useState(false);
  const report = useRef(onSnapshot);
  report.current = onSnapshot;

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let misses = 0;
    // One call at a time: the next poll is scheduled only after this one answers.
    const poll = async () => {
      let next = pollMs;
      try {
        const s = await snapshot();
        if (!stopped) {
          setSnap(s);
          report.current?.(s);
          setOffline(false);
          setReadying(false);
          misses = 0;
        }
      } catch {
        const installing = await serviceInstalling().catch(() => false);
        if (stopped) return;
        setReadying(installing);
        if (installing) misses = 0;
        // A first miss retries once on its own before the screen says the service can't be reached.
        else if (misses++ === 0) next = Math.min(pollMs, 1000);
        else setOffline(true);
      }
      if (!stopped) timer = setTimeout(poll, next);
    };
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [pollMs]);

  const agents = snap?.agents ?? [];
  const count = (source: string) => agents.filter((a) => a.source === source).length;
  const groups = new Map<string, Agent[]>();
  // An agent of a running Assieme team is listed under that team, not found a second time by its folder.
  const inTeams = new Set((snap?.teams ?? []).filter((t) => t.state === "live").map((t) => t.cwd));
  for (const a of agents) if (!inTeams.has(a.cwd ?? undefined)) groups.set(groupName(a), [...(groups.get(groupName(a)) ?? []), a]);
  const teams = new Map<string, Snapshot["teams"]>();
  for (const t of (snap?.teams ?? []).filter((t) => t.state === "live"))
    teams.set(t.team, [...(teams.get(t.team) ?? []), t]);

  const clis = [
    { key: "claude", name: "Claude Code", found: !!snap?.clis.claude, note: plural(count("claude-code")) },
    { key: "codex", name: "Codex", found: !!snap?.clis.codex, note: plural(count("codex")) },
    { key: "gemini", name: "Gemini CLI", found: !!snap?.clis.gemini, note: count("gemini") ? plural(count("gemini")) : "installed" },
    { key: "opencode", name: "OpenCode", found: !!snap?.clis.opencode, note: count("opencode") ? plural(count("opencode")) : "installed" },
    { key: "cursor", name: "Cursor", found: !!snap?.clis.cursor, note: "installed" },
    { key: "antigravity", name: "Antigravity", found: !!snap?.clis.antigravity, note: "installed" },
    { key: "herdr", name: "herdr", found: !!snap?.clis.herdr, note: "connected ·" },
  ].filter((c) => ["claude", "codex"].includes(c.key) || c.found); // the others get a row only once they are found
  // Other tools with agent work on this Mac (step 30): a row each, which opens Bring your team over.
  const tools = new Map<string, number>();
  for (const p of others ?? []) if (TOOL_NAMES[p.tool] && p.tool !== "herdr") tools.set(p.tool, (tools.get(p.tool) ?? 0) + p.count);

  // A team shows here while it starts, if its start failed, or while an agent needs you or didn't come up.
  const settled = ["running", "already-running"];
  const starting = (snap?.starting ?? []).filter(
    (t) => !t.done || t.error || t.roles.some((r) => !settled.includes(r.state)),
  );

  // A person with no agents, no running team and nothing starting goes straight into New team's steps, which start
  // at what is missing (developer tools, an agent); everyone else keeps this screen.
  const newUser = shown && !!snap && !agents.length && !(snap.teams ?? []).some((t) => t.state === "live") && !starting.length
    && !dismissed && !creating;
  // Once open, the steps stay until the person closes them or Start finishes: signing in to an agent mid-setup starts a
  // session, which the next snapshot lists as an agent, and that must not unmount the steps and lose their answers.
  const [inSteps, setInSteps] = useState(false);
  if (newUser && !inSteps) setInSteps(true);
  const covering = newUser || inSteps || creating || importing;
  const covers = useRef(onCovering);
  covers.current = onCovering;
  useEffect(() => { covers.current?.(covering); }, [covering]);
  const privacy = onOpenSettings ? (
    <button type="button" className="link-btn" onClick={() => onOpenSettings("privacy")}>Settings, Privacy</button>
  ) : "Settings, Privacy";

  return (
    <div className="first-run">
      {creating && (
        <NewTeam key={imported?.id ?? "new"} clis={installedOf(snap?.clis)}
          draft={imported} onClose={() => { setCreating(false); setImported(null); }}
          />
      )}
      {importing && (
        <BringOver onClose={() => setImporting(false)} onImported={(d) => {
          setImporting(false);
          setImported(d);
          setCreating(true);
        }} />
      )}
      {newUser || inSteps ? (
        <NewTeam clis={installedOf(snap?.clis)} onClose={() => { setInSteps(false); setDismissed(true); }} onStarted={onOpenTeam} />
      ) : (<>
      <section className="intro">
        <div className="eyebrow">Welcome to Assieme</div>
        <h1>{!snap ? (readying ? "Getting Assieme ready…" : offline ? "Can’t reach Assieme’s service." : "Looking for your agents…") : agents.length ? "We found your agents. They’re ready." : "No agents found yet."}</h1>
        <p className="lede">
          Assieme reads what Claude Code and Codex already save on this Mac. It tells you when an agent needs you, and
          helps your team waste less.
        </p>
        {(snap || !offline) && <div className="clis">
          {clis.map((c) => (
            <div className="cli" key={c.key} data-testid={`cli-${c.key}`}>
              <Check ok={c.found} />
              <span className="cli-name">{c.name}</span>
              <span className="cli-note">{!snap ? (offline ? "" : "checking…") : c.found ? c.note : "not found"}</span>
              {c.key === "herdr" && c.found && (
                <button type="button" className="link-btn cli-import" onClick={() => setImporting(true)}>Bring your team over</button>
              )}
            </div>
          ))}
          {[...tools].map(([tool, n]) => (
            <div className="cli" key={tool} data-testid={`cli-${tool}`}>
              <Check ok />
              <span className="cli-name">{TOOL_NAMES[tool]}</span>
              <span className="cli-note">{`${n} ${tool === "claude-squad" ? "session" : "workspace"}${n === 1 ? "" : "s"} ·`}</span>
              <button type="button" className="link-btn cli-import" onClick={() => setImporting(true)}>Bring your team over</button>
            </div>
          ))}
        </div>}
        {offline && <Offline />}
        {onOpenTeam && (snap || !offline) && (
          <div className="open-team">
            <button type="button" onClick={onOpenTeam}>Open my team</button>
            <span>and notify me when an agent needs me</span>
          </div>
        )}
        <p className="footnote">Assieme runs on this Mac and has no server of its own. {privacy} shows what it keeps.</p>
      </section>

      {(snap || !offline) && <section className="panel">
        {open ? (
          <div className="viewer">
            <div className="viewer-head">
              <button type="button" className="back" onClick={() => setOpen(null)}>
                ‹ All projects
              </button>
              <span className="viewer-name">{open.name}</span>
            </div>
            <Terminal key={`${open.session}:${open.address}`} session={open.session} address={open.address} />
          </div>
        ) : (
          <>
            <div className="panel-top">
              <div className="panel-label">Grouped into teams by project folder</div>
              <button type="button" className="new-team" onClick={() => setCreating(true)}>New team</button>
            </div>
            {starting.map((t) => (
              <div className="project" key={`starting-${t.team}`} data-testid={`starting-${t.team}`}>
                <div className="project-head">
                  <span className="project-name">{t.team}</span>
                  <span className="project-count">{t.error ? "" : `starting · ${plural(t.roles.length)}`}</span>
                </div>
                {t.error ? (
                  <p className="start-error">Couldn't start: {t.error}</p>
                ) : (
                  <ul className="starting">
                    {t.roles.map((r) => (
                      <li key={r.role} className={`state-${r.state}`}>
                        <span className="role">{r.role}</span>
                        <span className="state">{STATES[r.state] ?? r.state}</span>
                        {r.detail && <pre className="detail">{r.detail}</pre>}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            ))}
            {[...teams].map(([name, rows]) => (
              <div className="project" key={`team-${name}`} data-testid={`team-${name}`}>
                <div className="project-head">
                  <span className="project-name">{name}</span>
                  <span className="project-count">started by Assieme · {plural(rows.length)}</span>
                </div>
                <div className="chips">
                  {rows.map((r) => (
                    <button type="button" className="chip" key={r.address}
                      onClick={() => setOpen({ session: "assieme", address: r.address, name: r.role ?? r.address })}>
                      {r.role ?? r.address}
                    </button>
                  ))}
                </div>
              </div>
            ))}
            {[...groups].map(([name, list]) => (
              <div className="project" key={name} data-testid={`project-${name}`}>
                <div className="project-head">
                  <span className="project-name">{name}</span>
                  <span className="project-count">{list.length === 1 ? "1 agent, working alone" : plural(list.length)}</span>
                </div>
                <div className="chips">
                  {list.map((a) =>
                    a.herdr_address ? (
                      <button type="button" className="chip" key={`${a.agent}-${a.herdr_address}`}
                        onClick={() => setOpen({ session: "default", address: a.herdr_address!, name: a.agent })}>
                        {a.agent}
                      </button>
                    ) : (
                      <span className="chip quiet" key={a.agent} title="No terminal to show: this agent isn't running in herdr">
                        {a.agent}
                      </span>
                    ),
                  )}
                </div>
              </div>
            ))}
          </>
        )}
        {!open && agents.length > 0 && (
          <p className="change-groups">Not right? <button type="button" onClick={() => setGrouping(true)}>Change the groups ›</button></p>
        )}
      </section>}
      </>)}
      {grouping && <ChangeGroups onClose={() => setGrouping(false)} />}
    </div>
  );
}
