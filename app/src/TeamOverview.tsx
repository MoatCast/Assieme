// Team overview (Paper "Main window": team overview, team starting, first team, all quiet with the one-time notice):
// the task and the day's tokens, how the team is doing or its result, the findings, Score or Flow, then what Assieme did
// today (Paper "Main window", the "team overview" frames of 23 Dec).
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { getSettings, runFound, setSetting, teamTask, type FindingsData, type ReviewWaiting, type TeamMap } from "./bridge";
import DailyLimits, { earlyWarning } from "./DailyLimits";
import FixRow from "./FixRow";
import Flow from "./Flow";
import { dayKey, sentence, tokens } from "./format";
import { isGroup, teamFinished, type ListModel, type Row } from "./listModel";
import NewInstruction from "./NewInstruction";
import ResultCard, { FindingsLine } from "./ResultCard";
import Score from "./Score";
import { useTimeline } from "./TeamMap";
import { withAgent } from "./Activity";
import { AssiemeBadge, Key, Segmented, StatusMark, TextAction, withCode } from "./ui";
import "./TeamOverview.css";
import { clock, errorText, plural } from "./format";

const FIXES = ["nudge", "compact", "tell", "quiet"];

/** "running since 11:20" after an hour, "started at 14:10" before; "starting" while every agent starts. */
function since(map: TeamMap, starting: boolean, now = new Date()) {
  if (starting) return "starting";
  if (map.running_min == null) return "";
  const at = clock(new Date(map.started_ms ?? now.getTime() - map.running_min * 60_000)); // the brain's start: now minus whole minutes drifts
  return map.running_min >= 60 ? `running since ${at}` : `started at ${at}`;
}

const flat = (items: ListModel["working"]): Row[] => items.flatMap((x) => (isGroup(x) ? x.rows : [x]));

/** How the team is doing, in one title and one line; the key opens the agent that waits longest for the person. */
export function teamNote(map: TeamMap, model: ListModel): { title: string; detail: string; key: { label: string; role: string } | null } {
  const working = flat(model.working).filter((r) => r.pose === "working").length; // not the ones that rest or wait for a limit
  const done = flat(model.done).filter((r) => r.pose !== "exited").length;
  const busy = `${plural(working, "agent")} ${working === 1 ? "is" : "are"} working`;
  const finished = `${done} ${done === 1 ? "has" : "have"} finished`;
  const first = model.needs[0];
  if (!first) return working ? { title: busy, detail: done ? `${finished}.` : "", key: null } : { title: model.verdict, detail: model.counts, key: null };
  const { role, line } = first;
  if (model.needs.length > 1) return { title: `${model.needs.length} agents need you`, detail: sentence(line), key: { label: `Open ${role}`, role } };
  const asks = map.panes.some((p) => p.role === role && p.state === "asking") && /^Asking(: | you$)/.test(line);
  if (!asks) return { title: `${role} needs you`, detail: sentence(line), key: { label: `Open ${role}`, role } };
  const others = [working && busy, done && finished].filter(Boolean).join(" and ");
  return {
    title: `${role} is waiting for your answer`,
    detail: [line.startsWith("Asking: ") && `Its question: ${sentence(line.slice(8))}`, others && `${others}.`].filter(Boolean).join(" "),
    key: { label: `${map.found && !map.run_by_assieme ? "Open" : "Answer"} ${role}`, role }, // one Assieme only watches is answered in its own terminal
  };
}

/** Score or Flow: one choice for every team, kept like the musicians' setting (musicianMode.ts). */
const VIEW_KEY = "assieme.overviewView";
const CHANGED = "assieme-overview-view"; // this window: the storage event only reaches the other windows
type View = "score" | "flow";
const VIEWS = [{ value: "score" as View, name: "Score", tip: "Each agent over time" }, { value: "flow" as View, name: "Flow", tip: "How work moves between agents" }];

function savedView(): View {
  try {
    return localStorage.getItem(VIEW_KEY) === "flow" ? "flow" : "score";
  } catch {
    return "score";
  }
}

function useView(): [View, (v: View) => void] {
  const [view, setView] = useState(savedView);
  useEffect(() => {
    const follow = () => setView(savedView());
    const fromOther = (e: StorageEvent) => (e.key === VIEW_KEY || e.key === null) && follow();
    window.addEventListener(CHANGED, follow);
    window.addEventListener("storage", fromOther);
    return () => {
      window.removeEventListener(CHANGED, follow);
      window.removeEventListener("storage", fromOther);
    };
  }, []);
  return [view, (v) => {
    try {
      if (v === "score") localStorage.removeItem(VIEW_KEY);
      else localStorage.setItem(VIEW_KEY, v);
      window.dispatchEvent(new Event(CHANGED));
    } catch {
      setView(v); // storage refused: the choice lasts until the screen closes
    }
  }];
}

