import { useEffect, useState } from "react";
import {
  assistantsInstall, assistantsRemove, assistantsStatus, cliInstall, cliRemove, cliStatus, getSettings, isNotAvailableYet, keepAwake, ladderStatus, listTeams, quietPairs, quietSet, readyCheck,
  serviceInstall, serviceRunning, setSetting, setTeamDefaults, stopTeam, teamPresets,
  type AgentKind, type AssistantApp, type Assistants, type CliStatus, type FixMode, type LadderStatus, type Level, type Practices, type QuietPair, type ReadyRow, type Settings as Values,
  type TeamDefaults, type TeamDraft, type TeamListing,
} from "./bridge";
import { guessSeat } from "./band";
import ChangeGroups from "./ChangeGroups";
import ImproveTeam from "./ImproveTeam";
import Musician from "./Musician";
import PhoneGuide from "./PhoneGuide";
import { ruleCount } from "./Practices";
import Schedules from "./Schedules";
import "./Settings.css";
import { PLAIN_TEXT, CheckRow, Key, MenuButton, MenuItem, Segmented, Sheet, Toggle } from "./ui";

const SECTIONS = [
  ["general", "General"], ["fixes", "Fixes"], ["practices", "Team rules"],
  ["notifications", "Notifications"], ["teams", "Teams"], ["schedules", "Scheduled runs"], ["privacy", "Privacy"],
] as const;
type Section = (typeof SECTIONS)[number][0];

const FIXES = [
  ["nudge", "No progress", "Ask the agent to try another way when it repeats a command or makes no progress for {quiet_minutes} min."],
  ["compact", "Memory full", "Free up an agent’s memory when it is idle and its memory is over {memory_full} full."],
  ["tell", "Refused commands", "Explain why a command is blocked when an agent keeps retrying it."],
  ["quiet", "Messages with no new work", "Hold routine messages until the other agent is free."],
] as const;
const MODES: { mode: FixMode; label: string; says: string }[] = [
  { mode: "auto", label: "Automatic", says: "Assieme fixes it and lists it in Activity" },
  { mode: "ask", label: "Ask first", says: "Assieme asks you before it acts" },
  { mode: "off", label: "Off", says: "Assieme does not act; it lists the problem in Activity" },
];
const plural = (n: number) => (n === 1 ? "1 agent" : `${n} agents`);
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

function Row({ title, sub, children }: { title: React.ReactNode; sub?: React.ReactNode; children?: React.ReactNode }) {
  return (
    <div className="set-row">
      <div className="set-text"><b>{title}</b>{sub && <span>{sub}</span>}</div>
      {children}
    </div>
  );
}

function Head({ title, children }: { title: string; children: React.ReactNode }) {
  return <div className="set-head"><h1>{title}</h1><p>{children}</p></div>;
}

