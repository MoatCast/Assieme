// Team overview (Paper "Main window": team overview, team starting, first team, all quiet with the one-time notice):
// the task and how far it is, one card for what needs the person or the result, the findings, then Score or Flow with
// what Assieme did today.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { getSettings, runFound, setSetting, type CutOffTeam, type FindingsData, type ReviewWaiting, type TeamMap } from "./bridge";
import Flow from "./Flow";
import { bare, isGroup, STARTING, teamFinished, type ListModel, type Row } from "./listModel";
import NewInstruction from "./NewInstruction";
import ResultCard, { HighFindings } from "./ResultCard";
import Score, { type ViewProps } from "./Score";
import { useTimeline } from "./TeamMap";
import { AssiemeBadge, IconButton, Key, Segmented, TextAction, Tooltip } from "./ui";
import "./TeamOverview.css";
import type { Answer } from "./answers";
import { clock, errorText, plural, taskTitle } from "./format";
import { useTask } from "./useTask";
import { useTeamCard } from "./useTeamCard";

const flat = (items: ListModel["working"]): Row[] => items.flatMap((x) => (isGroup(x) ? x.rows : [x]));

type View = "score" | "flow";
const VIEWS = [{ value: "score" as View, label: "Score", tip: "Each agent over time" }, { value: "flow" as View, label: "Flow", tip: "How work moves between agents" }];
const CHANGED = "assieme-choice"; // this window: the storage event only reaches the other windows

/** One choice for every team and window, kept like the musicians' setting (musicianMode.ts). The first of `values` is the
 *  default and is not stored. */
function useStored<T extends string>(key: string, values: readonly [T, ...T[]]): [T, (v: T) => void] {
  const saved = () => {
    try {
      return values.find((v) => v === localStorage.getItem(key)) ?? values[0];
    } catch {
      return values[0];
    }
  };
  const [value, setValue] = useState(saved);
  useEffect(() => {
    const follow = () => setValue(saved());
    const fromOther = (e: StorageEvent) => (e.key === key || e.key === null) && follow();
    window.addEventListener(CHANGED, follow);
    window.addEventListener("storage", fromOther);
    return () => {
      window.removeEventListener(CHANGED, follow);
      window.removeEventListener("storage", fromOther);
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  return [value, (v) => {
    try {
      if (v === values[0]) localStorage.removeItem(key);
      else localStorage.setItem(key, v);
      window.dispatchEvent(new Event(CHANGED));
    } catch {
      setValue(v); // storage refused: the choice lasts until the screen closes
    }
  }];
}

/** The team over the day, as Score or Flow, from one reading of the timeline. */
function TeamView({ team, map, day, ...rest }: {
  team: string; map: TeamMap; day: ReturnType<typeof useTimeline>; finished: boolean;
} & Pick<ViewProps, "onSelect" | "starting" | "watch" | "fixesOn" | "onActivity" | "onOpenFixes">) {
  const [view, setView] = useStored<View>("assieme.overviewView", ["score", "flow"]);
  const [help, setHelp] = useStored("assieme.helpOpen", ["closed", "open"]);
  // The control sits in the view it changes: focus follows it into the next one.
  const box = useRef<HTMLDivElement>(null);
  const moved = useRef(false);
  useLayoutEffect(() => {
    if (moved.current) box.current?.querySelector<HTMLElement>(`:scope > :not([inert]) [data-value="${view}"]`)?.focus();
    moved.current = false;
  }, [view]);
  const props = {
    team, map, ...rest, ...day, helpOpen: help === "open", onHelpOpen: (open: boolean) => setHelp(open ? "open" : "closed"),
    switcher: <Segmented size="sm" label="View" value={view} onChange={(v) => { moved.current = v !== view; setView(v); }} options={VIEWS} />,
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

/** The task as the page's title, or the team's name. Pointing at it says the whole task where the title shows less. */
export function TaskTitle({ team, task }: { team: string; task: string | null }) {
  const title = task ? taskTitle(task) : team;
  const h = useRef<HTMLHeadingElement>(null);
  const [cut, setCut] = useState(false); // longer than its two lines
  useLayoutEffect(() => { if (h.current) setCut(h.current.scrollHeight > h.current.clientHeight + 1); });
  const heading = <h2 ref={h}>{title}</h2>;
  const whole = task?.trim().replace(/^#+\s+|\.$/g, "");
  return whole && (cut || whole !== title) ? <Tooltip text={task}>{heading}</Tooltip> : heading;
}

/** Paper TaskHeader: the task, and how far it is. */
export function TaskHeader({ team, map, starting, action }: {
  team: string; map: TeamMap;
  /** How many agents start; 0 once one runs. */
  starting: number;
  action: React.ReactNode;
}) {
  const task = useTask(team);
  const { tasks: t } = map;
  const line = starting ? `${plural(starting, "agent")} ${starting === 1 ? "is" : "are"} starting` : t && `${t.done} of ${plural(t.total, "task")} done`;
  return (
    <div className="overview-head">
      <div className="overview-title">
        <TaskTitle team={team} task={task} />
        {line && <p>{line}</p>}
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
  /** Open an agent with typing in its terminal, or at its question. */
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
  const watchOnly = map.found && !map.run_by_assieme;
  const finished = teamFinished(model);
  // An agent that starts has no terminal yet: it stands in the views from the first moment, in the team's own order.
  const startingRoles = flat(model.working).filter((r) => r.line === STARTING).map((r) => r.role);
  const order = map.nodes.map((n) => n.role);
  const agents = [...map.panes, ...startingRoles.filter((r) => !map.panes.some((p) => p.role === r)).map(bare)];
  if (startingRoles.length) agents.sort((a, b) => order.indexOf(a.role) - order.indexOf(b.role));
  const watch = finished || watchOnly || !fixesOn ? null
    : { quiet: !model.needs.length && !model.paused.length && !model.stale && !live.some((p) => p.state === "at-limit" || p.state === "waiting"), checkedAt: clock(new Date(answeredAt)) };
  const shown = { ...map, panes: agents };
  const day = useTimeline(team, shown);
  const { card, notice: sent } = useTeamCard({ team, map, model, cut, watchOnly, answers, onAnswer, onMessage, onChanged: onRefresh, onFailed });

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
          <div className="grow"><b>Assieme now fixes problems on its own</b>
            <div>If a fix doesn’t work, it pauses the agent and asks you. <TextAction size="sm" onClick={onOpenFixes}>Change in Settings › Fixes</TextAction></div></div>
          <IconButton icon="close" aria-label="Close notice" onClick={() => { setNotice(false); void setSetting("fixes_notice", false).catch(() => {}); }} />
        </div>
      )}
      <TaskHeader team={team} map={map} starting={starting ? model.startingCount || map.nodes.length : 0}
        action={<NewInstruction map={map} model={model} onMessage={onMessage} onNewTask={onNewTask} onOtherApps={onOtherApps} />} />
      {card}
      {finished && !card
        ? <ResultCard team={team} map={map} model={model} data={findings} waiting={waiting} onFindings={onFindings}
            onReview={(role) => onReview(team, role)} onTerminal={onSelectAgent} />
        : findings && <HighFindings all={findings.findings} onOpen={onFindings} />}
      {agents.length > 0 && <TeamView team={team} map={shown} day={day} finished={finished} starting={startingRoles} watch={watch} onSelect={onSelectAgent} fixesOn={fixesOn}
        onActivity={onSeeAll} onOpenFixes={watchOnly ? undefined : onOpenFixes} />}
      {sent}
    </div>
  );
}
