// One window (spec 2026-11-20): the list of agents on the left, the panel for the selected row on the right.
import { useEffect, useMemo, useRef, useState } from "react";
import { clearRecentTeams, heldSendNow, paneAct, recentTeams, teamStartAgain, type HeldAnswer, type MergeResult, type Pane, type RecentTeam, type ReviewWaiting, type Starting, type TeamMap } from "./bridge";
import Activity from "./Activity";
import AgentList, { VIEWS, type Selection, type View } from "./AgentList";
import AgentPanel from "./AgentPanel";
import Board from "./Board";
import CommandPalette, { type PaletteAction } from "./CommandPalette";
import Stage from "./Stage";
import { Key, Sheet, Spinner, TextAction } from "./ui";
import Offline from "./Offline";
import PlanBars from "./PlanBars";
import Unreachable, { awayTitle } from "./Unreachable";
import Review from "./Review";
import { heldFor } from "./FixRow";
import { failedStart, isGroup, listModel, ran, type ListModel, type Row } from "./listModel";
import TeamOverview from "./TeamOverview";
import Terminals from "./Terminals";
import { useShortcuts } from "./useShortcuts";
import { useTeamMap } from "./useTeamMap";
import "./Window.css";
import "./WindowPanels.css";
import { dayKey, errorText } from "./format";

export type OpenLink = { team: string; role: string | null; view: "review" | null; nonce: number };

const FIXED_SHOWS_MIN = 10;

const rows = (m: ListModel): Row[] => [...m.needs, ...[...m.working, ...m.done].flatMap((x) => (isGroup(x) ? x.rows : [x]))];

/** The Needs-you row that has waited longest, else Team overview. */
export function initialSelection(model: ListModel): Selection {
  const first = model.needs[0]; // listModel orders Needs you by wait
  return first ? { kind: "agent", role: first.role } : { kind: "view", view: "overview" };
}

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

/** A row with no pane yet (an agent still starting) still opens a panel. */
const bare = (role: string): Pane => ({ role, agent: "claude", address: "", state: "working", since_s: null, detail: "", live: false, fix: null });

/** "Last at 20:33" today; "Last on 8 Nov" on an earlier day, so an old entry never reads as today's. */
export function lastActivity(at?: string | null, day?: string | null, today = dayKey(new Date())): string {
  if (!at) return "";
  if (!day || day === today) return `Last at ${at}`;
  const [y, m, d] = day.split("-").map(Number);
  return `Last on ${new Date(y, m - 1, d).toLocaleDateString("en-GB", { day: "numeric", month: "short" })}`;
}