/** The team over the day, as Score or Flow, from one reading of the timeline. */
function TeamView({ team, map, model, findings, onSelect }: {
  team: string; map: TeamMap; model: ListModel; findings: FindingsData | null; onSelect: (role: string) => void;
}) {
  const [view, setView] = useView();
  const day = useTimeline(team, map);
  // The control sits in the view it changes: focus follows it into the next one.
  const box = useRef<HTMLDivElement>(null);
  const moved = useRef(false);
  useLayoutEffect(() => {
    if (moved.current) box.current?.querySelector<HTMLElement>(`:scope > :not([inert]) [data-value="${view}"]`)?.focus();
    moved.current = false;
  }, [view]);
  const props = {
    team, map, ...day, finished: teamFinished(model), onSelect,
    switcher: <Segmented size="sm" label="View" value={view} onChange={(v) => { moved.current = v !== view; setView(v); }}
      options={VIEWS.map((v) => ({ value: v.value, label: <span title={v.tip}>{v.name}</span> }))} />,
  };
  // Both stand in one place, the other one unseen, so the page does not move when the person switches.
  const slot = (v: View) => ({ inert: v !== view, style: v === view ? undefined : { visibility: "hidden" as const } });
  return (
    <div className="overview-view" ref={box}>
      <div {...slot("score")}><Score key={team} {...props} findings={findings?.findings ?? []} /></div>
      <div {...slot("flow")}><Flow key={team} {...props} /></div>
    </div>
  );
}

