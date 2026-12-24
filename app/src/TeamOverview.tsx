// Team overview (Paper "Main window": team overview, team starting, first team, all quiet with the one-time notice):
// the task and how far it is, one card for what needs the person or the result, the findings, then Score or Flow with
// what Assieme did today.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { getSettings, runFound, setSetting, teamTask, type CutOffTeam, type FindingsData, type ReviewWaiting, type TeamMap } from "./bridge";
import DailyLimits, { earlyWarning } from "./DailyLimits";
import Flow from "./Flow";
import { bare, isGroup, STARTING, teamFinished, type ListModel, type Row } from "./listModel";
import NewInstruction from "./NewInstruction";
import ResultCard, { FindingsLine } from "./ResultCard";
import Score, { type ViewProps } from "./Score";
import { useTimeline } from "./TeamMap";
import { AssiemeBadge, Key, Segmented, TextAction } from "./ui";
import "./TeamOverview.css";
import type { Answer } from "./answers";
import { clock, errorText, plural, tokens } from "./format";
import { scoreModel, when } from "./teamView";
import { useTeamCard } from "./useTeamCard";

const flat = (items: ListModel["working"]): Row[] => items.flatMap((x) => (isGroup(x) ? x.rows : [x]));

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
function TeamView({ team, map, day, ...rest }: {
  team: string; map: TeamMap; day: ReturnType<typeof useTimeline>; finished: boolean;
} & Pick<ViewProps, "onSelect" | "starting" | "watch" | "fixesOn" | "onActivity" | "onOpenFixes">) {
  const [view, setView] = useView();
  // The control sits in the view it changes: focus follows it into the next one.
  const box = useRef<HTMLDivElement>(null);
  const moved = useRef(false);
  useLayoutEffect(() => {
    if (moved.current) box.current?.querySelector<HTMLElement>(`:scope > :not([inert]) [data-value="${view}"]`)?.focus();
    moved.current = false;
  }, [view]);
  const props = {
    team, map, ...rest, ...day,
    switcher: <Segmented size="sm" label="View" value={view} onChange={(v) => { moved.current = v !== view; setView(v); }}
      options={VIEWS.map((v) => ({ value: v.value, label: <span title={v.tip}>{v.name}</span> }))} />,
  };
  // Both stand in one place, the other one unseen, so the page does not move when the person switches.
  const slot = (v: View) => ({ inert: v !== view, style: v === view ? undefined : { visibility: "hidden" as const } });
  return (
    <div className="overview-view" ref={box}>
      <div {...slot("score")}><Score key={team} {...props} /></div>
      <div {...slot("flow")}><Flow key={team} {...props} /></div>
    </div>
  );
}

/** Paper TaskHeader: the task, how far it is, since when it runs, and the day's tokens, which open the daily limits. */
function TaskHeader({ team, map, starting, ended, action, onLimits }: {
  team: string; map: TeamMap;
  /** How many agents start; 0 once one runs. */
  starting: number;
  /** When a finished team finished; null while it isn't known. */
  ended?: number | null;
  action: React.ReactNode; onLimits: () => void;
}) {
  const [task, setTask] = useState<string | null>(null);
  useEffect(() => {
    let stopped = false;
    setTask(null);
    teamTask(team).then((t) => !stopped && setTask(t.task || null), () => {}); // no brief: the team's name stands there
    return () => { stopped = true; };
  }, [team]);
  const now = Date.now();
  const { tasks: t, budget, running_min: ran } = map;
  const start = map.started_ms ?? (ran == null ? null : now - ran * 60_000); // the brain's start: now minus whole minutes drifts
  const cap = budget?.allowed ?? budget?.limit ?? null;
  const parts = [
    t && `${t.done} of ${plural(t.total, "task")} done${t.review ? `, ${t.review} in review` : ""}`,
    starting ? `${plural(starting, "agent")} ${starting === 1 ? "is" : "are"} starting`
      : start === null ? null : ended === undefined ? `Running since ${when(start, now)}` : ended && `Ran from ${when(start, now)} to ${when(ended, now)}`,
  ].filter(Boolean);
  return (
    <div className="overview-head">
      <div className="overview-title">
        <h2 title={task ?? undefined}>{task ?? team}</h2>
        <p>{parts.join(" · ")}{budget && <>{parts.length > 0 && " · "}
          <button type="button" title={earlyWarning(team, budget.used, cap, budget.warn_at) ?? undefined} onClick={onLimits}>
            {cap ? `${tokens(budget.used)} of ${tokens(cap)}` : tokens(budget.used)} tokens today ›</button></>}</p>
      </div>
      {action}
    </div>
  );
}