function YourAssistants({ onValues }: { onValues: (v: Values) => void }) {
  const [got, setGot] = useState<Assistants | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [outdated, setOutdated] = useState(false); // the app is newer than the background service
  const run = async (call: () => Promise<Assistants>) => {
    setBusy(true);
    try {
      const a = await call();
      setGot(a);
      setOutdated(false);
      setError("");
    } catch (e) {
      if (/no method/.test(String(e))) setOutdated(true);
      else setError(String(e));
    }
    setBusy(false);
  };
  useEffect(() => { void run(assistantsStatus); }, []);
  const update = async () => {
    setBusy(true);
    setError("");
    try {
      await serviceInstall();
      for (let tries = 0; tries < 20; tries++) { // the service takes a moment to come back
        try {
          setGot(await assistantsStatus());
          setOutdated(false);
          setBusy(false);
          return;
        } catch {
          await new Promise((done) => setTimeout(done, 500));
        }
      }
      setError("The background service didn’t come back. Try again in a moment.");
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };
  const [guide, setGuide] = useState(false);
  const apps = got?.apps ?? [];
  const sub = outdated ? "The background service is out of date, so it can’t add Assieme to your assistants yet. Your agents keep running while it updates."
    : "Assieme in the apps you already use: they see your teams, design new ones and run them. Every change asks you first.";
  return (
    <div className="assistants">
      <Row title="Your assistants" sub={sub}>
        {outdated && <Key kind="primary" size="sm" disabled={busy} onClick={update}>Update it</Key>}
      </Row>
      {!outdated && apps.length > 0 && (
        <ul className="assistant-apps">
          {apps.map((a: AssistantApp) => (
            <li key={a.app}>
              <div className="assistant-app">
                <span>{a.label} <span className="kind">{a.kind}</span></span>
                {a.problem && <span className="problem">{a.problem}</span>}
              </div>
              {!a.available ? <span className="absent">Not on this Mac</span>
                : a.installed ? (
                  <>
                    <span className="state good">✓ Installed</span>
                    <button type="button" className="link-small" disabled={busy} aria-label={`Remove Assieme from ${a.label}`}
                      onClick={() => run(() => assistantsRemove(a.app))}>Remove</button>
                  </>
                ) : (
                  <Key size="sm" disabled={busy} aria-label={`Install Assieme in ${a.label}`} onClick={() => run(() => assistantsInstall(a.app))}>Install</Key>
                )}
            </li>
          ))}
        </ul>
      )}
      {!outdated && (
        <div className="assistant-phone">
          <span>Use your session from your phone, while this Mac is awake and online.</span>
          <button type="button" className="link-small strong" onClick={() => setGuide(true)}>How it works…</button>
        </div>
      )}
      {error && <p className="set-error">{error}</p>}
      {guide && <PhoneGuide apps={apps} onValues={onValues} onClose={() => setGuide(false)} />}
    </div>
  );
}

/** Paper "Settings: General", row "Command line tools". */
function CommandLineTools() {
  const [got, setGot] = useState<CliStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = async (call: () => Promise<CliStatus>) => {
    setBusy(true);
    try {
      setGot(await call());
      setError("");
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };
  useEffect(() => { void run(cliStatus); }, []);
  return (
    <>
      <Row title="Command line tools" sub={<>Run <span className="set-code">assieme</span> in Terminal, for scripts and one-off commands. Installing adds it to your PATH.</>}>
        {got?.state === "installed" ? (
          <>
            <span className="state good">✓ Installed</span>
            <button type="button" className="link-small" disabled={busy} aria-label="Remove the command line tools" onClick={() => run(cliRemove)}>Remove</button>
          </>
        ) : got && (
          <Key size="sm" disabled={busy} onClick={() => run(cliInstall)}>{got.state === "moved" ? "Reinstall" : "Install"}</Key>
        )}
      </Row>
      {error && <p className="set-error">{error}</p>}
    </>
  );
}

/** Ready check: look again at the developer tools, the coding agents and the projects. */
function ReadyCheck() {
  const [rows, setRows] = useState<ReadyRow[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = async () => {
    setBusy(true);
    setError("");
    try {
      setRows((await readyCheck()).rows);
    } catch (e) {
      setError(message(e));
    }
    setBusy(false);
  };
  return (
    <>
      <Row title="Ready check" sub="Check again which coding agents are installed and signed in on this Mac.">
        <Key size="sm" disabled={busy} onClick={run}>{busy ? "Checking…" : "Run ready check"}</Key>
      </Row>
      {rows && (
        <div className="ready-rows">
          {rows.map((r) => <CheckRow key={r.id} state={r.state === "ok" ? "done" : r.state === "bad" ? "failed" : "warn"} detail={r.detail || undefined}>{r.text}</CheckRow>)}
        </div>
      )}
      {error && <p className="set-error">{error}</p>}
    </>
  );
}

function General({ values, onValues }: { values: Values | null; onValues: (v: Values) => void }) {
  const [running, setRunning] = useState<boolean | null>(null);
  const [error, setError] = useState("");
  const check = () => serviceRunning().then(setRunning).catch(() => setRunning(false));
  useEffect(() => { void check(); }, []);
  const start = async () => {
    try {
      await serviceInstall();
      setError("");
    } catch (e) {
      setError(String(e));
    }
    void check();
  };
  const awake = async (on: boolean) => {
    try {
      onValues(await keepAwake(on));
      setError("");
    } catch (e) {
      setError(isNotAvailableYet(e) ? message(e) : String(e));
    }
  };
  return (
    <>
      <Head title="General">How Assieme runs on this Mac. Agents keep working when you close this window.</Head>
      <div className="set-list">
        <Row title="Background service" sub={running === false ? "Your agents keep running, but no fixes or notifications reach you until it runs again." : "Watches your agents and carries out fixes, even with this window closed."}>
          {running !== null && <span className={running ? "state good" : "state bad"}>{running ? "✓ Running" : "Stopped"}</span>}
          {running === false && <Key kind="primary" size="sm" onClick={start}>Start it</Key>}
        </Row>
        <ReadyCheck />
        <CommandLineTools />
        <Row title="Keep this Mac awake while agents run" sub="So agents and your phone session keep going on power. The display can still sleep.">
          <Toggle label="Keep this Mac awake while agents run" checked={values?.keep_awake === true} disabled={!values} onChange={awake} />
        </Row>
        <YourAssistants onValues={onValues} />
      </div>
      {error && <p className="set-error">{error}</p>}
    </>
  );
}

type Threshold = "quiet_minutes" | "memory_full";
const THRESHOLD_DEFAULTS = { quiet_minutes: 15, memory_full: 0.75 };

/** Paper "Settings: fixes": the number inside a fix's description, saved on blur and Return. The brain checks the
 * bounds, so text or a number out of range is refused with them and the saved value stays. */
function ThresholdField({ name, saved, set }: { name: Threshold; saved: number; set: (k: string, v: unknown) => void }) {
  const percent = name === "memory_full";
  const shown = percent ? `${Math.round(saved * 100)}%` : String(saved);
  const [draft, setDraft] = useState<string | null>(null);
  const save = () => {
    if (draft === null) return;
    const text = draft.trim().replace(/%$/, "");
    const n = text && /^\d+(\.\d+)?$/.test(text) ? Number(text) : NaN;
    setDraft(null);
    if (draft.trim() === shown) return;
    set(`thresholds.${name}`, Number.isNaN(n) ? draft : percent ? n / 100 : n);
  };
  return (
    <input className="threshold" type="text" inputMode="numeric" size={percent ? 3 : 2}
      aria-label={percent ? "Memory full, in percent" : "Minutes of quiet"} value={draft ?? shown}
      onChange={(e) => setDraft(e.target.value)} onBlur={save}
      onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); save(); } }} />
  );
}