export default function Window({ team, starting, open, pollMs = 5000, boardKey = 0, paletteKey = 0, onNewTeam, onNewTask, onMerged, onDiscarded, undone,
  onOpenFixes = () => {}, onSettings = () => {}, onAddAgent, onStopTeam }: {
  team: string | null;
  starting: Starting[];
  /** A link from outside (menu bar, notification): select that agent, or open its review. */
  open: OpenLink | null;
  pollMs?: number;
  boardKey?: number;
  /** Command Palette in the View menu: each change opens the palette. */
  paletteKey?: number;
  onNewTeam: () => void;
  onNewTask: () => void;
  /** A merge from the panel's review: the app-wide notice with Undo. */
  onMerged: (m: MergeResult) => void;
  /** A merge was undone (bug 59): its agent's change is back to review. */
  undone?: { role: string; nonce: number } | null;
  onDiscarded: (text: string) => void;
  /** Settings › Fixes, from Team overview's one-time notice. */
  onOpenFixes?: () => void;
  /** ⌘, and the palette's Settings. */
  onSettings?: () => void;
  /** The palette's "Add a builder to this team"; left out while no team runs. */
  onAddAgent?: () => void;
  /** The palette's "Stop team…": Shell's stop sheet. */
  onStopTeam?: () => void;
}) {
  const { map, answeredAt, waiting, offline, refresh } = useTeamMap(team, pollMs);
  const [chosen, setChosen] = useState<{ team: string; sel: Selection } | null>(null);
  const [dismissed, setDismissed] = useState<Set<string>>(new Set());
  const [said, setSaid] = useState("");
  // An action that failed: shown in the panel, not only announced, until the next action or row
  const [failure, setFailure] = useState("");
  const failed = (e: unknown) => setFailure(errorText(e));
  const [intoPanel, setIntoPanel] = useState(0);
  const [full, setFull] = useState(false);
  const [toList, setToList] = useState(0);
  const [reviewing, setReviewing] = useState<{ team: string; role: string; ahead: number } | null>(null);
  const [merged, setMerged] = useState<{ role: string; text: string; next?: string } | null>(null);
  const [palette, setPalette] = useState(false);
  // An answer sent from the palette: the agent's panel shows "Sent …" with Undo, as for a key on its card.
  const [answered, setAnswered] = useState<{ role: string; label: string; held: HeldAnswer | null; nonce: number } | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const last = useRef<{ map: TeamMap; model: ListModel } | null>(null);
  const applied = useRef<number | null>(null); // the link from outside already acted on

  const now = new Date();
  const recent = map ? fixedRecently(map, dismissed, now) : {};
  const model = useMemo(() => {
    if (!map) return null;
    const m = listModel(map, waiting, starting, recent);
    return map.unreachable ? { ...m, verdict: awayTitle(map.unreachable).title } : m;
  },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [map, waiting, starting, JSON.stringify(recent)]);
  const sel = chosen && chosen.team === team ? chosen.sel : null;

  const select = (s: Selection) => {
    if (!team) return;
    setChosen({ team, sel: s });
    setFailure("");
    setReviewing(null);
    setMerged(null);
    if (s.kind === "agent" && map) {
      const ids = map.done.filter((r) => r.agent === s.role && r.outcome === "fixed").map((r) => r.id ?? "");
      if (ids.some((id) => !dismissed.has(id))) setDismissed(new Set([...dismissed, ...ids]));
    }
  };

  // Another team: no review, merge line or full size carries over (declared before the link, which may open a review).
  useEffect(() => {
    setReviewing(null);
    setMerged(null);
    setFull(false);
  }, [team]);

  // Undo of a merge: the merged line goes, the agent is shown again and its change is read again at once.
  const seenUndo = useRef(undone?.nonce);
  useEffect(() => {
    if (!undone || undone.nonce === seenUndo.current) return;
    seenUndo.current = undone.nonce;
    setMerged(null);
    setReviewing(null);
    if (team) setChosen({ team, sel: { kind: "agent", role: undone.role } });
    refresh();
  }, [undone, team, refresh]);

  // A link from outside names its team. A review opens for that team at once; an agent is selected once that team's
  // map is in, and never a same-named agent of another team. A link acts once.
  useEffect(() => {
    if (!open || applied.current === open.nonce || !open.role) return;
    const here = !!model && team === open.team && rows(model).some((r) => r.role === open.role);
    if (open.view === "review") {
      applied.current = open.nonce;
      setReviewing({ team: open.team, role: open.role, ahead: waiting.find((x) => x.team === open.team && x.role === open.role)?.ahead ?? 0 });
      if (here && team) setChosen({ team, sel: { kind: "agent", role: open.role } });
      return;
    }
    if (!model || team !== open.team) return;
    applied.current = open.nonce;
    if (here) {
      setChosen({ team, sel: { kind: "agent", role: open.role } });
      setReviewing(null);
    }
  }, [model, team, open, waiting]);

  // A team opens on its own rule; a selected agent that leaves the list hands the panel to Team overview (one that
  // stops stays, with Start again).
  useEffect(() => {
    if (!model || !team) return;
    if (!sel) return setChosen((prev) => (prev && prev.team === team ? prev : { team, sel: initialSelection(model) })); // a link may have chosen
    if (sel.kind === "agent" && !rows(model).some((r) => r.role === sel.role))
      setChosen({ team, sel: { kind: "view", view: "overview" } });
  }, [model, team, sel]);

  useEffect(() => {
    if (!map || !model) return;
    const prev = last.current;
    if (prev && prev.map.team === map.team && prev.map !== map) {
      const text = changes(prev.map, map, prev.model, model);
      if (text) setSaid(text);
    }
    last.current = { map, model };
  }, [map, model]);

  // ⌘L leaves the terminal for the list. Escape is left alone: agents use it to interrupt. The other shortcuts
  // are bound below. A sheet open on top keeps its keys.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.metaKey || e.altKey || e.ctrlKey || document.querySelector("[aria-modal='true']")) return;
      if (e.key.toLowerCase() === "l") {
        e.preventDefault();
        e.stopPropagation();
        setFull(false);
        setToList((n) => n + 1);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [team]);

  // ⌘1–⌘9 in list order, ⌘J the next agent that needs you (wrapping), ⌘⌥1–4 the views, ⌘⌥R review, ⌘⇧M send held
  // messages, ⌘N, ⌘, and ⌘K for the palette.
  const listed = model ? rows(model) : [];
  const goAgent = (role: string) => {
    select({ kind: "agent", role });
    setToList((n) => n + 1);
  };
  const nextNeeds = () => {
    const needs = model?.needs ?? [];
    if (!needs.length) return;
    const i = needs.findIndex((r) => sel?.kind === "agent" && r.role === sel.role);
    goAgent(needs[(i + 1) % needs.length].role);
  };
  const goView = (view: View) => { select({ kind: "view", view }); setToList((n) => n + 1); };
  const selectedRole = sel?.kind === "agent" ? sel.role : null;
  const toReview = team ? waiting.find((w) => w.team === team && w.role === selectedRole) ?? waiting.find((w) => w.team === team) ?? null : null;
  const reviewNow = () => toReview && onReview(toReview.team, toReview.role);
  const sendHeld = () => {
    if (!team || !selectedRole) return;
    setFailure("");
    heldSendNow(team, selectedRole).then((r) => setSaid(r.sent === 1 ? "1 held message sent" : `${r.sent} held messages sent`), failed);
  };
  useShortcuts({
    palette: () => setPalette(true),
    agent: (i) => { if (listed[i]) goAgent(listed[i].role); },
    needsYou: nextNeeds,
    newTeam: onNewTeam,
    settings: onSettings,
    view: team ? (i) => goView(VIEWS[i].view) : undefined,
    review: toReview ? reviewNow : undefined,
    sendHeld: team && selectedRole ? sendHeld : undefined,
  }, !palette);
  const actions: PaletteAction[] = [
    ...(team ? [{ label: "Go to what needs you", key: "⌘J", run: nextNeeds }] : []),
    ...(team && onAddAgent && !map?.stopped ? [{ label: "Add a builder to this team", run: onAddAgent }] : []),
    { label: "New team", key: "⌘N", run: onNewTeam },
    ...(toReview ? [{ label: "Review changes", key: "⌘⌥R", run: reviewNow }] : []),
    ...(team && selectedRole ? [{ label: "Send held messages", key: "⌘⇧M", run: sendHeld }] : []),
    ...(team && onStopTeam && !map?.stopped ? [{ label: "Stop team…", key: "⌘.", run: onStopTeam }] : []),
    ...(team ? VIEWS.map((v) => ({ label: v.label, key: v.key, run: () => goView(v.view) })) : []),
    { label: "Settings", key: "⌘,", run: onSettings },
  ];
  // Answers: each open question's options, "planner: 1 Behind a flag".
  const answers: PaletteAction[] = (map?.panes ?? []).filter((p) => p.state === "asking" && p.fix).flatMap((p) =>
    p.fix!.buttons.filter((b) => b.kind === "answer" || b.kind === "menu").map((b, i) => ({
      label: `${p.role}: ${i + 1} ${b.label}`,
      run: () => {
        goAgent(p.role);
        void paneAct({ team: team!, role: p.role, fix: p.fix!.id, button: b.id }).then((r) => {
          if (r.ok) setAnswered({ role: p.role, label: b.label, held: r.held ?? null, nonce: Date.now() });
          else setFailure(r.detail);
          refresh();
        }, failed);
      },
    })));
  useEffect(() => { if (paletteKey) setPalette(true); }, [paletteKey]);
  const paletteShown = palette && (
    <CommandPalette agents={listed.map((row, i) => ({ row, key: i < 9 ? `⌘${i + 1}` : null }))} actions={actions} answers={answers}
      onAgent={goAgent} onClose={() => setPalette(false)} />
  );

  useEffect(() => {
    if (toList) list.current?.querySelector<HTMLElement>("[aria-current='true']")?.focus();
  }, [toList]);

  // Return: the card's first button when the panel has a card, else the terminal.
  useEffect(() => {
    if (!intoPanel) return;
    const p = panel.current;
    (p?.querySelector<HTMLElement>("[data-card] button") ?? p?.querySelector<HTMLElement>("[data-terminal]"))?.focus();
  }, [intoPanel]);

  const entrySelection = (el: Element | null): Selection | null => {
    const v = el?.getAttribute("data-entry") ?? "";
    if (v.startsWith("agent:")) return { kind: "agent", role: v.slice(6) };
    if (v.startsWith("view:")) return { kind: "view", view: v.slice(5) as View };
    return null;
  };
  const onListKey = (e: React.KeyboardEvent) => {
    const entries = [...(list.current?.querySelectorAll<HTMLElement>("[data-entry]") ?? [])];
    const i = entries.indexOf(document.activeElement as HTMLElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = entries[Math.min(entries.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))];
      next?.focus();
      const s = entrySelection(next ?? null);
      if (s) select(s);
    } else if (e.key === "Enter") {
      const s = entrySelection(document.activeElement);
      if (!s) return;
      e.preventDefault();
      select(s);
      setIntoPanel((n) => n + 1);
    }
  };


  // Review opens in the panel; Back returns to the agent (spec "The panel").
  const onReview = (t: string, role: string) =>
    setReviewing({ team: t, role, ahead: waiting.find((x) => x.team === t && x.role === role)?.ahead ?? 0 });

  const reviewPanel = reviewing && (
    <Review key={`${reviewing.team}/${reviewing.role}`} team={reviewing.team} role={reviewing.role}
      from={sel?.kind === "agent" ? sel.role : reviewing.role} onBack={() => setReviewing(null)}
      onMerged={(m) => {
        // the next change in merge order opens, not the agent that just stopped
        const flat = (model?.order ?? []).flatMap((s) => s.roles);
        const next = flat.includes(m.role) ? flat.filter((r) => r !== m.role)[flat.indexOf(m.role)] : undefined;
        setMerged({ role: m.role, next, text: `Merged into ${m.base} · ${reviewing.ahead === 1 ? "1 commit" : `${reviewing.ahead} commits`}` });
        if (next && team) setChosen({ team, sel: { kind: "agent", role: next } });
        setReviewing(null);
        onMerged(m);
        refresh();
      }}
      onDiscarded={(text) => { setReviewing(null); onDiscarded(text); refresh(); }} />
  );

  if (!team) {
    const empty: ListModel = { verdict: "No team is running", counts: "", assieme: null, note: "", starting: false, stopped: true, needs: [], working: [], done: [], stale: false, toReview: 0, order: [] };
    return (
      <div className="window">
        <div className="window-list">
          <AgentList model={empty} selected={{ kind: "view", view: "overview" }} onSelect={() => {}} empty={<RecentTeams />} />
        </div>
        <div className="window-panel">
          {reviewPanel || (
            <div className="panel-start">
              <Stage nodes={[]} />
              <div className="panel-start-body">
                <h2>Start a team</h2>
                <p>Pick a folder and describe the work. Assieme starts the agents, each in its own terminal and its own copy of the project, and fixes
                  problems on its own while they work.</p>
                <div><Key kind="primary" onClick={onNewTeam}>New team</Key></div>
                <ReadyToReview title="Ready to review from stopped teams" rows={waiting} onReview={onReview} />
              </div>
            </div>
          )}
        </div>
        {paletteShown}
      </div>
    );
  }
  // until the first map answers (after a restart the service takes a few seconds): say so, not a blank window
  if (!map || !model) return (
    <div className="window"><div className="window-panel">{offline ? <Offline team />
      : <p className="panel-loading" role="status"><Spinner label={null} />Opening {team}…</p>}</div></div>
  );
  const live = map.panes.filter((p) => p.state !== "exited" && p.reachable !== false).length; // terminals All terminals can show
  const fixed = map.fixes_today?.fixed ?? 0;
  const watchOnly = map.found && !map.run_by_assieme;
  const startingNow = model.starting;
  const views: Record<View, string> = {
    // "No problems yet" only while nobody needs you, or it contradicts the list beside it
    overview: startingNow ? "Starting" : watchOnly ? "Watching only" : fixed ? `${fixed} fixed today` : model.needs.length ? "" : "No problems yet",
    terminals: startingNow ? `${map.nodes.length} starting` : watchOnly ? "0 in Assieme" : live ? `${live} running` : "",
    board: map.open_tasks ? `${map.open_tasks} open task${map.open_tasks === 1 ? "" : "s"}` : "No tasks yet",
    activity: lastActivity(map.last_at, map.last_day),
  };
  const selectedPane = sel?.kind === "agent" ? map.panes.find((p) => p.role === sel.role) ?? bare(sel.role) : null;
  const tokensToday = map.spend && (map.budget?.allowed ?? map.budget?.limit) ? { used: map.spend.tokens, limit: map.budget!.allowed ?? map.budget!.limit } : null;

  return (
    <div className="window">
      <div ref={list} className="window-list" hidden={full && sel?.kind === "agent"} onKeyDown={onListKey}>
        {sel && <AgentList team={team} model={model} selected={sel} views={views} onSelect={select} answeredAt={offline ? undefined : answeredAt}>
          <PlanBars limits={map.limits ?? {}} tokens={tokensToday} /></AgentList>}
      </div>
      <div ref={panel} className="window-panel">
        {offline && <div className="panel-offline"><Offline team /></div>}
        {map.unreachable && <div className="panel-away"><Unreachable line={map.unreachable} onRetried={refresh} /></div>}
        {failure && <p className="panel-failed" role="alert">{failure}</p>}
        {reviewPanel}
        {/* until the person picks another row: the merge usually stops the agent, and the panel then moves to Team overview */}
        {!reviewing && merged && (selectedPane?.role === merged.role || selectedPane?.role === merged.next || sel?.kind === "view") && <p className="panel-merged" role="status">{merged.text}</p>}
        {!reviewing && selectedPane && (
          <AgentPanel key={`${team}/${selectedPane.role}`} team={team} pane={selectedPane} panes={map.panes} limits={map.limits ?? {}} full={full} onFullSize={setFull} watchOnly={watchOnly}
            fixes={map.done.filter((r) => (r.agent === selectedPane.role || heldFor(r, selectedPane.role) === selectedPane.role) && r.day === dayKey())}
            waiters={map.waits.filter((x) => x.to === selectedPane.role).map((x) => x.from)}
            failed={failedStart(starting, team, selectedPane.role, map.panes)}
            review={waiting.find((x) => x.team === team && x.role === selectedPane.role) ?? null}
            onChanged={refresh} onReview={onReview} answered={answered}
            queue={{ order: model.order, onSelect: (role) => select({ kind: "agent", role }) }} />
        )}
        {!reviewing && sel?.kind === "view" && sel.view === "overview" && model.stopped && (
          <div className="panel-empty">
            <h2>{`${map.panes.length === 1 ? map.panes[0].role : `All ${map.panes.length} agents`} stopped at ${map.run?.stopped_at ?? ""}.`.replace(" at .", ".")}</h2>
            {map.run && <p>{[ran(map.run.minutes), `Assieme fixed ${map.run.fixed === 1 ? "1 problem" : `${map.run.fixed} problems`}`,
              map.run.tasks_done && `${map.run.tasks_done === 1 ? "1 task" : `${map.run.tasks_done} tasks`} done`].filter(Boolean).join(" · ")}</p>}
            <div className="panel-empty-buttons">
              <Key kind="primary" onClick={() => { setFailure(""); void teamStartAgain(team).then(refresh, failed); }}>Start again</Key>
              <Key onClick={() => select({ kind: "view", view: "activity" })}>Open Activity</Key>
            </div>
            {/* the stop sheet promised their work stays in their copies, ready to review */}
            <ReadyToReview title="Ready to review" rows={waiting.filter((w) => w.team === team)} onReview={onReview} />
          </div>
        )}
        {!reviewing && sel?.kind === "view" && sel.view === "overview" && !model.stopped && (
          <TeamOverview team={team} map={map} waiting={waiting} starting={startingNow} selected={null}
            onRefresh={refresh} onReview={onReview} onOpenFixes={onOpenFixes}
            onSelectAgent={(role) => select({ kind: "agent", role })} onSeeAll={() => select({ kind: "view", view: "activity" })} />
        )}
        {!reviewing && sel?.kind === "view" && sel.view === "terminals" && (
          <Terminals team={team} pollMs={3000} onNewTeam={onNewTeam} onReview={onReview} onSelect={(role) => select({ kind: "agent", role })}
            checking={Object.fromEntries(map.done.filter((r) => r.agent && r.outcome === "checking").reverse().map((r) => [r.agent!, r]))} />
        )}
        {!reviewing && sel?.kind === "view" && sel.view === "board" && (
          <Board team={team} pollMs={5000} refreshKey={boardKey} roles={map?.nodes.map((n) => n.role)} onNewTeam={onNewTeam} onNewTask={onNewTask}
            onOpenTerminal={(role) => select({ kind: "agent", role })} onReview={onReview} />
        )}
        {!reviewing && sel?.kind === "view" && sel.view === "activity" && <Activity team={team} />}
      </div>
      <div role="status" aria-live="polite" className="sr-only">{said}</div>
      {paletteShown}
    </div>
  );
}

