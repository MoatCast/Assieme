// The list (Paper "Main window: agent selected (A)", node "List"): heading, Needs you / Working / Done with each agent's
// musician, then the views pinned under a rule. A big team nests its agents in groups ("big team with groups").
import { createContext, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { guessSeat, useBand } from "./band";
import Musician from "./Musician";
import { isGroup, type Group, type ListModel, type Row } from "./listModel";
import { Flag } from "./marks";
import { AssiemeBadge, IconButton, Spinner, StatusMark } from "./ui";
import { useAgentDrag } from "./useAgentDrag";
import { rows } from "./useWindowSelection";
import "./AgentList.css";

export type View = "overview" | "terminals" | "board" | "activity";
export type Selection = { kind: "agent"; role: string } | { kind: "view"; view: View }
  /** The Findings page, opened from Team overview; the row for Team overview stays marked. */
  | { kind: "findings"; finding: number | null };

export const VIEWS: { view: View; label: string; key: string }[] = [
  { view: "overview", label: "Team overview", key: "⌘⌥1" },
  { view: "terminals", label: "All terminals", key: "⌘⌥2" },
  { view: "board", label: "Board", key: "⌘⌥3" },
  { view: "activity", label: "Activity", key: "⌘⌥4" },
];

/** The agent's musician, its saved instrument or the guess from its name, at 1× (40 × 52; needs you rises above). */
function Face({ team, row }: { team?: string | null; row: Row }) {
  const band = useBand(team);
  const seat = band[row.role] ?? guessSeat(row.role);
  return (
    <span className={row.dot === "done" ? "row-face done" : "row-face"} aria-hidden="true">
      <Musician instrument={seat.musician} state={row.pose} role={row.role} scale={1} />
    </span>
  );
}

/** Keeps the last word and the › together, so the chevron never wraps onto a line of its own. */
function NoOrphan({ text }: { text: string }) {
  const at = text.lastIndexOf(" ", text.length - 3);
  return at < 0 ? <>{text}</> : <>{text.slice(0, at + 1)}<span className="nowrap">{text.slice(at + 1)}</span></>;
}

/** The person's follow-up marks, and how to open the next marked agent. */
type Marks = { on: string[]; toggle: (role: string) => void; next: () => void };

function AgentRow({ team, row, selected, marks, onSelect }: { team?: string | null; row: Row; selected: boolean; marks?: Marks; onSelect: (s: Selection) => void }) {
  const dragging = useContext(Dragging) === row.role;
  const marked = !!marks?.on.includes(row.role);
  const needs = row.dot === "needs" || (row.dot === "stale" && row.tone === "needs");
  const cls = ["list-row", "agent", needs ? "needs" : "", selected ? "selected" : "", dragging ? "dragging" : ""];
  const trailing = needs ? <span className="row-right needs">{row.right}</span>
    : row.spinner ? <span className="row-mark"><Spinner label={null} /></span>
    : row.line === "Starting…" ? <span className="row-mark"><Spinner kind="pending" label={null} /></span> : null;
  return (
    <div className={marked ? "list-item marked" : "list-item"}>
      <button type="button" className={cls.filter(Boolean).join(" ")} aria-label={marked ? `${row.spoken}, marked for follow-up` : row.spoken} aria-current={selected ? "true" : undefined}
        data-entry={`agent:${row.role}`} onClick={() => onSelect({ kind: "agent", role: row.role })}>
        <Face team={team} row={row} />
        <span className="row-lines">
          <span className="row-name" title={row.role}>{row.role}</span>
          {/* a findings line is drawn by the button over this empty line: a button can't sit inside another */}
          {row.findings ? <span className="row-line" aria-hidden="true">&nbsp;</span>
            : <span className={`row-line ${row.tone}`}>{row.tone === "fixed" && <StatusMark state="done" />}{row.line}{row.share && <> · <span className="row-share">{row.share}</span></>}</span>}
        </span>
        {trailing}
        {(marked || !trailing) && <span className="row-mark" />}
      </button>
      {row.findings && (
        <button type="button" className="row-findings" aria-label={`${row.role}, ${row.findings}. Open Findings`}
          onClick={() => onSelect({ kind: "findings", finding: null })}
          // the list's arrows move from the focused row, so hand them this one first
          onKeyDown={(e) => { if (e.key.startsWith("Arrow")) e.currentTarget.parentElement!.querySelector<HTMLElement>("[data-entry]")!.focus(); }}>
          {row.line}
        </button>
      )}
      {/* beside the row's button, over the column kept for it; the keyboard has ⌘⇧L, so Tab doesn't stop here */}
      {marks && (
        <IconButton icon="flag" className="row-flag" on={marked} tabIndex={-1} aria-label={`Mark ${row.role} for follow-up`} onClick={() => marks.toggle(row.role)} />
      )}
    </div>
  );
}

function GroupRows({ team, group, selected, marks, onSelect }: { team?: string | null; group: Group; selected: Selection; marks?: Marks; onSelect: (s: Selection) => void }) {
  const [open, setOpen] = useState(group.open);
  const [lead, ...rest] = group.summary.split(" · ");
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
        <span className="group-summary">
          {group.fixing ? <>{rest.join(" · ")}{rest.length ? " · " : ""}<span className="assieme">{lead}</span></> : group.summary}
        </span>
        {hidden > 0 && <Flag on />}
      </div>
      {open && group.rows.map((r) => <AgentRow key={r.role} team={team} row={r} marks={marks} selected={isAgent(selected, r.role)} onSelect={onSelect} />)}
    </>
  );
}