export default function TeamOverview({ team, map, model, findings, waiting, starting = false, onSelectAgent, onMessage, onFindings, onNewTask, onOtherApps,
  onSeeAll, onReview, onRefresh, onOpenFixes }: {
  team: string;
  map: TeamMap;
  model: ListModel;
  /** null while unknown. */
  findings: FindingsData | null;
  waiting: ReviewWaiting[];
  /** Every agent still starting (Paper "team starting"). */
  starting?: boolean;
  onSelectAgent: (role: string) => void;
  /** Open an agent with typing in its "Tell …" field, or at its question. */
  onMessage: (role: string) => void;
  onFindings: () => void;
  onNewTask: () => void;
  onOtherApps: () => void;
  onSeeAll: () => void;
  onReview: (team: string, role: string) => void;
  onRefresh: () => void;
  onOpenFixes: () => void;
}) {
  const [notice, setNotice] = useState(false);
  const [limits, setLimits] = useState(false);
  const [task, setTask] = useState<string | null>(null);
  const [fixesOn, setFixesOn] = useState(true);
  const [handOverError, setHandOverError] = useState("");

  useEffect(() => {
    let stopped = false;
    setHandOverError("");
    getSettings().then((s) => {
      if (stopped || !s) return;
      setNotice(!!s.fixes_notice);
      setFixesOn(Object.values(s.fixes ?? {}).some((m) => m !== "off"));
    }, () => {});
    teamTask(team).then((t) => !stopped && setTask(t.task || null), () => {}); // no brief: the task line leaves it out
    return () => { stopped = true; };
  }, [team]);

  const dismiss = async () => {
    setNotice(false);
    await setSetting("fixes_notice", false).catch(() => {}); // it shows again next time: only a convenience
  };
  const handOver = async () => {
    setHandOverError("");
    try {
      await runFound(team, true);
    } catch (e) {
      setHandOverError(errorText(e));
    }
    onRefresh();
  };

  const fixed = map.fixes_today?.fixed ?? 0;
  const checking = map.fixes_today?.checking ?? 0;
  const live = map.panes.filter((p) => p.state !== "exited");
  const budget = map.budget ?? null;
  const cap = budget?.allowed ?? budget?.limit ?? null;
  const todays = map.done.filter((r) => r.by === "auto" && r.day === dayKey());
  const fixes = todays.filter((r) => FIXES.includes(r.action));
  const others = waiting.filter((w) => w.team !== team);
  const otherTeams = [...new Set(others.map((w) => w.team))];
  const watchOnly = map.found && !map.run_by_assieme;
  const finished = teamFinished(model);
  const note = finished || starting || model.stale ? null : teamNote(map, model); // away: how it is doing isn't known
  const quietSoFar = !starting && !fixes.length;
  // Paper "all quiet": nobody waits on you and nobody is stuck, so the checks can all say yes. The brain's needs-you
  // (asking, stuck, waiting, or paused after a fix), and an agent held at a limit isn't making progress either.
  const allQuiet = !live.some((p) => ["asking", "stuck", "waiting", "at-limit"].includes(p.state) || p.paused_by_fix || p.asks_fix);
  const heading = fixed || checking
    ? `What Assieme did today: ${[fixed && `${fixed} fixed`, checking && `${checking} checking`].filter(Boolean).join(", ")}`
    : "What Assieme did today";

  return (
    <div className="overview">
      {notice && (
        <div className="overview-notice">
          <AssiemeBadge />
          <span className="grow"><b>Assieme now fixes problems on its own:</b> agents making no progress, full memory, refused commands. If a fix
            doesn’t work, it pauses the agent and asks you. Each fix is listed below under What Assieme did today.</span>
          <TextAction className="soft" onClick={onOpenFixes}>Change in Settings › Fixes</TextAction>
          <Key size="sm" onClick={() => void dismiss()}>OK</Key>
        </div>
      )}
      {watchOnly && (
        <div className="overview-notice">
          <AssiemeBadge />
          <span className="grow">Assieme only watches this team. Let it run the team to fix problems on its own.
            {handOverError && <span className="overview-error" role="alert">{handOverError}</span>}</span>
          <Key size="sm" onClick={() => void handOver()}>Let Assieme run this team</Key>
        </div>
      )}
      <div className="overview-head">
        <div className="overview-title">
          <h2 title={task ?? undefined}>{task ?? "Team overview"}</h2>
          <p>{task && "Team overview. "}{[plural(starting ? map.nodes.length : live.length, "agent"), since(map, starting)].filter(Boolean).join(", ")}</p>
          {starting && !fixes.length && <p className="overview-quiet">No problems yet</p>}
          <div className="overview-limit">
            {budget && <>
              {cap ? (
                <>
                  <i className="limit-bar" role="img" aria-label={`${Math.min(100, Math.round((100 * budget.used) / cap))}% of today’s limit used`}>
                    <i className={budget.used >= cap ? "full" : ""} style={{ width: `${Math.min(100, (100 * budget.used) / cap)}%` }} />
                  </i>
                  <span>{tokens(budget.used)} of {tokens(cap)} tokens today</span>
                </>
              ) : map.spend ? <span>{tokens(map.spend.tokens)} tokens today</span> : null}
              <button type="button" className="overview-change" onClick={() => setLimits(true)}>Change…</button>
            </>}
            <NewInstruction team={team} map={map} model={model} onMessage={onMessage} onNewTask={onNewTask} onOtherApps={onOtherApps} />
          </div>
          {budget && team && earlyWarning(team, budget.used, cap, budget.warn_at) && <p className="overview-warning">{earlyWarning(team, budget.used, cap, budget.warn_at)}</p>}
        </div>
      </div>
      {note && (
        <div className="overview-note">
          <div className="grow"><h3>{note.title}</h3>{note.detail && <p>{withCode(note.detail)}</p>}</div>
          {note.key && <Key kind="primary" onClick={() => onMessage(note.key!.role)}>{note.key.label}</Key>}
        </div>
      )}
      {finished
        ? <ResultCard team={team} map={map} model={model} data={findings} waiting={waiting} onFindings={onFindings}
            onReview={(role) => onReview(team, role)} onTerminal={onSelectAgent} />
        : findings && <FindingsLine all={findings.findings} onOpen={onFindings} />}
      {map.panes.length > 0 && <TeamView team={team} map={map} model={model} findings={findings} onSelect={onSelectAgent} />}
      <section className="overview-did" data-testid="assieme-today" aria-label="What Assieme did today">
        <div className="overview-did-head">
          <AssiemeBadge />
          <span className="grow">{heading}</span>
          {!watchOnly && <button type="button" className="overview-link" onClick={onOpenFixes}>Automatic fixes: {fixesOn ? "on" : "off"} ›</button>}
          {fixes.length > 0 && <button type="button" className="overview-link strong" onClick={onSeeAll}>See all in Activity ›</button>}
        </div>
        {!fixes.length && todays.filter((r) => !FIXES.includes(r.action)).slice(0, 3).reverse().map((r, i) => (
          <div className="overview-step" key={r.id ?? `s${i}`}><span className="fix-at">{r.at}</span><span className="grow">{withAgent(r.title, r.agent)}</span><span className="done"><StatusMark state="done" />Done</span></div>
        ))}
        {fixes.slice(0, 3).map((r, i) => <FixRow key={r.id ?? i} row={r} team={team} onChanged={onRefresh} />)}
        {starting && (
          <>
            <div className="overview-step"><span className="fix-at" /><span className="grow">Watching your agents</span><span className="done"><StatusMark state="done" />Watching</span></div>
            <p className="overview-explain">When an agent makes no progress, repeats a refused command or fills its memory, Assieme fixes it on its own and
              lists what it did here. If a fix doesn’t work, Assieme pauses the agent and asks you.</p>
          </>
        )}
        {quietSoFar && allQuiet && !finished && !watchOnly && live.length > 0 && (
          <div className="overview-watching">
            <span className="watching-head"><AssiemeBadge /> Watching {plural(live.length, "agent")}</span>
            <span className="watching-checks">
              <span><StatusMark state="done" />Every agent making progress</span>
              <span><StatusMark state="done" />No refused commands</span>
              <span><StatusMark state="done" />No agent’s memory is full</span>
            </span>
          </div>
        )}
      </section>
      {others.length > 0 && (
        <div className="overview-others">
          <span className="grow">Ready to review in other teams: <code>{otherTeams[0]}</code>{otherTeams.length > 1 && ` and ${plural(otherTeams.length - 1, "other")}`}, {plural(others.reduce((n, w) => n + w.ahead, 0), "change")}</span>
          <TextAction onClick={() => onReview(others[0].team, others[0].role)}>Review ›</TextAction>
        </div>
      )}
      {limits && budget && <DailyLimits team={team} budget={budget} onClose={() => { setLimits(false); onRefresh(); }} />}
    </div>
  );
}