/** A fix's description with its threshold as a field. */
function withField(sub: string, values: Values, set: (k: string, v: unknown) => void) {
  const m = sub.match(/^(.*?) \{(\w+)\} (.*)$/);
  if (!m) return sub;
  const name = m[2] as Threshold;
  return (
    <span className="threshold-line">{m[1]} <ThresholdField name={name} saved={values.thresholds?.[name] ?? THRESHOLD_DEFAULTS[name]} set={set} /> {m[3]}</span>
  );
}

/** Settings › Fixes, "Pause an agent": the two pause rules, then the switches back to the earlier rules (Paper). */
function PauseRules({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const [status, setStatus] = useState<LadderStatus | null>(null);
  useEffect(() => { void ladderStatus().then(setStatus).catch(() => {}); }, []);
  const bound = status?.bound ?? 3;
  const rules = [
    ["high_tokens", "High token use", `Pause an agent whose last 20 steps used ${bound} times this repository’s usual tokens.`],
    ["keeps_acting", "Keeps acting when blocked", `Pause an agent that runs ${status?.after_blocked ?? 5} more commands after a command failed in a way it cannot fix.`],
  ] as const;
  const earlier = [["nudges", "Suggestions"], ["attention", "Notifications"]] as const;
  return (
    <div className="set-block">
      <div className="set-sub">
        <h2>Pause an agent</h2>
        <p>Assieme pauses the agent and asks you, at most 3 times a day for each rule and team. Each rule stays off until you turn it on.</p>
      </div>
      <div className="set-list">
        {rules.map(([id, title, sub]) => {
          const r = status?.rules[id];
          const state = r && (r.ready ? `Ready: ${status.target} checks, at most 1 in 10 wrong` : `Collecting evidence: ${r.scored} of ${status.target} checks`);
          return (
            <Row key={id} title={title} sub={<>{sub}{state && <small className={r.ready ? "rule-state ready" : "rule-state"}>{state}</small>}</>}>
              <Toggle label={title} checked={values.pause_rules?.[id] ?? false} onChange={(on) => set(`pause_rules.${id}`, on)} />
            </Row>
          );
        })}
        <Row title="Earlier rules" sub="Assieme now picks when to suggest a change to an agent and which notifications to send. Switch either back to the rule it used before.">
          <div className="earlier-rules">
            {earlier.map(([id, label]) => (
              <span key={id}>{label}
                <Segmented label={label} value={values.ladder?.[id] ?? "ladder"} onChange={(v) => set(`ladder.${id}`, v)}
                  options={[{ value: "ladder", label: "Current" }, { value: "today", label: "Earlier" }]} />
              </span>
            ))}
          </div>
        </Row>
      </div>
    </div>
  );
}

function Fixes({ values, set, team }: { values: Values; set: (k: string, v: unknown) => void; team: string | null }) {
  const [pairs, setPairs] = useState<QuietPair[]>([]);
  const [choices, setChoices] = useState<{ role: string; cwd: string }[]>([]);
  const [adding, setAdding] = useState(false);
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [pairError, setPairError] = useState("");
  const load = () => quietPairs(team).then((r) => { setPairs(r.pairs); setChoices(r.agents); }).catch(() => {});
  useEffect(() => { void load(); }, [team]);
  const name = (cwd: string) => choices.find((c) => c.cwd === cwd)?.role ?? "";
  const remove = async (p: QuietPair) => {
    try {
      await quietSet({ from_cwd: p.from_cwd, to_cwd: p.to_cwd, label: p.label, on: false });
      setPairError("");
    } catch (e) {
      setPairError(message(e));
    }
    void load();
  };
  const add = async () => {
    if (!from || !to || from === to) return;
    try {
      await quietSet({ from_cwd: from, to_cwd: to, label: `${name(from)} to ${name(to)}`, on: true });
      setPairError("");
    } catch (e) {
      return setPairError(message(e));
    }
    setAdding(false);
    setFrom("");
    setTo("");
    void load();
  };
  return (
    <>
      <Head title="Fixes">Assieme fixes these problems on its own and lists what it did. If a fix doesn’t work, it pauses the agent and asks you.</Head>
      <div className="set-list">
        {FIXES.map(([id, title, sub]) => {
          const mode = values.fixes[id] ?? "ask";
          const current = MODES.find((m) => m.mode === mode) ?? MODES[1];
          return (
            <Row key={id} title={title} sub={withField(sub, values, set)}>
              <MenuButton className="mode-menu" label={`${current.label} ⌄`} ariaLabel={`${title}: ${current.label}`} align="end" width={300}>
                {MODES.map((m) => (
                  <MenuItem key={m.mode} checked={m.mode === mode} onSelect={() => set(`fixes.${id}`, m.mode)}>
                    <span className="mode-item">{m.label}<small>{m.says}</small></span>
                  </MenuItem>
                ))}
              </MenuButton>
            </Row>
          );
        })}
      </div>
      <PauseRules values={values} set={set} />
      <div className="set-block">
        <div className="set-sub">
          <h2>Messages that can wait</h2>
          <p>Routine messages between these agents are held until the other agent is free, so they don’t interrupt it needlessly. Questions always go straight through.</p>
        </div>
        <div className="set-list">
          {pairs.map((p) => (
            <div className="pair" key={`${p.from_cwd}>${p.to_cwd}`}>
              {team && <span className="where">In <code>{team}</code></span>}
              <code>{p.label.replace(/ (to|->) /, " → ")}</code>
              <span className="grow saved">{p.saved ? `saved about ${Math.round(p.saved * 100)}% today` : ""}</span>
              <button type="button" className="text" onClick={() => remove(p)}>Remove</button>
            </div>
          ))}
          {adding ? (
            <div className="pair add">
              <select aria-label="From" value={from} onChange={(e) => setFrom(e.target.value)}>
                <option value="">From…</option>
                {choices.map((c) => <option key={c.cwd} value={c.cwd}>{c.role}</option>)}
              </select>
              <span aria-hidden="true">→</span>
              <select aria-label="To" value={to} onChange={(e) => setTo(e.target.value)}>
                <option value="">To…</option>
                {choices.filter((c) => c.cwd !== from).map((c) => <option key={c.cwd} value={c.cwd}>{c.role}</option>)}
              </select>
              <span className="grow" />
              <button type="button" className="text" onClick={() => setAdding(false)}>Cancel</button>
              <Key size="sm" disabled={!from || !to} onClick={add}>Add</Key>
            </div>
          ) : (
            <button type="button" className="pair add-pair" disabled={!choices.length} onClick={() => setAdding(true)}>
              {choices.length ? "+ Add a pair" : "Start a team in Assieme to add a pair"}
            </button>
          )}
          {pairError && <p className="set-error">{pairError}</p>}
        </div>
      </div>
    </>
  );
}

/** Team rules: a switch per group and per rule, the Always on card beside them, the presets for bigger teams. */
function PracticesPane({ values, set, onDraft }: { values: Values; set: (k: string, v: unknown) => void; onDraft: (d: TeamDraft) => void }) {
  const [practices, setPractices] = useState<Practices | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [improving, setImproving] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    void teamPresets().then((p) => { setPractices(p.practices); setOpen(p.practices.groups[0]?.id ?? null); }).catch((e) => setError(message(e)));
  }, []);
  const change = (key: string, on: boolean) => set(`practices.${key}`, on);
  return (
    <>
      <Head title="Team rules">Rules from teams that ran for weeks. New teams start with all of them; turn any off here. Changes reach each agent at its next task.</Head>
      {error && <p className="set-error">{error}</p>}
      {!practices && !error && <p className="set-empty">Loading the rules…</p>}
      {practices && (
        <>
          <div className="rules-layout">
            <div className="set-list">
              {practices.groups.map((g) => {
                const isOpen = open === g.id;
                const groupOn = values.practices[g.id] !== false;
                return (
                  <div key={g.id} className={`rule-group${isOpen ? "" : " closed"}`}>
                    <Row title={<>{g.title}{!isOpen && <button type="button" className="rule-count" aria-label={`${g.title}: each rule`} aria-expanded={false} onClick={() => setOpen(g.id)}>{`${ruleCount(g.rules.length)} ›`}</button>}</>}
                      sub={isOpen ? g.detail : g.summary}>
                      <Toggle label={g.title} checked={groupOn} onChange={(on) => change(g.id, on)} />
                    </Row>
                    {isOpen && g.rules.map((r) => (
                      <div className="rule-nested" key={r.id}>
                        <div className="set-text">
                          <b>{r.title}</b>
                          <span>{r.detail}</span>
                          {r.note && <span className="set-note">{r.note}</span>}
                        </div>
                        <Toggle label={r.title} checked={groupOn && values.practices[r.id] !== false} disabled={!groupOn} onChange={(on) => change(r.id, on)} />
                      </div>
                    ))}
                  </div>
                );
              })}
            </div>
            <aside className="always-card" aria-label="Always on">
              <h2>Always on</h2>
              <p>Built into how Assieme runs every team. They can’t be turned off.</p>
              <ul>{practices.basics.map((b) => <li key={b.title}>{b.title.endsWith(".") ? b.title : `${b.title}.`}</li>)}</ul>
            </aside>
          </div>
          {practices.bigger.length > 0 && (
            <div className="set-block">
              <span className="set-small-label">For bigger teams: these add agents to the next team you start</span>
              <div className="set-list">
                {practices.bigger.map((b) => (
                  <Row key={b.id} title={b.title} sub={b.summary}>
                    <Toggle label={b.title} checked={values.practices[b.id] === true} onChange={(on) => change(b.id, on)} />
                  </Row>
                ))}
              </div>
            </div>
          )}
          <div className="set-foot">
            <span className="grow">To check a team you started outside Assieme, compare it with these rules and apply what’s missing.</span>
            <Key onClick={() => setImproving(true)}>Improve this team</Key>
          </div>
        </>
      )}
      {improving && <ImproveTeam onClose={() => setImproving(false)} onDraft={onDraft} />}
    </>
  );
}

