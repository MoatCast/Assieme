import { useEffect, useRef, useState } from "react";
import {
  checkProject, installTools, pickFolder, scheduleList, schedulePause, scheduleRemove, scheduleRunNow, scheduleSave, scheduleStop,
  type Every, type ProjectCheck, type Schedule, type ScheduleTeam,
} from "./bridge";
import FolderSheet from "./FolderSheet";
import { Head } from "./settings/parts";
import "./Settings.css";
import { Dropdown, Key, Segmented, Sheet, SidePanel, TextAction, TextField } from "./ui";
import { errorText } from "./format";

const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const shortPath = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");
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
      if (id === latest.current) setErrors((x) => ({ ...x, project: errorText(e) }));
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

  const timeOk = /^([01]\d|2[0-3]):[0-5]\d$/.test(at);
  const every: Every | null = kind === "hours" ? (/^\d+$/.test(hours) ? { kind, n: Number(hours) } : null)
    : !timeOk ? null : kind === "week" ? { kind, day, at } : { kind, at };
  const unchanged = edit && JSON.stringify(edit.every) === JSON.stringify(every);
  const next = unchanged ? new Date(edit.next) : every && (kind !== "hours" || every.kind === "hours" && every.n >= 1) ? nextRun(every) : null;

  const save = async () => {
    if (!every) return setErrors({ every: kind === "hours" ? "Give a number of hours." : "Give a time such as 03:00." });
    setPending(true);
    setErrors({});
    try {
      onSaved(await scheduleSave({ ...(edit ? { id: edit.id } : {}), name, project, preset, task, every }));
    } catch (e) {
      const m = FIELD.exec(errorText(e));
      setErrors(m ? { [m[1]]: m[2] } : { run: errorText(e) });
    } finally {
      setPending(false);
    }
  };
  const remove = async () => {
    setConfirming(false);
    try {
      onSaved(await scheduleRemove(edit!.id));
    } catch (e) {
      setErrors({ run: errorText(e) });
    }
  };

  const folderButton = check?.tools ? { label: "Install developer tools", act: () => void installTools().then(() => verify(project)) }
    : check?.setup ? { label: "Set up this folder", act: () => setSetup(true) } : null;
  const chosen = teams.find((t) => t.id === preset);

  const field = (label: string, control: React.ReactNode, input = false) => (
    <div className={`sched-field${input ? " field" : ""}`}><div className="label">{label}</div><div className="control">{control}</div></div>
  );
  const whenLine = kind === "hours" ? (
    <div className="inline">
      <span>every</span>
      <TextField mono className="hours" aria-label="Hours" inputMode="numeric" value={hours} onChange={setHours} error={errors.every} />
      <span>hours{next ? ` · Next run: ${dayWords(next)}` : ""}</span>
    </div>
  ) : (
    <div className="inline">
      {kind === "week" && (
        <>
          <span>on</span>
          <Dropdown size="inline" label="Day" value={String(day)} onChange={(v) => setDay(Number(v))}
            options={DAYS.map((d, i) => ({ value: String(i), label: d }))} />
        </>
      )}
      <span>at</span>
      <TextField mono className="time" aria-label="Time" value={at} placeholder="03:00" onChange={setAt} error={errors.every} />
      {next && <span className="mute">Next run: {dayWords(next)}</span>}
    </div>
  );

  return (
    <>
      <SidePanel title={edit ? "Edit schedule" : "New schedule"} onClose={onClose}
        subtitle={edit ? "Changes apply from the next run. A run already going carries on." : "A small team starts on its own, does the task below and stops when it says it is done."}
        footer={(
          <>
            <span className="sched-foot-note">Runs start while Assieme is open, menu bar included.</span>
            {edit && <TextAction size="sm" className="danger" onClick={() => setConfirming(true)}>Remove schedule</TextAction>}
            <TextAction size="sm" onClick={onClose}>Cancel</TextAction>
            <Key kind="primary" disabled={pending || !name.trim() || !project || !task.trim()} onClick={save}>{pending ? "Saving…" : "Save"}</Key>
          </>
        )}>
        <div className="sched-form">
          {field("Name", <TextField aria-label="Name" value={name} placeholder="Name this schedule" onChange={setName} error={errors.name} />, true)}
          {field("Project folder", (
            <>
              <div className="inline">
                <TextField mono readOnly aria-label="Project folder" value={project ? shortPath(project) : ""} placeholder="Choose a project folder" onChange={() => {}} error={errors.project} />
                <TextAction size="sm" onClick={choose}>Choose…</TextAction>
              </div>
              {check && !check.ok && (
                <div className="folder-note">
                  <span>{check.reason}</span>
                  {folderButton && <Key size="sm" onClick={folderButton.act}>{folderButton.label}</Key>}
                </div>
              )}
            </>
          ), true)}
          {field("What to do", <TextField lines={3} aria-label="What to do" value={task} placeholder="Describe the task for each run" onChange={setTask} error={errors.task} />, true)}
          {field("Team", (
            <>
              <Dropdown size="inline" wide label="Team" value={preset} onChange={setPreset}
                options={[...teams.map((t) => ({ value: t.id, label: `${t.label} · ${t.who}` })),
                  ...(chosen ? [] : [{ value: preset, label: preset.replace(/^saved:/, "") }])]} error={errors.preset} />
              <p className="hint">Or a team you saved, with its agents and models. Its agents, models and daily limits apply to every run.</p>
            </>
          ))}
          {field("When", (
            <>
              <Segmented<"day" | "week" | "hours"> label="When" value={kind} onChange={setKind}
                options={[{ value: "day", label: "Daily" }, { value: "week", label: "Weekly" }, { value: "hours", label: "Every few hours" }]} />
              {whenLine}
            </>
          ))}
          {errors.run && <p className="set-error">{errors.run}</p>}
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
  const loadTeams = () => scheduleList(true).then((r) => { setRows(r.schedules); setTeams(r.teams ?? []); }).catch((e) => setError(errorText(e)));
  const load = () => scheduleList().then((r) => setRows(r.schedules)).catch((e) => setError(errorText(e)));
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
      setError(errorText(e).replace(FIELD, "$2"));
    }
  };

  const buttons = (s: Schedule) => {
    const out: React.ReactNode[] = [];
    const link = (key: string, label: string, onClick: () => void) => <TextAction key={key} size="sm" onClick={onClick}>{label}</TextAction>;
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
  const tone = (s: Schedule) => (s.state === "running" ? "running" : s.paused ? "paused" : s.result === "failed" ? "bad" : s.result === "ended" ? "warn" : "");
  /** "team deps-bot (saved)" with the name in code, or the built-in team's own words ("one agent"). */
  const teamWords = (s: Schedule) => {
    const saved = /^(.*) \(saved\)$/.exec(s.preset_label);
    return saved ? <>team <span className="set-code">{saved[1]}</span> (saved)</> : s.preset_label.replace(/^./, (c) => c.toLowerCase());
  };

  return (
    <div className="set-page">
      <Head title="Scheduled runs">Teams that start on their own, such as nightly tests. Each run works in its own copy and waits in Review: no change is merged without you.</Head>
      {rows && (rows.length ? (
        <div className="set-list">
          {rows.map((s) => (
            <div className="set-row" key={s.id}>
              <div className="set-text">
                <b>{s.name}</b>
                <div><span className="set-code">{s.project_name}</span>, {s.when.replace(/^Every /, "every ")}, {teamWords(s)}: {s.who}</div>
                <div className={`sched-line ${tone(s)}`}>{s.line}</div>
                {s.note && <div>{s.note}</div>}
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
        <span className="grow">Runs start while Assieme is open, also when only its menu bar item shows, and stop only when you quit Assieme. A run missed while Assieme was closed or the Mac slept starts once when it is back.</span>
        <Key kind="primary" onClick={() => openSheet("new")}>New schedule</Key>
      </div>
      {error && <p className="set-error">{error}</p>}
      {editing && (
        <ScheduleSheet edit={editing === "new" ? null : editing} teams={teams} onClose={() => setEditing(null)}
          onSaved={(r) => { setRows(r); setEditing(null); }} />
      )}
    </div>
  );
}