export default function TeamOverview({ team, map, model, findings, waiting, starting = false, answeredAt = Date.now(), cut, onSelectAgent, onMessage, onFindings, onNewTask, onOtherApps,
  onSeeAll, onReview, onRefresh, onOpenFixes, onFailed, answers, onAnswer }: {
  /** What the person answered, by team/role. */
  answers: Record<string, Answer | null>; onAnswer: (role: string, a: Answer | null) => void;
  team: string;
  map: TeamMap;
  model: ListModel;
  /** null while unknown. */
  findings: FindingsData | null;
  waiting: ReviewWaiting[];
  /** Every agent still starting (Paper "team starting"). */
  starting?: boolean;
  /** When the brain last answered. */
  answeredAt?: number;
  /** The team's agents that didn't come back after a restart, a crash or a quit. */
  cut?: CutOffTeam;
  onSelectAgent: (role: string) => void;
  /** Open an agent with typing in its "Tell …" field, or at its question. */
  onMessage: (role: string) => void;
  /** The findings, or one of them. */
  onFindings: (finding?: number) => void;
  onNewTask: () => void;
  onOtherApps: () => void;
  onSeeAll: () => void;
  onReview: (team: string, role: string) => void;
  onRefresh: () => void;
  onOpenFixes: () => void;
  /** An action on the card failed: why, or "" once one worked. */
  onFailed: (text: string) => void;
}) {
  const [limits, setLimits] = useState(false);
  const [notice, setNotice] = useState(false);
  const [fixesOn, setFixesOn] = useState(true);
  const [handOverError, setHandOverError] = useState("");

  useEffect(() => {
    let stopped = false;
    setHandOverError("");
    getSettings().then((s) => {
      if (stopped || !s) return;
      setFixesOn(Object.values(s.fixes ?? {}).some((m) => m !== "off"));
      setNotice(!!s.fixes_notice);
    }, () => {});
    return () => { stopped = true; };
  }, [team]);

  const handOver = async () => {
    setHandOverError("");
    try {
      await runFound(team, true);
    } catch (e) {
      setHandOverError(errorText(e));
    }
    onRefresh();
  };

  const live = map.panes.filter((p) => p.state !== "exited");
  const budget = map.budget ?? null;
  const others = waiting.filter((w) => w.team !== team);
  const otherTeams = [...new Set(others.map((w) => w.team))];
  const watchOnly = map.found && !map.run_by_assieme;
  const finished = teamFinished(model);
  // An agent that starts has no terminal yet: it stands in the views from the first moment, in the team's own order.
  const startingRoles = flat(model.working).filter((r) => r.line === STARTING).map((r) => r.role);
  const order = map.nodes.map((n) => n.role);
  const agents = [...map.panes, ...startingRoles.filter((r) => !map.panes.some((p) => p.role === r)).map(bare)];
  if (startingRoles.length) agents.sort((a, b) => order.indexOf(a.role) - order.indexOf(b.role));
  const watch = finished || watchOnly || !fixesOn ? null
    : { quiet: !model.needs.length && !model.stale && !live.some((p) => p.state === "at-limit" || p.state === "waiting"), checkedAt: clock(new Date(answeredAt)) };
  const shown = { ...map, panes: agents };
  const day = useTimeline(team, shown);
  // the end of a finished team, as the Score's axis has it
  const over = finished && day.timeline && day.timeline.ready !== false ? scoreModel({ map: shown, timeline: day.timeline, now: day.now, finished, range: "day" }) : null;
  const ended = !finished ? undefined : over?.rows.some((r) => r.bars.length) ? over.to : null;
  const { card, notice: sent } = useTeamCard({ team, map, model, cut, watchOnly, answers, onAnswer, onMessage, onChanged: onRefresh, onFailed, onOpenFixes });

  return (
    <div className="overview">
      {watchOnly ? (
        <div className="overview-notice">
          <AssiemeBadge />
          <div className="grow">Assieme only watches this team. Let it run the team to fix problems on its own.
            {handOverError && <span className="overview-error" role="alert">{handOverError}</span>}</div>
          <Key size="sm" onClick={() => void handOver()}>Let Assieme run this team</Key>
        </div>
      ) : notice && (
        <div className="overview-notice">
          <AssiemeBadge />
          <div className="grow"><b>Assieme now fixes problems on its own:</b> agents making no progress, full memory, refused commands. If a fix doesn’t work, it pauses the agent and asks you. Each fix is listed below.
            <div><TextAction align="start" onClick={onOpenFixes}>Change in Settings › Fixes</TextAction></div></div>
          <Key size="sm" onClick={() => { setNotice(false); void setSetting("fixes_notice", false).catch(() => {}); }}>Close notice</Key>
        </div>
      )}
      <TaskHeader team={team} map={map} starting={starting ? agents.length || map.nodes.length : 0} ended={ended} onLimits={() => setLimits(true)}
        action={<NewInstruction map={map} model={model} onMessage={onMessage} onNewTask={onNewTask} onOtherApps={onOtherApps} />} />
      {card}
      {finished && !card
        ? <ResultCard team={team} map={map} model={model} data={findings} waiting={waiting} onFindings={onFindings}
            onReview={(role) => onReview(team, role)} onTerminal={onSelectAgent} />
        : findings?.findings.length ? <FindingsLine all={findings.findings} items={card ? 0 : 3} onOpen={onFindings} />
        : !card && (starting || findings) && <p className="overview-place">{starting ? "Each agent’s line begins when it starts work." : "Questions and findings from your agents appear here"}</p>}
      {agents.length > 0 && <TeamView team={team} map={shown} day={day} finished={finished} starting={startingRoles} watch={watch} onSelect={onSelectAgent} fixesOn={fixesOn}
        onActivity={onSeeAll} onOpenFixes={watchOnly ? undefined : onOpenFixes} />}
      {others.length > 0 && (
        <div className="overview-others">
          <span className="grow">Ready to review in other teams: <code>{otherTeams[0]}</code>{otherTeams.length > 1 && ` and ${plural(otherTeams.length - 1, "other")}`}, {plural(others.reduce((n, w) => n + w.ahead, 0), "change")}</span>
          <TextAction onClick={() => onReview(others[0].team, others[0].role)}>Review ›</TextAction>
        </div>
      )}
      {limits && budget && <DailyLimits team={team} budget={budget} onClose={() => { setLimits(false); onRefresh(); }} />}
      {sent}
    </div>
  );
}