const isAgent = (s: Selection, role: string) => s.kind === "agent" && s.role === role;

function Section({ team, label, cls, items, selected, marks, onSelect, at, action }: {
  team?: string | null; label: string; cls: string; items: (Row | Group)[]; selected: Selection; marks?: Marks; onSelect: (s: Selection) => void;
  at?: React.Ref<HTMLDivElement>;
  action?: ReactNode; // beside the label: "Review in order ›"
}) {
  if (!items.length) return null;
  return (
    <div className={`list-section ${cls}`} ref={at}>
      {action ? <div className="list-label-row"><div className="list-label">{label}</div>{action}</div> : <div className="list-label">{label}</div>}
      {items.map((x) => isGroup(x)
        ? <GroupRows key={`g:${x.name}`} team={team} group={x} marks={marks} selected={selected} onSelect={onSelect} />
        : <AgentRow key={x.role} team={team} row={x} marks={marks} selected={isAgent(selected, x.role)} onSelect={onSelect} />)}
    </div>
  );
}

/** "Updated 40 s ago": the age of the view, shown once the brain is 10 seconds late with a newer one. */
function Updated({ at }: { at: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  const s = Math.floor((now - at) / 1000);
  return s < 10 ? null : <div className="list-updated">Updated {s < 60 ? `${s} s` : `${Math.floor(s / 60)} min`} ago</div>;
}

/** How long rows keep their places after the pointer last moved over them. */
export const HOLD_MS = 1500;

/** The rows as they were while the pointer moves over them: a re-sort between aiming and clicking opened another agent
 *  (bug 20). A pointer resting on the list lets changes through after HOLD_MS; leaving the list, or another team, at once. */
function useHeld(model: ListModel, team: string | null | undefined) {
  const until = useRef(0);
  const [kept, setKept] = useState(model);
  const [keptTeam, setKeptTeam] = useState(team);
  const [, setTick] = useState(0);
  if (team !== keptTeam) {
    setKeptTeam(team);
    until.current = 0;
  }
  const holding = team === keptTeam && until.current > Date.now();
  if (!holding && kept !== model) setKept(model); // kept follows the list while nothing holds it
  useEffect(() => {
    if (!holding) return;
    const t = setTimeout(() => setTick((n) => n + 1), until.current - Date.now());
    return () => clearTimeout(t);
  });
  const hold = () => { until.current = Date.now() + HOLD_MS; };
  const release = () => { until.current = 0; setTick((n) => n + 1); };
  return { shown: holding ? kept : model, hold, release };
}

/** "2 in Done: tester and builder-2, 5 to review": the Done section, when the list has scrolled it out of sight. */
function doneSummary(done: (Row | Group)[]) {
  const rows = done.flatMap((x) => (isGroup(x) ? x.rows : [x]));
  const names = done.map((x) => (isGroup(x) ? x.name : x.role));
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
  /** The views' counts; none when no team runs (the list is its heading alone). */
  views?: Record<View, string>;
  marks?: Marks;
  /** ⌘⌥1–4 beside the views instead of their counts while ⌘ and ⌥ are held (Paper "keyboard focus order"). */
  onSelect: (s: Selection) => void;
  /** Under the heading: the plan limits. */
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
    const on = (e: KeyboardEvent) => setKeys(e.metaKey && e.altKey);
    const off = () => setKeys(false);
    window.addEventListener("keydown", on);
    window.addEventListener("keyup", on);
    window.addEventListener("blur", off);
    return () => { window.removeEventListener("keydown", on); window.removeEventListener("keyup", on); window.removeEventListener("blur", off); };
  }, []);

  const d = doneSummary(shown.done);
  const marked = rows(shown).filter((r) => marks?.on.includes(r.role)).length;
  return (
    <nav className={model.stale ? "agent-list stale" : "agent-list"} aria-label="Agents">
      <div className="list-heading">
        <div className="list-verdict">{model.verdict}</div>
        {(model.counts || marked > 0) && (
          <div className="list-counts">{model.counts}
            {marked > 0 && <>{model.counts && " · "}<button type="button" onClick={marks!.next}>{marked} marked ›</button></>}</div>
        )}
        {model.assieme && (
          <div className="list-assieme">
            <AssiemeBadge />
            <span className="list-assieme-lines">
              {model.assieme.endsWith("›")
                ? <button type="button" onClick={() => onSelect({ kind: "view", view: "overview" })}><NoOrphan text={model.assieme} /></button>
                : <span className="said">{model.assieme}</span>}
              {model.note && <span className="list-assieme-note">{model.note}</span>}
            </span>
          </div>
        )}
        {answeredAt !== undefined && <Updated at={answeredAt} />}
        {children}
      </div>
      {empty ?? (
        <Dragging.Provider value={dragging}>
        <div className="agent-sections" ref={sections} data-testid="agent-sections" {...drag}
          onPointerMove={(e) => { hold(); drag.onPointerMove(e); }} onPointerLeave={release}>
          <Section team={team} label="Not started" cls="" items={shown.notStarted ?? []} marks={marks} selected={selected} onSelect={onSelect} />
          <Section team={team} label="Needs you" cls="needs" items={shown.needs} marks={marks} selected={selected} onSelect={onSelect} />
          <Section team={team} label="Working" cls="" items={shown.working} marks={marks} selected={selected} onSelect={onSelect} />
          <Section team={team} label={shown.toReview > 1 ? `To review · ${shown.toReview}` : shown.toReview ? "To review" : "Done"} cls="" items={shown.done} marks={marks} selected={selected}
            onSelect={onSelect} at={doneAt} action={shown.order.flatMap((s) => s.roles).length > 1 && (
              <button type="button" className="list-label-action" onClick={() => onSelect({ kind: "agent", role: shown.order[0].roles[0] })}>Review in order ›</button>
            )} />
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
          const on = selected.kind === "view" ? selected.view === v.view : selected.kind === "findings" && v.view === "overview";
          return (
            <button key={v.view} type="button" className={on ? "list-view selected" : "list-view"} aria-current={on ? "true" : undefined}
              aria-keyshortcuts={v.key.replace("⌘", "Meta+").replace("⌥", "Alt+")} data-entry={`view:${v.view}`} onClick={() => onSelect({ kind: "view", view: v.view })}>
              <span className="view-name">{v.label}</span>
              <span className="view-count">{keys ? v.key : views[v.view]}</span>
            </button>
          );
        })}
      </div>}
    </nav>
  );
}
