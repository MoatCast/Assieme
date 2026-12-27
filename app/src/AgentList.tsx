// The list (Paper "Main window: agent selected (A)", node "List"): Needs you / Working / Done with each agent's
// musician, then the views pinned under a rule. A big team nests its agents in groups ("big team with groups").
import { createContext, useContext, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { guessSeat, useBand } from "./band";
import type { ReviewWaiting } from "./bridge";
import { plural } from "./format";
import Musician from "./Musician";
import { isGroup, type Group, type ListModel, type Row } from "./listModel";
import { Flag } from "./marks";
import { IconButton, Spinner, StatusMark, withCode } from "./ui";
import { useAgentDrag } from "./useAgentDrag";
import { rows } from "./useWindowSelection";
import "./AgentList.css";

export type View = "overview" | "terminals" | "board" | "activity" | "findings";
export type Selection = { kind: "agent"; role: string } | { kind: "view"; view: Exclude<View, "findings"> }
  /** The Findings page, and the finding the person chose. */
  | { kind: "findings"; finding: number | null };

export const VIEWS: { view: View; label: string; key: string }[] = [
  { view: "overview", label: "Team overview", key: "⌘⌥1" },
  { view: "terminals", label: "All terminals", key: "⌘⌥2" },
  { view: "board", label: "Board", key: "⌘⌥3" },
  { view: "activity", label: "Activity", key: "⌘⌥4" },
  { view: "findings", label: "Findings", key: "⌘⌥5" },
];
export const viewSelection = (view: View): Selection => (view === "findings" ? { kind: "findings", finding: null } : { kind: "view", view });

/** The agent's musician, its saved instrument or the guess from its name, at 1× (40 × 52; needs you rises above). */
export function Face({ team, role, pose, done }: { team?: string | null; role: string; pose: string; done?: boolean }) {
  const band = useBand(team);
  const seat = band[role] ?? guessSeat(role);
  return (
    <span className={done ? "row-face done" : "row-face"} aria-hidden="true">
      <Musician instrument={seat.musician} state={pose} role={role} />
    </span>
  );
}

/** The person's follow-up marks, and how to open the next marked agent. */
type Marks = { on: string[]; toggle: (role: string) => void; next: () => void };

export function AgentRow({ team, row, selected, marks, onSelect }: { team?: string | null; row: Row; selected: boolean; marks?: Marks; onSelect: (s: Selection) => void }) {
  const dragging = useContext(Dragging) === row.role;
  const marked = !!marks?.on.includes(row.role);
  const needs = row.dot === "needs" || (row.dot === "stale" && row.tone === "needs");
  const cls = ["list-row", "agent", needs ? "needs" : "", selected ? "selected" : "", dragging ? "dragging" : ""];
  const trailing = needs ? <span className="row-right needs">{row.right}</span>
    : row.spinner ? <span className="row-mark"><Spinner label={null} /></span>
    : row.line === "Starting…" ? <span className="row-mark"><Spinner kind="pending" label={null} /></span> : null;
  return (
    <div className={marked ? "list-item marked" : "list-item"} style={{ "--name": row.role.length } as CSSProperties}>
      <button type="button" className={cls.filter(Boolean).join(" ")} aria-label={marked ? `${row.spoken}, marked for follow-up` : row.spoken} aria-current={selected ? "true" : undefined}
        data-entry={`agent:${row.role}`} onClick={() => onSelect({ kind: "agent", role: row.role })}>
        <Face team={team} role={row.role} pose={row.pose} done={row.dot === "done"} />
        <span className="row-lines">
          <span className="row-name" title={row.role}>{row.role}</span>
          {/* a findings line is drawn by the button over this empty line: a button can't sit inside another */}
          {row.findings ? <span className="row-line" aria-hidden="true">&nbsp;</span>
            : <span className={`row-line ${row.tone}`}>{row.tone === "fixed" ? <StatusMark state="done" /> : row.tone === "limit" && <StatusMark state="limit" />}{withCode(row.line)}{row.share && <> · <span className="row-share">{withCode(row.share)}</span></>}</span>}
        </span>
        {trailing}
      </button>
      {row.findings && (
        <button type="button" className="row-findings" aria-label={`${row.role}, ${row.findings}. Open Findings`}
          onClick={() => onSelect({ kind: "findings", finding: null })}
          // the list's arrows move from the focused row, so hand them this one first
          onKeyDown={(e) => { if (e.key.startsWith("Arrow")) e.currentTarget.parentElement!.querySelector<HTMLElement>("[data-entry]")!.focus(); }}>
          {row.line}
        </button>
      )}
      {/* after the name, which is inside the row's button; the keyboard has ⌘⇧L, so Tab doesn't stop here */}
      {marks && (
        <IconButton icon="flag" className="row-flag" on={marked} tabIndex={-1} aria-label={`Mark ${row.role} for follow-up`} onClick={() => marks.toggle(row.role)} />
      )}
    </div>
  );
}

function GroupRows({ team, group, selected, marks, onSelect }: { team?: string | null; group: Group; selected: Selection; marks?: Marks; onSelect: (s: Selection) => void }) {
  const [open, setOpen] = useState(group.open);
  const parts = group.summary.split(" · ");
  const hidden = open ? 0 : group.rows.filter((r) => marks?.on.includes(r.role)).length; // marked agents the closed group hides
  return (
    <>
      <div className="list-group">
        <button type="button" className="group-chevron" aria-expanded={open} aria-label={`${group.name}, ${group.summary}${hidden ? `, ${hidden} marked` : ""}`}
          data-entry={`group:${group.name}`} onClick={() => setOpen(!open)}>
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d={open ? "M2 3.5l3 3 3-3" : "M3.5 2l3 3-3 3"} fill="none" stroke="var(--color-text-soft)"
            strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" /></svg>
        </button>
        <span className="group-name">{group.name}</span>
        {hidden > 0 && <Flag on />}
        <span className="group-summary">
          {group.fixing ? <>{parts.slice(0, -1).map((p) => `${p} · `)}<span className="assieme">{parts[parts.length - 1]}</span></> : group.summary}
        </span>
      </div>
      {open && group.rows.map((r) => <AgentRow key={r.role} team={team} row={r} marks={marks} selected={isAgent(selected, r.role)} onSelect={onSelect} />)}
    </>
  );
}

const isAgent = (s: Selection, role: string) => s.kind === "agent" && s.role === role;

function Section({ team, label, cls, items, selected, marks, onSelect, at, action }: {
  team?: string | null; label: string; cls: string; items: (Row | Group)[]; selected: Selection; marks?: Marks; onSelect: (s: Selection) => void;
  at?: React.Ref<HTMLDivElement>;
  action?: ReactNode; // beside the label: "2 marked ›", "Review in order ›"
}) {
  if (!items.length) return null;
  return (
    <div className={`list-section ${cls}`} ref={at}>
      <div className="list-label-row"><div className="list-label">{label}</div>{action}</div>
      {items.map((x) => isGroup(x)
        ? <GroupRows key={`g:${x.name}`} team={team} group={x} marks={marks} selected={selected} onSelect={onSelect} />
        : <AgentRow key={x.role} team={team} row={x} marks={marks} selected={isAgent(selected, x.role)} onSelect={onSelect} />)}
    </div>
  );
}

/** With no team running: the work waiting in stopped teams' copies, in the order to review it. */
export function WaitingWork({ rows, open, onReview }: { rows: ReviewWaiting[]; open: { team: string; role: string } | null; onReview: (team: string, role: string) => void }) {
  if (!rows.length) return null;
  return (
    <div className="list-section">
      <div className="list-label-row"><div className="list-label">To review · {rows.length}</div>
        {rows.length > 1 && <button type="button" className="list-label-action" onClick={() => onReview(rows[0].team, rows[0].role)}>Review in order ›</button>}</div>
      {rows.map((w) => {
        const changes = plural(w.ahead, "change");
        return (
          <AgentRow key={`${w.team}/${w.role}`} team={w.team} selected={open?.team === w.team && open.role === w.role} onSelect={() => onReview(w.team, w.role)}
            row={{ role: w.role, dot: "done", pose: "done", tone: "ink", line: `\`${w.team}\`, ${changes.replace(" ", "\u00a0")}\u00a0›`,
              right: "", spinner: false, review: w.ahead, spoken: `${w.role}, ${w.team}, ${changes} to review`, waited: 0 }} />
        );
      })}
    </div>
  );
}

/** "Updated 40 s ago": the age of the view, once the brain is 10 seconds late with a newer one, in place of the plan's
 *  use: that is as old, and one line at most stands above the agents. */
function Updated({ at, children }: { at?: number; children?: ReactNode }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  const s = at === undefined ? 0 : Math.floor((now - at) / 1000);
  return s < 10 ? <>{children}</> : <div className="list-updated">Updated {s < 60 ? `${s} s` : `${Math.floor(s / 60)} min`} ago</div>;
}

const SECTIONS = ["notStarted", "needs", "working", "paused", "done"] as const;

/** `now` with every row where `kept` has it. An agent that has left keeps its row; one that joined goes last in its section. */
function inPlace(kept: ListModel, now: ListModel): ListModel {
  const rowsOf = (m: ListModel) => [...m.notStarted, ...rows(m)];
  const next = new Map(rowsOf(now).map((r) => [r.role, r]));
  const had = new Set(rowsOf(kept).map((r) => r.role));
  const at = (r: Row) => next.get(r.role) ?? r;
  const place = (k: (typeof SECTIONS)[number]) => [
    ...(kept[k] as (Row | Group)[]).map((x) => (isGroup(x) ? { ...x, rows: x.rows.map(at) } : at(x))),
    ...(now[k] as (Row | Group)[]).flatMap((x) => (isGroup(x) ? x.rows : [x])).filter((r) => !had.has(r.role)),
  ];
  return { ...now, ...Object.fromEntries(SECTIONS.map((k) => [k, place(k)])) };
}

/** A pointer that has not moved for this long was left lying on the list: its order must not go stale under it. */
const REST_MS = 10_000;

/** The rows keep their places while the pointer is over them: a re-sort between aiming and clicking opened another agent
 *  (bug 20). What each row says stays current. Leaving the list, another team, another app in front or a long rest lets the order through. */
function useHeld(model: ListModel, team: string | null | undefined) {
  const holding = useRef(false);
  const rest = useRef(0);
  const [kept, setKept] = useState(model);
  const [keptTeam, setKeptTeam] = useState(team);
  const [, setTick] = useState(0);
  if (team !== keptTeam) {
    setKeptTeam(team);
    holding.current = false;
  }
  if (!holding.current && kept !== model) setKept(model); // kept follows the list while nothing holds it
  const release = () => { clearTimeout(rest.current); holding.current = false; setTick((n) => n + 1); };
  const hold = () => { clearTimeout(rest.current); rest.current = window.setTimeout(release, REST_MS); holding.current = true; };
  useEffect(() => {
    window.addEventListener("blur", release); // the pointer can leave unseen with another app in front
    return () => { clearTimeout(rest.current); window.removeEventListener("blur", release); };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  return { shown: holding.current ? inPlace(kept, model) : model, hold, release };
}

/** "2 in Done: tester and builder-2, 5 to review": the Done section, when the list has scrolled it out of sight. */
function doneSummary(done: (Row | Group)[]) {
  const rows = done.flatMap((x) => (isGroup(x) ? x.rows : [x]));
  const names = rows.map((r) => r.role);
  const toReview = rows.filter((r) => r.review).map((r) => r.role);
  return { count: rows.length, names, toReview };
}

/** The row being dragged out of the list (Paper "More windows 5"). */
const Dragging = createContext<string | null>(null);

export default function AgentList({ team, model, selected, views, marks, onSelect, children, empty, answeredAt, start }: {
  team?: string | null;
  model: ListModel;
  selected: Selection;
  /** Above the views: the Getting started card. */
  start?: ReactNode;
  /** The views' counts; none when no team runs. */
  views?: Record<View, string>;
  marks?: Marks;
  /** ⌘⌥1–5 beside the views instead of their counts while ⌘ and ⌥ are held (Paper "keyboard focus order"). */
  onSelect: (s: Selection) => void;
  /** Above the agents: a plan near its limit. */
  children?: ReactNode;
  /** In place of the sections: Recent teams when no team runs. */
  empty?: ReactNode;
  /** When the brain last answered with this list. */
  answeredAt?: number;
}) {
  const sections = useRef<HTMLDivElement>(null);
  const doneAt = useRef<HTMLDivElement>(null);
  const [doneHidden, setDoneHidden] = useState(false);
  const [keys, setKeys] = useState(false);
  const { shown, hold, release } = useHeld(model, team);
  const { dragging, props: drag } = useAgentDrag(team ?? null);

  // The Done section out of sight: a line under the list says what is there.
  useEffect(() => {
    const el = doneAt.current;
    if (!el || typeof IntersectionObserver === "undefined") return setDoneHidden(false);
    const io = new IntersectionObserver(([e]) => setDoneHidden(!e.isIntersecting), { root: sections.current, threshold: 0 });
    io.observe(el);
    return () => io.disconnect();
  }, [shown.done.length]);

  useEffect(() => {
    // a terminal keeps these keys for its agent
    const on = (e: KeyboardEvent) => setKeys(e.metaKey && e.altKey && !(e.target instanceof Element && e.target.closest(".terminal")));
    const off = () => setKeys(false);
    window.addEventListener("keydown", on);
    window.addEventListener("keyup", on);
    window.addEventListener("blur", off);
    return () => { window.removeEventListener("keydown", on); window.removeEventListener("keyup", on); window.removeEventListener("blur", off); };
  }, []);

  const d = doneSummary(shown.done);
  const marked = rows(shown).filter((r) => marks?.on.includes(r.role)).length;
  const next = marked > 0 && <button type="button" className="list-label-action" onClick={marks!.next}>{marked} marked ›</button>;
  const first = [shown.needs, shown.notStarted, shown.working, shown.paused, shown.done].find((x) => x.length); // the first label has the count
  return (
    <nav className={model.stale ? "agent-list stale" : "agent-list"} aria-label="Agents">
      <Updated at={answeredAt}>{children}</Updated>
      {empty ?? (
        <Dragging.Provider value={dragging}>
        <div className="agent-sections" data-testid="agent-sections" {...drag}
          onPointerMove={(e) => { hold(); drag.onPointerMove(e); }} onPointerLeave={release}>
          {/* above the scroller, so it stays in view in a long list */}
          <Section team={team} label="Needs you" cls="needs" items={shown.needs} action={first === shown.needs && next} marks={marks} selected={selected} onSelect={onSelect} />
          <div className="agent-scroll" ref={sections}>
          <Section team={team} label="Not started" cls="" items={shown.notStarted} action={first === shown.notStarted && next} marks={marks} selected={selected} onSelect={onSelect} />
          <Section team={team} label="Working" cls="" items={shown.working} action={first === shown.working && next} marks={marks} selected={selected} onSelect={onSelect} />
          <Section team={team} label="Paused" cls="" items={shown.paused} action={first === shown.paused && next} marks={marks} selected={selected} onSelect={onSelect} />
          <Section team={team} label={shown.toReview > 1 ? `To review · ${shown.toReview}` : shown.toReview ? "To review" : "Done"} cls="" items={shown.done} marks={marks} selected={selected}
            onSelect={onSelect} at={doneAt} action={<>{first === shown.done && next}{shown.order.flatMap((s) => s.roles).length > 1 && (
              <button type="button" className="list-label-action" onClick={() => onSelect({ kind: "agent", role: shown.order[0].roles[0] })}>Review in order ›</button>
            )}</>} />
          </div>
        </div>
        </Dragging.Provider>
      )}
      {!empty && doneHidden && d.count > 0 && (
        <button type="button" className="list-more" onClick={() => doneAt.current?.scrollIntoView({ block: "nearest" })}>
          <span>{d.toReview.length ? `${d.toReview.length} to review: ` : `${d.count} in Done: `}
            {(d.toReview.length ? d.toReview : d.names).map((n, i, all) => <span key={n}>{i ? (i === all.length - 1 ? " and " : ", ") : ""}<code>{n}</code></span>)}</span>
          <span aria-hidden="true">↓</span>
        </button>
      )}
      {start}
      {views && <div className="list-views">
        {VIEWS.map((v) => {
          const on = (selected.kind === "view" ? selected.view : selected.kind) === v.view;
          return (
            <button key={v.view} type="button" className={on ? "list-view selected" : "list-view"} aria-current={on ? "true" : undefined}
              aria-keyshortcuts={v.key.replace("⌘", "Meta+").replace("⌥", "Alt+")} data-entry={`view:${v.view}`} onClick={() => onSelect(viewSelection(v.view))}>
              <span className="view-name">{v.label}</span>
              <span className="view-count">{keys ? v.key : views[v.view]}</span>
            </button>
          );
        })}
      </div>}
    </nav>
  );
}
