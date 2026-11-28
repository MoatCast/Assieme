import { useEffect, useRef, useState } from "react";
import {
  checkProject, installTools, pickFolder, scheduleList, schedulePause, scheduleRemove, scheduleRunNow, scheduleSave, scheduleStop,
  type Every, type ProjectCheck, type Schedule, type ScheduleTeam,
} from "./bridge";
import FolderSheet from "./FolderSheet";
import "./Settings.css";
import { Key, Segmented, Sheet, SidePanel } from "./ui";

const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const shortPath = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
const FIELD = /^(name|project|preset|task|every|run): ([\s\S]*)$/;

/** When the first run after saving is, in the words the rows use. Hours count from saving. */
export function nextRun(every: Every, now = new Date()): Date {
  if ("n" in every) return new Date(now.getTime() + every.n * (every.kind === "hours" ? 3600e3 : 60e3));
  const [h, m] = every.at.split(":").map(Number);
  const t = new Date(now);
  t.setHours(h, m, 0, 0);
  if (every.kind === "week") t.setDate(t.getDate() + ((every.day - ((t.getDay() + 6) % 7) + 7) % 7));
  if (t <= now) t.setDate(t.getDate() + (every.kind === "week" ? 7 : 1));
  return t;
}

export function dayWords(t: Date, now = new Date()): string {
  const days = Math.round((new Date(t).setHours(0, 0, 0, 0) - new Date(now).setHours(0, 0, 0, 0)) / 86400e3);
  const day = days === 0 ? "today" : days === 1 ? "tomorrow" : days < 7 ? DAYS[(t.getDay() + 6) % 7] : t.toLocaleDateString(undefined, { day: "numeric", month: "short" });
  return `${day} at ${t.toTimeString().slice(0, 5)}`;
}

/** A select drawn like the sheet's other fields, with Paper's chevron. */
function Select({ label, value, onChange, children }: { label: string; value: string | number; onChange: (v: string) => void; children: React.ReactNode }) {
  return (
    <div className="select">
      <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)}>{children}</select>
      <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
        <path d="M3 4.5l3 3 3-3" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    </div>
  );
}