function Notifications({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const rows = [
    ["needs_you", "When an agent needs you", "A question, a permission prompt or a plan to approve."],
    ["stalls", "When a team stalls", "Agents are waiting on each other and no agent is moving."],
    ["finished", "When work finishes, or a fix didn’t work", "Ready to review, an agent hit a stop rule, or Assieme paused an agent after a fix."],
  ] as const;
  return (
    <>
      <Head title="Notifications">A Mac notification when an agent needs you, when a team stalls, when work finishes, or when a fix didn’t work. Routine progress and fixes that worked never notify.</Head>
      <div className="set-list">
        {rows.map(([key, title, sub]) => (
          <Row key={key} title={title} sub={sub}>
            <Toggle label={title} checked={values.notify[key]} onChange={(on) => set(`notify.${key}`, on)} />
          </Row>
        ))}
      </div>
    </>
  );
}

/** One line for a team: where it started and who is on it. */
function teamLine(t: TeamListing) {
  const n = plural(t.agents);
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
      setError(message(e));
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

function Teams({ values, onValues, onChangeGroups }: { values: Values | null; onValues: (v: Values) => void; onChangeGroups: () => void }) {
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
          <p className="set-empty">This ends its {plural(stopping.agents)} and anything they’re doing right now. Their copies and files stay, so no committed or saved work is lost.</p>
        </Sheet>
      )}
    </>
  );
}