/** Work waiting in agents' copies, each with Review (Paper "Main window: no team running"). Nothing when there is none. */
function ReadyToReview({ title, rows, onReview }: { title: string; rows: ReviewWaiting[]; onReview: (team: string, role: string) => void }) {
  if (!rows.length) return null;
  return (
    <section className="panel-start-review" aria-label={title}>
      <h3>{title}</h3>
      {rows.map((w) => (
        <div className="panel-start-row" key={`${w.team}/${w.role}`}>
          <span className="grow"><code>{w.role}</code><small>{`${w.team}, ${w.ahead === 1 ? "1 change" : `${w.ahead} changes`}`}</small></span>
          <TextAction onClick={() => onReview(w.team, w.role)}>Review ›</TextAction>
        </div>
      ))}
    </section>
  );
}

/** Recent teams when none runs (Paper "no team running"): each with Start again. */
function RecentTeams() {
  const [teams, setTeams] = useState<RecentTeam[] | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [clearing, setClearing] = useState(false);
  useEffect(() => {
    recentTeams().then((r) => setTeams(r.teams), (e) => { setTeams([]); setError(errorText(e)); });
  }, []);
  const again = async (name: string) => {
    setBusy(name);
    setError("");
    try {
      await teamStartAgain(name);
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
  if (!teams?.length && !error) return null;
  return (
    <div className="list-recent">
      {teams && teams.length > 0 && <div className="list-label recent-label">Recent teams<TextAction onClick={() => setClearing(true)}>Clear history</TextAction></div>}
      {teams?.map((t) => (
        <div className="recent-team" key={t.name}>
          <div className="recent-team-head"><code>{t.name}</code>
            <TextAction disabled={busy === t.name} onClick={() => void again(t.name)}>{busy === t.name ? "Starting…" : "Start again ›"}</TextAction></div>
          <p>Stopped at {t.stopped_at}{t.tasks_done ? ` with ${t.tasks_done === 1 ? "1 task" : `${t.tasks_done} tasks`} done` : ""}.</p>
        </div>
      ))}
      {error && <p className="recent-error" role="alert">{error}</p>}
      {clearing && teams && (
        <Sheet title="Clear the recent teams?" onClose={() => setClearing(false)}
          actions={<><Key onClick={() => void clear()}>Clear history</Key><Key kind="primary" onClick={() => setClearing(false)}>Keep the list</Key></>}>
          <p>{`${teams.length === 1 ? "The team leaves" : `The ${teams.length} teams leave`} this list. Their copies, branches and changes to review stay.`}</p>
        </Sheet>
      )}
    </div>
  );
}
