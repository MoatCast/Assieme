import { useEffect, useRef, useState } from "react";
import {
  getSettings, checkProject, installTools, pickFolder, scheduleList, schedulePause, scheduleRemove, scheduleRunNow, scheduleSave, scheduleSeen, scheduleStop, teamPresets,
  type AgentKind, type Every, type InlineTeam, type Level, type ProjectCheck, type Schedule, type ScheduleTeam,
} from "./bridge";
import Musician from "./Musician";
import { guessSeat } from "./band";
import FolderSheet from "./FolderSheet";
import { MoreMenu } from "./AgentPanelMenu";
import { Group, Head } from "./settings/parts";
import "./Settings.css";
import { Dropdown, Key, MenuDivider, MenuItem, Segmented, Sheet, SidePanel, TextAction, TextField, Tooltip } from "./ui";
import { errorText } from "./format";
import { canContain } from "./kinds";
import { useKept } from "./useKept";

const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const shortPath = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");
const FIELD = /^(name|project|preset|task|every|run): ([\s\S]*)$/;

/** The inline team's choices (Paper "New schedule": One agent, Uses, Permissions, Daily limit). */
const LEVELS: { value: Level; label: string }[] = [{ value: "safe", label: "Safe" }, { value: "read-only", label: "Read only" }, { value: "trusted", label: "Trusted" }, { value: "full", label: "Full control" }];
/** The daily limits to choose from, in millions, with a saved one that is not on the list. "" is no limit. */
export const limitOptions = (limit: string, millions = [0.5, 1, 2, 5, 10]) => {
  const rows = [["", "No limit"], ...millions.map((m) => [String(m * 1e6), `${m < 1 ? `${m * 1000}k` : `${m}M`} tokens`])];
  if (!rows.some(([v]) => v === limit)) rows.push([limit, `${Number(limit).toLocaleString()} tokens`]);
  return rows.map(([value, label]) => ({ value, label }));
};
const AGENT_NAMES: Partial<Record<AgentKind, string>> = { claude: "Claude Code", codex: "Codex" };
const usesKey = (agent: AgentKind, model: string | null) => `${agent}:${model ?? ""}`;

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

/** The tile of a row: when it repeats in large, and how under it. */
export function tile(every: Every): { big: string; small: string } {
  if (every.kind === "day") return { big: every.at, small: "Every day" };
  if (every.kind === "week") return { big: every.at, small: `${DAYS[every.day]}s` };
  const unit = every.kind === "minutes" ? "min" : every.n === 1 ? "hour" : "hours";
  return { big: `${every.n} ${unit}`, small: "Every" };
}

