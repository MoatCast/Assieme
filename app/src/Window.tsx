// One window (spec 2026-11-20): the list of agents on the left, the panel for the selected row on the right.
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { asked, type Answer } from "./answers";
import { agentWindow, clearRecentTeams, paneAct, recentTeams, teamBringBack, teamStartAgain, type CutOffTeam, type DiscardResult, type MergeResult, type RecentTeam, type ReviewWaiting, type Starting, type TaskDraft, type TeamMap } from "./bridge";
import { useDelivery } from "./MessageWaiting";
import WindowPanel from "./WindowPanel";
import AgentList, { VIEWS, WaitingWork, type Selection, type View } from "./AgentList";
import CutOff, { reason } from "./CutOff";
import CommandPalette, { type PaletteAction } from "./CommandPalette";
import { IconButton, Key, MenuItem, Sheet, Spinner, StatusMark, TextAction } from "./ui";
import { MoreMenu, StartFresh } from "./AgentPanelMenu";
import Offline from "./Offline";
import PlanBars from "./PlanBars";
import Review from "./Review";
import { names } from "./StopTeamSheet";
import { useFindings } from "./Findings";
import { isOpen } from "./findingText";
import { listModel, teamFinished, type ListModel } from "./listModel";
import { waitingInOrder } from "./mergeOrder";
import { useMarks } from "./marks";
import { useTeamMap } from "./useTeamMap";
import { useWindowKeys } from "./useWindowKeys";
import { rows, useWindowSelection, type OpenLink, type Undone } from "./useWindowSelection";
import GettingStarted, { tickStep } from "./GettingStarted";
import "./Window.css";
import "./WindowPanels.css";
import type { Past } from "./FinishedCard";
import { clock, dayKey, errorText, plural, didNotFinish } from "./format";

const FIXED_SHOWS_MIN = 10;

/** Minutes from "HH:MM" today to now; null when it can't be read. */
function minutesSince(hhmm: string | null, now: Date) {
  const [h, m] = (hhmm ?? "").split(":").map(Number);
  if (!hhmm || Number.isNaN(h) || Number.isNaN(m)) return null;
  const at = new Date(now);
  at.setHours(h, m, 0, 0);
  return (now.getTime() - at.getTime()) / 60000;
}

/** Fixes that worked in the last 10 minutes and whose row the person hasn't selected since: role → "HH:MM". */
function fixedRecently(map: TeamMap, dismissed: Set<string>, now: Date) {
  const out: Record<string, string> = {};
  for (const r of map.done) {
    if (!r.agent || r.outcome !== "fixed" || r.day !== dayKey(now) || out[r.agent] || dismissed.has(r.id ?? "")) continue;
    const m = minutesSince(r.outcome_at, now);
    if (m !== null && m >= 0 && m <= FIXED_SHOWS_MIN) out[r.agent] = r.outcome_at!;
  }
  return out;
}

/** What changed since the last poll, said politely: new Needs-you rows and fix outcomes. */
function changes(before: TeamMap, after: TeamMap, beforeModel: ListModel, afterModel: ListModel) {
  const said: string[] = [];
  const had = new Set(beforeModel.needs.map((r) => r.role));
  for (const r of afterModel.needs) if (!had.has(r.role)) said.push(`${r.role} needs you`);
  const was = new Map(before.done.map((r) => [r.id, r.outcome]));
  for (const r of after.done) {
    if (!r.agent || was.get(r.id) === r.outcome) continue;
    if (r.outcome === "fixed") said.push(`${r.agent}: Fixed by Assieme`);
    if (r.outcome === "still_stuck") said.push(`${r.agent}: still stuck after Assieme's fix`);
  }
  return said.join(". ");
}

/** "Last at 20:33" today; "Last on 8 Nov" on an earlier day, so an old entry never reads as today's. */
export function lastActivity(at?: string | null, day?: string | null, today = dayKey(new Date())): string {
  if (!at) return "";
  if (!day || day === today) return `Last at ${at}`;
  const [y, m, d] = day.split("-").map(Number);
  return `Last on ${new Date(y, m - 1, d).toLocaleDateString("en-GB", { day: "numeric", month: "short" })}`;
}