function Privacy({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const keeps = [
    ["Activity", "Which agent, what was done and why. Not what your agents said or asked."],
    ["Messages that can wait", "Held as written until delivered, then removed."],
    ["Suggested answers", "Assieme keeps them in memory for 1 day. Claude Code or Codex logs the question as it logs any session."],
    ["Agent reports and drafts", "What an agent reported when it was blocked, until it continues. A team an assistant drafted, until it opens in New team."],
    ["Your assistants", "Once connected, an assistant can read your agents’ terminals when asked. What it reads goes wherever it normally sends your work."],
  ];
  return (
    <>
      <Head title="Privacy">Assieme runs on this Mac and has no server of its own. It reads the logs Claude Code and Codex already save. Suggested answers go through your own Claude Code or Codex, so your agent’s question goes wherever those normally send your work.</Head>
      <div className="set-list">
        <Row title="Show commands in full" sub="When off, you see only program and file names. Commands can hold secrets.">
          <Toggle label="Show commands in full" checked={values.show_commands} onChange={(on) => set("show_commands", on)} />
        </Row>
      </div>
      <div className="set-block">
        <div className="set-sub"><h2>What Assieme keeps</h2></div>
        <div className="set-list">
          {keeps.map(([title, sub]) => <Row key={title} title={title} sub={sub} />)}
        </div>
      </div>
    </>
  );
}

/** Settings: the whole window, from the gear. */
export default function Settings({ team, section: first, onClose, onOpenTeam = () => {}, onDraft = () => {} }: {
  team: string | null; section?: string; onClose: () => void;
  /** Improve this team's "Open in New team": the same agents as a New team draft. */
  onDraft?: (d: TeamDraft) => void;
  /** A scheduled run's Open (its terminals) or Review (role's branch). */
  onOpenTeam?: (team: string, role: string | null) => void;
}) {
  const [section, setSection] = useState<Section>(SECTIONS.find(([id]) => id === first)?.[0] ?? "general");
  const [values, setValues] = useState<Values | null>(null);
  const [grouping, setGrouping] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => { void getSettings().then(setValues).catch((e) => setError(String(e))); }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // A sheet, panel or menu over Settings takes the Escape; Settings closes on the next one.
      if (e.key === "Escape" && !grouping && !document.querySelector('.ui-sheet, .ui-side, .ui-menu, .modal, [role="dialog"][aria-modal="true"]')) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, grouping]);

  const set = (key: string, value: unknown) => {
    void setSetting(key, value).then((v) => { setValues(v); setError(""); }).catch((e) => setError(String(e)));
  };

  return (
    <div className="settings" role="dialog" aria-label="Settings">
      <div className="settings-bar" data-tauri-drag-region>
        <button type="button" className="settings-back" onClick={onClose}>‹ Back</button>
      </div>
      <div className="settings-body">
        <nav className="settings-nav" aria-label="Settings sections">
          <div className="settings-label">Settings</div>
          {SECTIONS.map(([id, label]) => (
            <button key={id} type="button" className={section === id ? "on" : ""} aria-current={section === id} onClick={() => setSection(id)}>{label}</button>
          ))}
        </nav>
        <div className="settings-sheet">
          {error && <p className="set-error">{error}</p>}
          {section === "general" && <General values={values} onValues={setValues} />}
          {section === "fixes" && values && <Fixes values={values} set={set} team={team} />}
          {section === "practices" && values && <PracticesPane values={values} set={set} onDraft={onDraft} />}
          {section === "notifications" && values && <Notifications values={values} set={set} />}
          {section === "teams" && <Teams values={values} onValues={setValues} onChangeGroups={() => setGrouping(true)} />}
          {section === "schedules" && <Schedules onOpen={onOpenTeam} />}
          {section === "privacy" && values && <Privacy values={values} set={set} />}
        </div>
      </div>
      {grouping && <ChangeGroups onClose={() => setGrouping(false)} />}
    </div>
  );
}