/** What a row says on pointing: who runs it, when next, and a run it skipped. */
export function about(s: Schedule, now = new Date()): string[] {
  const saved = /^(.*) \(saved\)$/.exec(s.preset_label);
  const out = [`${saved ? `Saved team \`${saved[1]}\`` : s.preset_label}: ${s.who}.`];
  if (!s.paused) out.push(`Next run ${dayWords(new Date(s.next), now)}.${s.state === "running" ? " This run ends when its agents say they are done." : ""}`);
  if (s.note) out.push(s.note);
  return out;
}

function ScheduleSheet({ edit, teams, onClose, onSaved }: { edit: Schedule | null; teams: ScheduleTeam[]; onClose: () => void; onSaved: (rows: Schedule[]) => void }) {
  const [name, setName] = useState(edit?.name ?? "");
  const [project, setProject] = useState(edit?.project ?? "");
  const [task, setTask] = useState(edit?.task ?? "");
  // A schedule runs either one agent set up here (preset "" and `inline`) or a team the person saved or Assieme offers.
  const [saved, setSaved] = useState(edit && edit.preset && edit.preset !== "one-agent" ? edit.preset : "");
  const [teamKind, setTeamKind] = useState<"one" | "saved">(saved ? "saved" : "one"); // each keeps its choices while the other shows
  const role = edit?.inline?.role ?? "builder";
  const [uses, setUses] = useState(usesKey(edit?.inline?.agent ?? "claude", edit?.inline?.model ?? null));
  const [level, setLevel] = useState<Level>(edit?.inline?.level ?? "safe");
  // The older one-agent preset: its runs have no daily limit, and it stays as saved until its agent is changed here.
  const older = edit?.preset === "one-agent";
  const [limit, setLimit] = useState(String(edit?.inline?.daily_limit || ""));
  const [container, setContainer] = useState(!!edit?.inline?.container);
  const agentForm = JSON.stringify([uses, level, limit]);
  const [openedAgent, setOpenedAgent] = useState(agentForm);
  const [models, setModels] = useState<{ value: string; label: string }[]>([]);
  const first = edit?.every;
  const [kind, setKind] = useState<Every["kind"]>(first?.kind ?? "day");
  const [at, setAt] = useState(first && "at" in first ? first.at : "02:00");
  const [day, setDay] = useState(first?.kind === "week" ? first.day : 0);
  const interval = first?.kind === "minutes" ? "minutes" : "hours"; // minutes only for a schedule saved with them
  const [n, setN] = useState(first && "n" in first ? String(first.n) : "6");
  const [check, setCheck] = useState<ProjectCheck | null>(null);
  const [setup, setSetup] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [pending, setPending] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const latest = useRef(0);
  const form = JSON.stringify([name, project, task, teamKind, saved, uses, level, limit, kind, at, day, n]);
  const [opened, setOpened] = useState(form);
  const formNow = useRef(form);
  formNow.current = form;

  // A new schedule's agent starts from the defaults for new teams (Settings › Teams), unless the person was quicker.
  useEffect(() => {
    if (edit) return;
    void Promise.resolve(getSettings()).then((s) => {
      const d = s?.defaults;
      if (!d || formNow.current !== opened) return;
      const agent = d.agent ?? "claude";
      const to = { uses: usesKey(agent, d.model), level: d.level ?? "safe", limit: String(d.daily_limit || "") };
      setUses(to.uses);
      setLevel(to.level);
      setLimit(to.limit);
      setContainer(d.container && canContain(agent));
      setOpenedAgent(JSON.stringify([to.uses, to.level, to.limit]));
      setOpened(JSON.stringify([name, project, task, teamKind, saved, to.uses, to.level, to.limit, kind, at, day, n]));
    }).catch(() => {}); // the built-in defaults stay
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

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

  useEffect(() => {
    // The models each coding agent offers; without them Uses still lists each agent's default.
    void Promise.resolve(teamPresets()).then((p) => setModels((["claude", "codex"] as const).flatMap((agent) =>
      (p?.models?.[agent]?.models ?? []).map((m) => ({ value: usesKey(agent, m.id), label: `${AGENT_NAMES[agent]}, ${m.label}` }))))).catch(() => {});
  }, []);
  const usesOptions = [{ value: usesKey("claude", null), label: "Claude Code, default model" }, ...models.filter((m) => m.value.startsWith("claude:")),
    { value: usesKey("codex", null), label: "Codex, default model" }, ...models.filter((m) => m.value.startsWith("codex:"))];
  if (!usesOptions.some((o) => o.value === uses)) usesOptions.push({ value: uses, label: uses.replace(":", ", ") });

  const timeOk = /^([01]\d|2[0-3]):[0-5]\d$/.test(at);
  const every: Every | null = kind === "hours" || kind === "minutes" ? (/^\d+$/.test(n) ? { kind, n: Number(n) } : null)
    : !timeOk ? null : kind === "week" ? { kind, day, at } : { kind, at };
  const unchanged = edit && JSON.stringify(edit.every) === JSON.stringify(every);
  const next = unchanged ? new Date(edit.next) : every && (!("n" in every) || every.n >= 1) ? nextRun(every) : null;

  const save = async () => {
    if (!every) return setErrors({ every: kind === interval ? `Give a number of ${interval}.` : "Give a time such as 03:00." });
    setPending(true);
    setErrors({});
    try {
      const [agent, model = ""] = uses.split(/:(.*)/s) as [AgentKind, string?];
      const inline: InlineTeam = { role, agent, model: model || null, level, daily_limit: limit ? Number(limit) : null, ...(container && canContain(agent) ? { container } : {}) };
      onSaved(await scheduleSave({ ...(edit ? { id: edit.id } : {}), name, project, task, every,
        ...(teamKind === "saved" ? { preset: saved } : older && agentForm === openedAgent ? { preset: "one-agent" } : { preset: "", inline }) }));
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
  // The built-in teams stay choosable; "saved" is offered once the person has saved a team, or the schedule already uses one.
  const noSaved = !teams.some((t) => t.id.startsWith("saved:")) && !(edit && edit.preset && edit.preset !== "one-agent");
  const savedOptions = teams.filter((t) => t.id !== "one-agent").map((t) => ({ value: t.id, label: t.label.replace(/ \(saved\)$/, ""), detail: t.who }));
  if (saved && !savedOptions.some((o) => o.value === saved)) {
    savedOptions.push({ value: saved, label: (edit?.preset_label ?? "").replace(/ \(saved\)$/, ""), detail: edit?.who ?? "" }); // until the teams load
  }
  const setting = (label: string, control: React.ReactNode) => <div><span className="name">{label}</span>{control}</div>;

  const field = (label: string, control: React.ReactNode, input = false) => (
    <div className={`sched-field${input ? " field" : ""}`}><div className="label">{label}</div><div className="control">{control}</div></div>
  );
  const whenLine = kind === interval ? (
    <div className="inline">
      <span>every</span>
      <TextField mono className="hours" aria-label={interval === "minutes" ? "Minutes" : "Hours"} inputMode="numeric" value={n} onChange={setN} error={errors.every} />
      <span>{interval}{next ? ` · Next run: ${dayWords(next)}` : ""}</span>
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
      <SidePanel title={edit ? "Edit schedule" : "New schedule"} changed={form !== opened} onClose={onClose}
        subtitle={edit ? "Changes apply from the next run. A run already going carries on." : "A small team starts on its own, does the task below and stops when it says it is done."}
        footer={(
          <>
            {edit ? <TextAction size="sm" align="start" className="sched-delete" onClick={() => setConfirming(true)}>Delete schedule…</TextAction>
              : <span className="sched-foot-note">Runs start while Assieme is open, menu bar included.</span>}
            <TextAction size="sm" onClick={onClose}>Cancel</TextAction>
            <Key kind="primary" disabled={pending || !name.trim() || !project || !task.trim() || (teamKind === "saved" && !saved)} onClick={save}>{pending ? "Saving…" : "Save"}</Key>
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
              <Segmented<"one" | "saved"> label="One agent or a saved team" value={teamKind} onChange={setTeamKind}
                options={[{ value: "one", label: "One agent" },
                  { value: "saved", disabled: noSaved, label: noSaved && teams.length ? <span title="You have no saved team yet">Saved team</span> : "Saved team" }]} />
              {teamKind === "one" ? (
                <>
                  <div className="team-agent"><Musician instrument={guessSeat(role).musician} state="idle" role={role} noDot /><code>{role}</code></div>
                  <div className="team-settings">
                    {setting("Uses", <Dropdown size="inline" label="Uses" value={uses} onChange={setUses} options={usesOptions} />)}
                    {setting("Permissions", <Dropdown size="inline" label="Permissions" value={level} onChange={setLevel} options={LEVELS} />)}
                    {setting("Daily limit", <Dropdown size="inline" label="Daily limit" value={limit} onChange={setLimit} options={limitOptions(limit)} />)}
                  </div>
                  {container && canContain(uses.split(":")[0] as AgentKind) && <p className="hint">It runs in a container, as new teams do (Settings › Teams).</p>}
                </>
              ) : (
                <div className="saved-team">
                  <Dropdown size="inline" wide mono label="Saved team" value={saved} onChange={setSaved} error={errors.preset}
                    options={[...(saved ? [] : [{ value: "", label: "Choose…" }]), ...savedOptions]} />
                  <p className="hint">Its agents, models, permissions and daily limits apply to every run.</p>
                </div>
              )}
            </>
          ))}
          {field("When", (
            <>
              <Segmented<Every["kind"]> label="When" value={kind} onChange={setKind}
                options={[{ value: "day", label: "Daily" }, { value: "week", label: "Weekly" }, { value: interval, label: `Every few ${interval}` }]} />
              {whenLine}
            </>
          ))}
          {errors.run && <p className="set-error">{errors.run}</p>}
        </div>
      </SidePanel>
      {confirming && edit && (
        <Sheet title={`Delete “${edit.name}”?`} onClose={() => setConfirming(false)}
          actions={<><Key onClick={remove}>Delete schedule</Key><Key kind="primary" onClick={() => setConfirming(false)}>Keep it</Key></>}>
          <p className="set-empty">It won’t run again. A run going now carries on, and what its runs committed stays in Review.</p>
        </Sheet>
      )}
      {setup && <FolderSheet project={project} onClose={() => setSetup(false)} onSaved={() => { setSetup(false); void verify(project); }} />}
    </>
  );
}

/** Settings, Scheduled runs: Paper "v2 — Settings: scheduled runs" and its sheets. */
export default function Schedules({ onOpen }: { onOpen: (team: string, role: string | null) => void }) {
  const [rows, setRows] = useKept<Schedule[]>("schedules");
  const [teams, setTeams] = useState<ScheduleTeam[]>([]);
  const [editing, setEditing] = useState<Schedule | "new" | null>(null);
  const [error, setError] = useState(""); // a button's; `unread` is the list's own, gone once the service answers
  const [unread, setUnread] = useState("");
  const [stopping, setStopping] = useState<Schedule | null>(null);
  // The team choices read every preset, so they load when the page or a sheet opens; the poll reads only the rows.
  const loadTeams = () => scheduleList(true).then((r) => { setRows(r.schedules); setTeams(r.teams ?? []); setUnread(""); }).catch((e) => setUnread(errorText(e)));
  const load = () => scheduleList().then((r) => { setRows(r.schedules); setUnread(""); }).catch((e) => setUnread(errorText(e)));
  const openSheet = (s: Schedule | "new") => {
    setEditing(s);
    void loadTeams();
  };
  // the person is looking at this page, so a run that didn't start is no longer announced
  useEffect(() => { void Promise.resolve(scheduleSeen()).catch(() => {}); }, []);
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

  const key = (s: Schedule) => {
    const press = (label: string, onClick: () => void) => <Key size="sm" onClick={onClick}>{label}</Key>;
    if (s.state === "running") return press("Open", () => onOpen(s.team, null));
    if (s.paused) return press("Resume", () => void act(() => schedulePause(s.id, false)));
    if (s.result === "failed") return press("Try again now", () => void act(() => scheduleRunNow(s.id)));
    if (s.review_role && (s.result === "finished" || s.result === "ended" || s.result === "stopped")) return press("Review", () => onOpen(s.team, s.review_role));
    return null;
  };
  const tone = (s: Schedule) =>
    s.state === "running" ? (s.limit ? "warn" : "running") : s.paused ? "paused" : s.result === "failed" ? "bad" : s.result === "ended" ? "warn" : "";

  return (
    <>
      <Head title="Scheduled runs" action={<Key kind="primary" size="sm" onClick={() => openSheet("new")}>New schedule</Key>}
        help={["Runs start while Assieme is open, also when only its menu bar item shows. They stop only when you quit Assieme.",
          "A run missed while Assieme was closed or the Mac slept starts once when it is back.",
          "With Full control, a run merges and pushes its own work without asking you."]}>
        Each run works in its own copy and waits in Review.
      </Head>
      {rows && (rows.length ? (
        <Group className="sched-card">
          {rows.map((s) => {
            const when = tile(s.every);
            return (
              <div className="set-row sched-row" key={s.id}>
                <span className={`sched-tile${s.paused ? " paused" : ""}`}><b>{when.big}</b><span>{when.small}</span></span>
                <Tooltip text={about(s)}>
                  <div className="set-text" tabIndex={0}>
                    <span><b>{s.name}</b> in <code>{s.project_name}</code></span>
                    <span className={`sched-line ${tone(s)}`}>{s.line}</span>
                  </div>
                </Tooltip>
                <div className="set-end">
                  {key(s)}
                  <MoreMenu label={`More for ${s.name}`}>
                    <MenuItem onSelect={() => openSheet(s)}>Edit…</MenuItem>
                    {!s.paused && <MenuItem detail="No run starts until you resume it." onSelect={() => void act(() => schedulePause(s.id, true))}>Pause schedule</MenuItem>}
                    {s.state === "running" && <><MenuDivider /><MenuItem onSelect={() => setStopping(s)}>Stop run…</MenuItem></>}
                  </MoreMenu>
                </div>
              </div>
            );
          })}
        </Group>
      ) : (
        <div className="sched-empty">
          <b>No schedules yet</b>
          <span>For example: every night, run the tests and fix what breaks. Or every Monday, update the dependencies.</span>
        </div>
      ))}
      {!rows && !unread && <p className="set-empty">Loading the schedules…</p>}
      {(error || unread) && <p className="set-error">{error || unread}</p>}
      {stopping && (
        <Sheet title={`Stop the run of ${stopping.name}?`} onClose={() => setStopping(null)}
          actions={<><Key onClick={() => { const s = stopping; setStopping(null); void act(() => scheduleStop(s.id)); }}>Stop run</Key><Key kind="primary" onClick={() => setStopping(null)}>Keep it running</Key></>}>
          <p className="set-empty">Its agents stop. What the run committed stays in its own copy, ready to review.</p>
        </Sheet>
      )}
      {editing && (
        <ScheduleSheet edit={editing === "new" ? null : editing} teams={teams} onClose={() => setEditing(null)}
          onSaved={(r) => { setRows(r); setEditing(null); }} />
      )}
    </>
  );
}
