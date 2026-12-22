// Team overview (Paper "Main window": team overview, team starting, first team, all quiet with the one-time notice):
// the task and the day's tokens, the stage as the team map, what Assieme did today, then "Today, agent by agent".
import { useEffect, useState } from "react";
import { getSettings, runFound, setSetting, teamTask, type ReviewWaiting, type TeamMap } from "./bridge";
import DailyLimits, { earlyWarning } from "./DailyLimits";
import FixRow from "./FixRow";
import { dayKey, sentence, tokens } from "./format";
import { useMusicianMode } from "./musicianMode";
import Stage, { useStageShown } from "./Stage";
import TodayTimeline from "./TeamMap";
import { withAgent } from "./Activity";
import { AssiemeBadge, Key, StatusMark, TextAction } from "./ui";
import "./TeamOverview.css";
import { clock, plural } from "./format";

const FIXES = ["nudge", "compact", "tell", "quiet"];

/** "running since 11:20" after an hour, "started at 14:10" before; "starting" while every agent starts. */
function since(map: TeamMap, starting: boolean, now = new Date()) {
  if (starting) return "starting";
  if (map.running_min == null) return "";
  const at = clock(new Date(map.started_ms ?? now.getTime() - map.running_min * 60_000)); // the brain's start: now minus whole minutes drifts
  return map.running_min >= 60 ? `running since ${at}` : `started at ${at}`;
}

export default function TeamOverview({ team, map, waiting, starting = false, selected = null, onSelectAgent, onOpenGroup, onSeeAll, onReview,
  onRefresh, onOpenFixes }: {
  team: string;
  map: TeamMap;
  waiting: ReviewWaiting[];
  /** Every agent still starting (Paper "team starting"). */
  starting?: boolean;
  selected?: string | null;
  onSelectAgent: (role: string) => void;
  onOpenGroup?: (group: string) => void;
  onSeeAll: () => void;
  onReview: (team: string, role: string) => void;
  onRefresh: () => void;
  onOpenFixes: () => void;
}) {
  const [notice, setNotice] = useState(false);
  const [limits, setLimits] = useState(false);
  const [task, setTask] = useState<string | null>(null);
  const [fixesOn, setFixesOn] = useState(true);
  const [stageShown, setStageShown] = useStageShown();
  const mode = useMusicianMode();

  useEffect(() => {
    let stopped = false;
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
    await runFound(team, true).catch(() => {});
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
  const stage = mode !== "off" && !map.unreachable && map.nodes.length > 0;
  const quietSoFar = !starting && !fixes.length;
  // Paper "all quiet": nobody waits on you and nobody is stuck, so the checks can all say yes. The brain's needs-you
  // (asking, stuck, waiting, or paused after a fix), and an agent held at a limit isn't making progress either.
  const allQuiet = !live.some((p) => ["asking", "stuck", "waiting", "at-limit"].includes(p.state) || p.paused_by_fix || p.asks_fix);
  const lines = starting ? Object.fromEntries(map.nodes.map((n) => [n.role, "Starting…"]))
    : quietSoFar && live.some((p) => p.detail) ? Object.fromEntries(live.map((p) => [p.role, p.detail])) : undefined;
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
          <span className="grow">Assieme only watches this team. Let it run the team to fix problems on its own.</span>
          <Key size="sm" onClick={() => void handOver()}>Let Assieme run this team</Key>
        </div>
      )}
      <div className="overview-head">
        <div className="overview-title">
          <h2>Team overview</h2>
          <p>{task && <>Task: <b>{sentence(task)}</b> </>}{[plural(starting ? map.nodes.length : live.length, "agent"), since(map, starting)].filter(Boolean).join(", ")}</p>
          {starting && !fixes.length && <p className="overview-quiet">No problems yet</p>}
          {budget && (
            <div className="overview-limit">
              {cap ? (
                <>
                  <i className="limit-bar" role="img" aria-label={`${Math.min(100, Math.round((100 * budget.used) / cap))}% of today’s limit used`}>
                    <i className={budget.used >= cap ? "full" : ""} style={{ width: `${Math.min(100, (100 * budget.used) / cap)}%` }} />
                  </i>
                  <span>{tokens(budget.used)} of {tokens(cap)} tokens today</span>
                </>
              ) : map.spend ? <span>{tokens(map.spend.tokens)} tokens today</span> : null}
              <button type="button" className="overview-change" onClick={() => setLimits(true)}>Change…</button>
            </div>
          )}
          {budget && team && earlyWarning(team, budget.used, cap, budget.warn_at) && <p className="overview-warning">{earlyWarning(team, budget.used, cap, budget.warn_at)}</p>}
        </div>
        {stage && stageShown && <Key size="sm" className="stage-hide" onClick={() => setStageShown(false)}>Hide the stage</Key>}
      </div>
      {stage && stageShown && (
        <Stage team={team} nodes={map.nodes} edges={map.edges} groups={map.groups} selected={selected}
          checking={map.done.filter((r) => r.outcome === "checking" && r.agent).map((r) => r.agent!)} onSelect={onSelectAgent} onOpenGroup={onOpenGroup} />
      )}
      {stage && !stageShown && (
        <div className="stage-shown-bar"><span>The stage is hidden</span><TextAction onClick={() => setStageShown(true)}>Show the stage</TextAction></div>
      )}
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
        {quietSoFar && allQuiet && !watchOnly && live.length > 0 && (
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
      <div className="overview-lower">
        <TodayTimeline team={team} map={map} lines={lines} />
        {others.length > 0 && (
          <div className="overview-others">
            <span className="grow">Ready to review in other teams: <code>{otherTeams[0]}</code>{otherTeams.length > 1 && ` and ${plural(otherTeams.length - 1, "other")}`}, {plural(others.reduce((n, w) => n + w.ahead, 0), "change")}</span>
            <TextAction onClick={() => onReview(others[0].team, others[0].role)}>Review ›</TextAction>
          </div>
        )}
      </div>
      {limits && budget && <DailyLimits team={team} budget={budget} onClose={() => { setLimits(false); onRefresh(); }} />}
    </div>
  );
}