/** The list hidden by its button in the top bar: remembered, unlike an agent at full size. */
const LIST_KEY = "assieme.listHidden";

/** Below this width the window takes Paper's "Narrow window 750" layout: a 264 px list and no history column. */
export const NARROW_BELOW = 1024;
function useWindowSize() {
  const [size, setSize] = useState(() => ({ width: window.innerWidth, height: window.innerHeight }));
  useEffect(() => {
    const on = () => setSize({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  return size;
}

export default function Window({ team, opening = null, bar = null, starting, open, pollMs = 5000, boardKey = 0, paletteKey = 0, onNewTeam, onNewTask, onMerged, onDiscarded, undone,
  onOpenFixes = () => {}, onSettings = () => {}, onHelp = () => {}, onAddAgent, onStopTeam, onTeamBrief, onFolders, onWaiting, onAddTasks, onOtherApps, cutOff = [], onCutOffStarted = () => {} }: {
  team: string | null;
  /** Without a team: the one just started, until the service says what runs. */
  opening?: string | null;
  /** The place in the top bar for the button that hides the list. */
  bar?: HTMLElement | null;
  /** Teams that were cut off, each offered back; `onCutOffStarted` when one starts. */
  cutOff?: CutOffTeam[];
  onCutOffStarted?: (team: string) => void;
  starting: Starting[];
  open: OpenLink | null;
  pollMs?: number;
  boardKey?: number;
  /** Command Palette in the View menu: each change opens the palette. */
  paletteKey?: number;
  onNewTeam: () => void;
  onNewTask: () => void;
  /** A merge from the panel's review: the app-wide notice with Undo. `of`: whose work it was, also with no team shown. */
  onMerged: (m: MergeResult, of: string) => void;
  /** A merge was undone (bug 59): its agent's change is back to review. */
  undone?: Undone | null;
  onDiscarded: (text: string, result: DiscardResult | undefined, of: string) => void;
  /** Settings › Fixes, from Team overview's one-time notice. */
  onOpenFixes?: () => void;
  /** ⌘, and the palette's Settings. */
  onSettings?: () => void;
  /** Help › Getting started was chosen: its card is in this window. */
  onHelp?: () => void;
  /** The New task panel, filled in from findings. */
  onAddTasks?: (drafts: TaskDraft[], addAgent?: boolean) => void;
  /** Settings, at "Use Assieme from other apps". */
  onOtherApps?: () => void;
  /** The palette's "Add a builder to this team"; left out while no team runs. */
  onAddAgent?: () => void;
  /** The palette's "Stop team…": Shell's stop sheet. */
  onStopTeam?: () => void;
  /** Team brief, from Getting started's "Read the team’s goal and decisions in Team brief". */
  onTeamBrief?: () => void;
  /** The team menu, where folders are made. */
  onFolders?: () => void;
  /** Every team's work to review, for the team menu. */
  onWaiting?: (waiting: ReviewWaiting[]) => void;
}) {
  const { map, answeredAt, waiting, offline, error, refresh } = useTeamMap(team, pollMs);
  useEffect(() => onWaiting?.(waiting), [waiting]); // eslint-disable-line react-hooks/exhaustive-deps -- once an answer
  const { width, height } = useWindowSize();
  const narrow = width < NARROW_BELOW || undefined;
  const [dismissed, setDismissed] = useState<Set<string>>(new Set());
  const [said, setSaid] = useState("");
  // An action that failed: shown in the panel, not only announced, until the next action or row
  const [failure, setFailure] = useState("");
  const failed = (e: unknown) => setFailure(errorText(e));
  const [full, setFull] = useState(false);
  const [listHidden, setListHidden] = useState(() => localStorage.getItem(LIST_KEY) === "1");
  const hideList = (hide: boolean) => {
    setListHidden(hide);
    if (!hide) setFull(false);
    try { if (hide) localStorage.setItem(LIST_KEY, "1"); else localStorage.removeItem(LIST_KEY); } catch { /* not remembered */ }
  };
  const [palette, setPalette] = useState(false);
  // What was answered, by team/role: Team overview, the agent's panel and the palette show "Sent …" with Undo alike.
  const [answers, setAnswers] = useState<Record<string, Answer | null>>({});
  const onAnswer = (role: string, a: Answer | null) => setAnswers((all) => ({ ...all, [`${team}/${role}`]: a }));
  const last = useRef<{ map: TeamMap; model: ListModel } | null>(null);
  // about a task removed on the Findings page: held here, so it stays while the person goes elsewhere
  const [notice, setNotice] = useState<ReactNode>(null);

  // Paper "Merge order": what this window merged, and what Next left for later, in the order they were passed.
  const [passed, setPassed] = useState<{ team: string; role: string; merged?: string }[]>([]);
  const pass = (team: string, role: string, merged?: string) => setPassed((all) => {
    const i = all.findIndex((p) => p.team === team && p.role === role);
    return i < 0 ? [...all, { team, role, merged }] : all.map((p, j) => (j === i ? { ...p, merged } : p));
  });
  const unpass = (team: string, role: string) => setPassed((all) => all.filter((p) => p.team !== team || p.role !== role));
  const mergedAt = Object.fromEntries(passed.filter((p) => p.team === team && p.merged).map((p) => [p.role, p.merged!]));

  const findings = useFindings(team ?? "");
  const now = new Date();
  const recent = map ? fixedRecently(map, dismissed, now) : {};
  // This team runs again: its agents that didn't come back have their own rows and cards, not a strip.
  // The service offers no agent of a team while a start of it runs: those that aren't starting keep their place until it ends.
  const offered = cutOff.find((t) => t.team === team && t.live);
  const lastOffer = useRef(offered);
  if (offered || lastOffer.current?.team !== team) lastOffer.current = offered;
  const runs = starting.filter((s) => s.team === team && !s.done).flatMap((s) => s.roles.map((r) => r.role));
  const cut = useMemo(() => {
    const kept = !offered && runs.length ? lastOffer.current : undefined;
    const agents = kept?.agents.filter((a) => !runs.includes(a.role)) ?? [];
    return agents.length ? { ...kept!, agents } : offered;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [offered, runs.join(" "), team]);
  const model = useMemo(() => map && listModel(map, waiting, starting, recent, new Date(), findings?.findings, !!narrow, cut, mergedAt),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [map, waiting, starting, JSON.stringify(recent), findings, narrow, cut, passed, team]);
  const queue = useMemo(() => (team ? waiting : waitingInOrder(waiting)), [team, waiting]); // no team runs: the To review list
  const { sel, select: show, reviewing, review: onReview, closeReview, showMerged } = useWindowSelection({ model, team, open, waiting: queue, undone, refresh });
  useEffect(() => { if (undone) unpass(undone.team ?? team ?? "", undone.role); }, [undone]); // eslint-disable-line react-hooks/exhaustive-deps -- once an undo
  const merged = (m: MergeResult, of: string) => {
    showMerged(m, of);
    pass(of, m.role, clock(new Date()));
    onMerged(m, of);
    refresh();
  };
  // Merged work that waits again, after an undo or more work, is a change like the others; work left for later is until it goes.
  const past = passed.flatMap((p): Past[] => {
    if (p.team !== team || !p.merged !== !!model?.order.some((s) => s.roles.includes(p.role))) return [];
    const tests = waiting.find((w) => w.team === team && w.role === p.role)?.tests;
    const why = tests?.state !== "bad" ? "" : tests.failed ? `: ${plural(tests.failed, "test")} failed` : didNotFinish(tests) ? ": some tests did not finish" : ": tests failed";
    return [{ role: p.role, text: p.merged ? `Merged at ${p.merged}` : `Left for later${why}` }];
  });

  const select = (s: Selection) => {
    if (!team) return;
    show(s);
    setFailure("");
    if (s.kind === "agent" && map) {
      const ids = map.done.filter((r) => r.agent === s.role && r.outcome === "fixed").map((r) => r.id ?? "");
      if (ids.some((id) => !dismissed.has(id))) setDismissed(new Set([...dismissed, ...ids]));
    }
  };

  // "Message an agent": its panel takes the focus while it stays open, and not on a later visit.
  const [telling, setTelling] = useState<{ role: string; nonce: number } | null>(null);
  const message = (role: string) => { select({ kind: "agent", role }); setTelling({ role, nonce: Date.now() }); };
  const told = !!telling && !reviewing && sel?.kind === "agent" && sel.role === telling.role;
  useEffect(() => { if (!told) setTelling(null); }, [told]);

  useEffect(() => setFull(false), [team]); // full size never carries over to another team
  useEffect(() => setNotice(null), [team]);

  useEffect(() => {
    if (!map || !model) return;
    const prev = last.current;
    if (prev && prev.map.team === map.team && prev.map !== map) {
      const text = changes(prev.map, map, prev.model, model);
      if (text) setSaid(text);
    }
    last.current = { map, model };
  }, [map, model]);

  // An offer leaves while its team starts, so why an agent didn't return is said here once the offer is back.
  const tried = useRef(new Set<string>());
  const listedOffers = useRef<string[]>([]);
  useEffect(() => {
    // it left the list, so it starts: from the offer, or from an agent's own card
    const left = listedOffers.current.filter((t) => !cutOff.some((c) => c.team === t));
    listedOffers.current = cutOff.map((t) => t.team);
    left.forEach((t) => tried.current.add(t));
    if (left.length) setSaid(""); // the same reason twice is said twice
    const back = cutOff.filter((t) => tried.current.has(t.team) && t.agents.some((a) => a.problem));
    if (!back.length) return;
    back.forEach((t) => tried.current.delete(t.team));
    setSaid(back.flatMap((t) => t.agents.filter((a) => a.problem).map(reason)).join(" "));
  }, [cutOff]);
  const noList = listHidden || (full && sel?.kind === "agent");
  const selectedRole = sel?.kind === "agent" ? sel.role : null;
  const toReview = team ? waiting.find((w) => w.team === team && w.role === selectedRole) ?? waiting.find((w) => w.team === team) ?? null : null;
  const reviewNow = () => toReview && onReview(toReview.team, toReview.role);
  const delivery = useDelivery(team, setSaid, refresh);
  // Only with the agent's bar on screen, where the result shows: not under a review, nor for an agent Assieme only watches.
  const sendHeld = team && selectedRole && map && !reviewing && !(map.found && !map.run_by_assieme)
    ? () => { setFailure(""); void delivery.deliver(selectedRole); } : undefined;
  const marks = useMarks(team);
  const isMarked = !!selectedRole && marks.on.includes(selectedRole);
  const mark = selectedRole ? () => { marks.toggle(selectedRole); setSaid(`${selectedRole} is ${isMarked ? "no longer marked" : "marked for follow-up"}`); } : undefined;
  const { list, panel, listed, onListKey, goAgent, goView, nextNeeds, nextMarked } = useWindowKeys({
    team, model, sel, select, showList: () => hideList(false), toggleList: () => hideList(!noList), enabled: !palette,
    palette: () => setPalette(true), newTeam: onNewTeam, settings: onSettings,
    review: toReview ? reviewNow : undefined, sendHeld, mark,
  });
  const actions: PaletteAction[] = [
    ...(team ? [{ label: "Go to what needs you", key: "⌘J", run: nextNeeds }] : []),
    ...(team && onAddAgent && !map?.stopped ? [{ label: "Add a builder to this team", run: onAddAgent }] : []),
    { label: "New team…", key: "⌘N", run: onNewTeam },
    ...(toReview ? [{ label: "Review changes", key: "⌘⌥R", run: reviewNow }] : []),
    ...(sendHeld ? [{ label: "Send held messages", key: "⌘⇧M", run: sendHeld }] : []),
    ...(mark ? [{ label: isMarked ? `Remove the mark from ${selectedRole}` : `Mark ${selectedRole} for follow-up`, key: "⌘⇧L", run: mark }] : []),
    ...(team && onStopTeam && !map?.stopped ? [{ label: `Stop \`${team}\`…`, run: onStopTeam }] : []),
    ...(team ? VIEWS.map((v) => ({ label: v.label, key: v.key, run: () => goView(v.view) })) : []),
    { label: "Settings", key: "⌘,", run: onSettings },
  ];
  // Answers: each open question, then its options, "planner: 1 Behind a flag".
  const options: PaletteAction[] = (map?.panes ?? []).filter((p) => p.state === "asking" && p.fix).flatMap((p) =>
    p.fix!.buttons.filter((b) => b.kind === "answer" || b.kind === "menu").map((b, i) => ({
      label: `\`${p.role}\`: ${i + 1} ${b.label}`, asks: `\`${p.role}\` asks: ${p.fix!.text}`,
      run: () => {
        goAgent(p.role);
        void paneAct({ team: team!, role: p.role, fix: p.fix!.id, button: b.id }).then((r) => {
          if (r.ok) onAnswer(p.role, { role: p.role, label: b.label, held: r.held ?? null, nonce: Date.now(), key: asked(p) });
          else setFailure(r.detail);
          refresh();
        }, failed);
      },
    })));
  useEffect(() => { if (paletteKey) setPalette(true); }, [paletteKey]);
  const paletteShown = palette && (
    <CommandPalette agents={listed.map((row, i) => ({ row, key: i < 9 ? `⌘${i + 1}` : null }))} actions={actions} answers={options}
      onAgent={goAgent} onClose={() => setPalette(false)} />
  );

  const reviewPanel = reviewing && (
    <Review key={`${reviewing.team}/${reviewing.role}`} team={reviewing.team} role={reviewing.role}
      from={sel?.kind === "agent" ? sel.role : reviewing.role} onBack={() => closeReview()}
      onMerged={(m) => merged(m, reviewing.team)}
      onDiscarded={(text, result) => { closeReview(reviewing); unpass(reviewing.team, reviewing.role); onDiscarded(text, result, reviewing.team); refresh(); }} />
  );

  const needing = noList ? model?.needs.length ?? 0 : 0; // with the list out of sight, its button says who waits
  const needWords = needing ? `${plural(needing, "agent")} ${needing === 1 ? "needs" : "need"} you` : "";
  const listButton = bar && createPortal(
    <IconButton icon="list" className={needing ? "needs" : ""} tip={noList ? "Show the list" : "Hide the list"} keys="⌃⌘S" onClick={() => hideList(!noList)}
      aria-label={[noList ? "Show the list" : "Hide the list", needWords].filter(Boolean).join(", ")}>{needWords && <><StatusMark state="needs" />{needWords}</>}</IconButton>, bar);

  const offer = <CutOff teams={cutOff.filter((t) => t !== offered)} full={!team} onStarted={onCutOffStarted} />;
  // Keyed, and in every state: VoiceOver speaks only a line that was there before its words.
  const spoken = <div key="said" role="status" aria-live="polite" className="sr-only">{said}</div>;
  if (!team && !opening) {
    const empty: ListModel = { starting: false, startingCount: 0, stopped: true, needs: [], working: [], paused: [], done: [], stale: false, toReview: 0, order: [], failed: null, notStarted: [] };
    // Keyed so it's read again when an offer goes: Leave it stopped moves the team there.
    const waits = <div className="list-empty">
      <WaitingWork rows={queue} open={reviewing} onReview={onReview} />
      <RecentTeams key={cutOff.map((t) => t.team).join("\n")} starting={starting} onStarted={onCutOffStarted} />
    </div>;
    return (
      <div className="window" data-narrow={narrow}>
        {listButton}
        <div className="window-list" hidden={noList}>
          <AgentList model={empty} selected={{ kind: "view", view: "overview" }} onSelect={() => {}} empty={waits}
            start={<GettingStarted team={false} onHelp={onHelp} folded={false} open={{ first_team: onNewTeam, steer: onOtherApps }} />} />
        </div>
        <div className="window-panel">
          {reviewPanel || (
            <div className="panel-empty">
              {cutOff.length ? offer : <>
                <h2>Start a team</h2>
                <p>Pick a folder and describe the work. Assieme starts the agents, each in its own terminal and its own copy of the project, and fixes
                  problems on its own while they work.</p>
                <div className="panel-empty-buttons"><Key kind="primary" onClick={onNewTeam}>New team</Key></div>
              </>}
            </div>
          )}
        </div>
        {spoken}
        {paletteShown}
      </div>
    );
  }
  // until the first map answers (after a restart the service takes a few seconds): say so, not a blank window
  if (!team || !map || !model) return (
    <div className="window" data-narrow={narrow}><div className="window-panel">{!opening && offer}{offline ? <Offline team />
      : error ? <p className="panel-failed" role="alert">{team} could not be opened: {error}</p>
      : <p className="panel-loading" role="status"><Spinner label={null} />Opening {team ?? opening}…</p>}</div>{spoken}</div>
  );
  const live = map.panes.filter((p) => p.state !== "exited" && p.reachable !== false).length; // terminals All terminals can show
  const fixed = map.fixes_today?.fixed ?? 0;
  const watchOnly = map.found && !map.run_by_assieme;
  const startingNow = model.starting;
  const finished = teamFinished(model);
  const openFindings = findings?.findings.filter(isOpen).length ?? 0;
  // the team's own task, its first card, is what the whole team does, not one of the Board's
  const openTasks = (map.open_tasks ?? 0) - (map.own_task_open ? 1 : 0);
  const views: Record<View, string> = {
    overview: model.failed ? "Not started" : startingNow ? "Starting" : watchOnly ? "Watching only" : fixed && !model.stopped ? `${fixed} fixed today` : "",
    terminals: model.failed ? "None running" : startingNow ? `${model.startingCount} starting` : watchOnly ? "0 in Assieme" : live ? `${live} ${finished ? "open" : "running"}` : "None running",
    board: openTasks ? plural(openTasks, "open task") : "No open tasks",
    activity: lastActivity(map.last_at, map.last_day),
    findings: !findings ? "" : openFindings ? `${openFindings} open` : findings.findings.length ? "None open" : model.stopped || finished ? "None" : "None yet",
  };
  const tokensToday = map.spend && (map.budget?.allowed ?? map.budget?.limit) ? { used: map.spend.tokens, limit: map.budget!.allowed ?? map.budget!.limit } : null;

  return (
    <div className="window" data-narrow={narrow}>
      {listButton}
      <div ref={list} className="window-list" hidden={noList} onKeyDown={onListKey}>
        {sel && <AgentList team={team} model={model} selected={sel} views={views} onSelect={select} start={(
          <GettingStarted team={!watchOnly} onHelp={() => { hideList(false); onHelp(); }} folded={crowded(model, height)} open={{
            review: model.order.length ? () => select({ kind: "agent", role: model.order[0].roles[0] }) : undefined,
            board: () => select({ kind: "view", view: "board" }),
            rules: onTeamBrief,
            steer: onOtherApps,
            agent_window: rows(model).length ? () => void agentWindow(team, rows(model)[0].role).then(() => tickStep("agent_window"), (e) => setFailure(errorText(e))) : undefined,
            folders: onFolders,
          }} />)}
          marks={{ ...marks, next: () => nextMarked(marks.on) }} answeredAt={offline ? undefined : answeredAt}>
          <PlanBars limits={map.limits ?? {}} tokens={tokensToday} /></AgentList>}
      </div>
      <div ref={panel} className="window-panel">
        {offer}
        <WindowPanel team={team} map={map} model={model} sel={sel} waiting={waiting} starting={starting} answeredAt={answeredAt} offline={offline}
          failure={failure} setFailure={setFailure} failed={failed} review={reviewPanel} full={full} setFull={(f) => (f ? setFull(true) : hideList(false))}
          answers={answers} onAnswer={onAnswer} delivery={delivery} boardKey={boardKey} marks={marks} refresh={refresh} onSelect={select} onReview={onReview}
          onNewTeam={onNewTeam} onNewTask={onNewTask} onOpenFixes={onOpenFixes} onMerged={(m) => merged(m, team)} past={past} onPass={(role) => pass(team, role)}
          findings={findings} cut={cut} narrow={!!narrow} onAddTasks={onAddTasks} onOtherApps={onOtherApps} onMessage={message} focusTell={told ? telling.nonce : undefined} onRemoved={setNotice} />
      </div>
      {notice}
      {spoken}
      {paletteShown}
    </div>
  );
}

/** Whether the rows, at 56 px each and 34 px a section label, still fit above the Getting started card: the rest of the
 *  column (card, views, top bar) takes 540 px. */
const crowded = (m: ListModel, height: number) =>
  rows(m).length * 56 + [m.needs, m.working, m.done].filter((s) => s.length).length * 34 > height - 540;

/** Recent teams when none runs (Paper "no team running"): "Bring back" returns a team to its conversations. One stopped before
 *  Assieme kept them can only start fresh. */
function RecentTeams({ starting, onStarted }: { starting: Starting[]; onStarted: (team: string) => void }) {
  const [teams, setTeams] = useState<RecentTeam[] | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [clearing, setClearing] = useState(false);
  useEffect(() => {
    recentTeams().then((r) => setTeams(r.teams), (e) => { setTeams([]); setError(errorText(e)); });
  }, []);
  const start = async (name: string, call: (team: string) => Promise<unknown>) => {
    setBusy(name);
    setError("");
    try {
      await call(name);
      onStarted(name);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  };
  const clear = async () => {
    setClearing(false);
    try {
      setTeams((await clearRecentTeams()).teams);
    } catch (e) {
      setError(errorText(e));
    }
  };
  const shown = teams?.filter((t) => !starting.some((s) => s.team === t.name && !s.done)) ?? [];
  if (!shown.length && !error) return null;
  return (
    <div className="list-recent">
      {shown.length > 0 && <div className="list-label recent-label">Recent teams<TextAction onClick={() => setClearing(true)}>Clear recent teams</TextAction></div>}
      {shown.map((t) => {
        const back = () => void start(t.name, teamBringBack), fresh = () => void start(t.name, teamStartAgain);
        return (
          <div className="recent-team" key={t.name}>
            <div className="recent-team-head"><code>{t.name}</code>
              <TextAction size="sm" disabled={busy !== null} onClick={t.bring_back ? back : fresh}>{busy === t.name ? "Starting…" : t.bring_back ? "Bring back" : "Start fresh"}</TextAction>
              {t.bring_back && (
                <MoreMenu label={`More for ${t.name}`} disabled={busy !== null}>
                  <MenuItem detail="Agents return to their conversations and edits" onSelect={back}>Bring back</MenuItem>
                  <StartFresh onSelect={fresh} />
                </MoreMenu>
              )}</div>
            <p>Stopped at {t.stopped_at}{t.bring_back && !!t.asks?.length && <>. <span className="waiting">{names(t.asks)} will ask {t.asks.length === 1 ? "its question" : "their questions"} again</span></>}</p>
          </div>
        );
      })}
      {error && <p className="recent-error" role="alert">{error}</p>}
      {clearing && teams && (
        <Sheet title="Clear the recent teams?" onClose={() => setClearing(false)}
          actions={<><Key onClick={() => void clear()}>Clear recent teams</Key><Key kind="primary" onClick={() => setClearing(false)}>Keep the list</Key></>}>
          <p>{shown.length === 1 ? "The team leaves this list. Its" : `The ${shown.length} teams leave this list. Their`} copies, branches and changes to review stay.</p>
        </Sheet>
      )}
    </div>
  );
}