function ScheduleSheet({ edit, teams, onClose, onSaved }: { edit: Schedule | null; teams: ScheduleTeam[]; onClose: () => void; onSaved: (rows: Schedule[]) => void }) {
  const [name, setName] = useState(edit?.name ?? "");
  const [project, setProject] = useState(edit?.project ?? "");
  const [task, setTask] = useState(edit?.task ?? "");
  const [preset, setPreset] = useState(edit?.preset ?? teams[0]?.id ?? "one-agent");
  const first = edit?.every;
  const [kind, setKind] = useState<"day" | "week" | "hours">(first?.kind === "week" || first?.kind === "hours" ? first.kind : "day");
  const [at, setAt] = useState(first && "at" in first ? first.at : "02:00");
  const [day, setDay] = useState(first?.kind === "week" ? first.day : 0);
  const [hours, setHours] = useState(first?.kind === "hours" ? String(first.n) : "6");
  const [check, setCheck] = useState<ProjectCheck | null>(null);
  const [setup, setSetup] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [pending, setPending] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const latest = useRef(0);

  const verify = async (p: string) => {
    const id = ++latest.current;
    try {
      const c = await checkProject(p);
      if (id === latest.current) setCheck(c);
    } catch (e) {
      if (id === latest.current) setErrors((x) => ({ ...x, project: message(e) }));
    }
  };
  useEffect(() => { if (project) void verify(project); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const choose = async () => {
    const p = await pickFolder();
    if (!p) return;
    setProject(p);
    setCheck(null);
    setErrors((x) => ({ ...x, project: "" }));
    void verify(p);
  };

  const every: Every | null = kind === "hours" ? (/^\d+$/.test(hours) ? { kind, n: Number(hours) } : null)
    : kind === "week" ? { kind, day, at } : { kind, at };
  const unchanged = edit && JSON.stringify(edit.every) === JSON.stringify(every);
  const next = unchanged ? new Date(edit.next) : every && (kind !== "hours" || every.kind === "hours" && every.n >= 1) ? nextRun(every) : null;

  const save = async () => {
    if (!every) return setErrors({ every: "Give a number of hours." });
    setPending(true);
    setErrors({});
    try {
      onSaved(await scheduleSave({ ...(edit ? { id: edit.id } : {}), name, project, preset, task, every }));
    } catch (e) {
      const m = FIELD.exec(message(e));
      setErrors(m ? { [m[1]]: m[2] } : { run: message(e) });
    } finally {
      setPending(false);
    }
  };
  const remove = async () => {
    setConfirming(false);
    try {
      onSaved(await scheduleRemove(edit!.id));
    } catch (e) {
      setErrors({ run: message(e) });
    }
  };

  const folderButton = check?.tools ? { label: "Install developer tools", act: () => void installTools().then(() => verify(project)) }
    : check?.setup ? { label: "Set up this folder", act: () => setSetup(true) } : null;
  const error = (k: string) => errors[k] && <p className="error">{errors[k]}</p>;
  const chosen = teams.find((t) => t.id === preset);

  const field = (label: string, control: React.ReactNode) => (
    <div className="sched-field"><div className="label">{label}</div><div className="control">{control}</div></div>
  );
  const whenLine = kind === "hours" ? (
    <div className="inline">
      <span>every</span>
      <input className="mono hours" aria-label="Hours" inputMode="numeric" value={hours} onChange={(e) => setHours(e.target.value)} />
      <span>hours{next ? ` · Next run: ${dayWords(next)}` : ""}</span>
    </div>
  ) : (
    <div className="inline">
      {kind === "week" && (
        <>
          <span>on</span>
          <Select label="Day" value={day} onChange={(v) => setDay(Number(v))}>
            {DAYS.map((d, i) => <option key={d} value={i}>{d}</option>)}
          </Select>
        </>
      )}
      <span>at</span>
      <input className="mono time" type="time" aria-label="Time" value={at} onChange={(e) => setAt(e.target.value)} />
      {next && <span>Next run: {dayWords(next)}</span>}
    </div>
  );

  return (
    <>
      <SidePanel title={edit ? "Edit schedule" : "New schedule"} onClose={onClose}
        subtitle={edit ? "Changes apply from the next run. A run already going carries on." : "A small team starts on its own, does the task below and stops when it says it is done."}
        footer={(
          <>
            <span className="sched-foot-note">Runs start while Assieme is open.</span>
            {edit && <button type="button" className="text danger" onClick={() => setConfirming(true)}>Remove schedule</button>}
            <button type="button" className="text" onClick={onClose}>Cancel</button>
            <Key kind="primary" disabled={pending || !name.trim() || !project || !task.trim()} onClick={save}>{pending ? "Saving…" : "Save"}</Key>
          </>
        )}>
        <div className="sched-form">
          {field("Name", <><input aria-label="Name" value={name} placeholder="Nightly tests" onChange={(e) => setName(e.target.value)} />{error("name")}</>)}
          {field("Project folder", (
            <>
              <div className="inline">
                <span className="box mono">{project ? shortPath(project) : "No folder chosen"}</span>
                <button type="button" className="text strong" onClick={choose}>Choose…</button>
              </div>
              {check && !check.ok && (
                <div className="folder-note">
                  <span>{check.reason}</span>
                  {folderButton && <Key size="sm" onClick={folderButton.act}>{folderButton.label}</Key>}
                </div>
              )}
              {error("project")}
            </>
          ))}
          {field("What to do", <><textarea aria-label="What to do" rows={3} value={task} placeholder="Run the tests. Fix what breaks, one commit per fix." onChange={(e) => setTask(e.target.value)} />{error("task")}</>)}
          {field("Team", (
            <>
              <div className="team-line">
                <Select label="Team" value={preset} onChange={setPreset}>
                  {teams.map((t) => <option key={t.id} value={t.id}>{t.label} · {t.who}</option>)}
                  {!chosen && <option value={preset}>{preset.replace(/^saved:/, "")}</option>}
                </Select>
              </div>
              <p className="hint">Or a team you saved, with its agents and models. Its agents, models and daily limits apply to every run.</p>
              {error("preset")}
            </>
          ))}
          {field("When", (
            <>
              <Segmented<"day" | "week" | "hours"> label="When" value={kind} onChange={setKind}
                options={[{ value: "day", label: "Daily" }, { value: "week", label: "Weekly" }, { value: "hours", label: "Every few hours" }]} />
              {whenLine}
              {error("every")}
            </>
          ))}
          {error("run")}
        </div>
      </SidePanel>
      {confirming && edit && (
        <Sheet title={`Remove ${edit.name}?`} onClose={() => setConfirming(false)}
          actions={<><Key onClick={() => setConfirming(false)}>Keep it</Key><Key kind="primary" onClick={remove}>Remove schedule</Key></>}>
          <p className="set-empty">It won’t run again. A run going now carries on, and what its runs committed stays in Review.</p>
        </Sheet>
      )}
      {setup && <FolderSheet project={project} onClose={() => setSetup(false)} onSaved={() => { setSetup(false); void verify(project); }} />}
    </>
  );
}

/** Settings, Scheduled runs: Paper "v2 — Settings: scheduled runs" and its sheets. */
export default function Schedules({ onOpen }: { onOpen: (team: string, role: string | null) => void }) {
  const [rows, setRows] = useState<Schedule[] | null>(null);
  const [teams, setTeams] = useState<ScheduleTeam[]>([]);
  const [editing, setEditing] = useState<Schedule | "new" | null>(null);
  const [error, setError] = useState("");
  // The team choices read every preset, so they load when the page or a sheet opens; the poll reads only the rows.
  const loadTeams = () => scheduleList(true).then((r) => { setRows(r.schedules); setTeams(r.teams ?? []); }).catch((e) => setError(message(e)));
  const load = () => scheduleList().then((r) => setRows(r.schedules)).catch((e) => setError(message(e)));
  const openSheet = (s: Schedule | "new") => {
    setEditing(s);
    void loadTeams();
  };
  useEffect(() => {
    void loadTeams();
    const t = setInterval(load, 5000); // a run starts, ends or is skipped on its own
    return () => clearInterval(t);
  }, []);
  const act = async (call: () => Promise<Schedule[]>) => {
    setError("");
    try {
      setRows(await call());
    } catch (e) {
      setError(message(e).replace(FIELD, "$2"));
    }
  };

  const buttons = (s: Schedule) => {
    const out: React.ReactNode[] = [];
    const link = (key: string, label: string, onClick: () => void) => <button key={key} type="button" className="text" onClick={onClick}>{label}</button>;
    if (s.state === "running") {
      out.push(<Key key="open" size="sm" onClick={() => onOpen(s.team, null)}>Open</Key>);
      out.push(link("stop", "Stop run", () => void act(() => scheduleStop(s.id))));
    } else if (!s.paused && s.result === "failed") {
      out.push(<Key key="again" size="sm" onClick={() => act(() => scheduleRunNow(s.id))}>Try again now</Key>);
    } else if (!s.paused && s.review_role && (s.result === "finished" || s.result === "ended" || s.result === "stopped")) {
      out.push(<Key key="review" size="sm" onClick={() => onOpen(s.team, s.review_role)}>Review</Key>);
    }
    if (s.paused) out.push(<Key key="pause" size="sm" onClick={() => act(() => schedulePause(s.id, false))}>Resume</Key>);
    else out.push(link("pause", "Pause", () => void act(() => schedulePause(s.id, true))));
    out.push(link("edit", "Edit", () => openSheet(s)));
    return out;
  };
  const tone = (s: Schedule) => (s.state === "running" ? "running" : s.paused ? "" : s.result === "failed" ? "bad" : s.result === "ended" ? "warn" : "");

  return (
    <>
      <div className="set-head">
        <h1>Scheduled runs</h1>
        <p>Teams that start on their own, such as nightly tests. Each run works in its own copy and waits in Review: no change is merged without you.</p>
      </div>
      {rows && (rows.length ? (
        <div className="set-list">
          {rows.map((s) => (
            <div className="set-row" key={s.id}>
              <div className="set-text">
                <b>{s.name}</b>
                <span><span className="set-code">{s.project_name}</span>, {s.when}, {s.preset_label}: {s.who}</span>
                <span className={`sched-line ${tone(s)}`}>{s.state === "running" && <i />}{s.line}</span>
                {s.note && <span>{s.note}</span>}
              </div>
              <div className="sched-buttons">{buttons(s)}</div>
            </div>
          ))}
        </div>
      ) : (
        <div className="sched-empty">
          <b>No schedules yet</b>
          <span>For example: every night, run the tests and fix what breaks. Or every Monday, update the dependencies.</span>
        </div>
      ))}
      {!rows && !error && <p className="set-empty">Loading the schedules…</p>}
      <div className="set-foot">
        <span className="grow">Runs start while Assieme is open; scheduled runs wait until you open Assieme again. A run missed while the Mac slept starts once when it wakes.</span>
        <Key kind="primary" onClick={() => openSheet("new")}>New schedule</Key>
      </div>
      {error && <p className="set-error">{error}</p>}
      {editing && (
        <ScheduleSheet edit={editing === "new" ? null : editing} teams={teams} onClose={() => setEditing(null)}
          onSaved={(r) => { setRows(r); setEditing(null); }} />
      )}
    </>
  );
}
