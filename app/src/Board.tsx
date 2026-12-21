import { forwardRef, useEffect, useRef, useState, type ReactNode } from "react";
import {
  isNotAvailableYet, boardAdd, boardAssign, boardEdit, boardGet, boardMoveTell, boardRemove, boardUndo, openLink,
  type BoardCard, type BoardData, type BoardStatus, type Pane,
} from "./bridge";
import { host, usePreviews, type Previews } from "./Preview";
import Offline, { brainGone } from "./Offline";
import FixButtons from "./FixButtons";
import Musician from "./Musician";
import { guessSeat, useBand } from "./band";
import { PLAIN_TEXT, Checkbox, Key, MenuButton, MenuDivider, MenuHeading, MenuItem, Notice, Sheet, SidePanel, Spinner, StatusMark, TextAction } from "./ui";
import "./Board.css";
import { andList, errorText, NOT_YET, plural } from "./format";
import { useQueuedPoll } from "./usePoll";

export const COLUMNS = [["todo", "To do"], ["doing", "Doing"], ["review", "Review"], ["done", "Done"]] as const;
const SAYS: Partial<Record<Pane["state"], string>> = { asking: "is asking you", stuck: "seems stuck", waiting: "has work waiting" };
const DOING: Record<Pane["state"], string> = {
  asking: "is asking you", stuck: "seems stuck", waiting: "has work waiting", working: "working", "at-limit": "waiting for a limit", idle: "not working right now", exited: "has stopped",
};
const MERGED_GLOW_S = 120;
/** The brain keeps a card's undo for 30 s, so the notice that offers it stays that long. */
export const UNDO_MS = 30_000;
const words = (e: unknown) => (isNotAvailableYet(e) ? NOT_YET : errorText(e));

/** "40 s", "12 min", "3 hours": how long, as Paper writes it. */
function since(s: number): string {
  if (s < 60) return `${Math.max(0, Math.floor(s))} s`;
  if (s < 3600) return `${Math.floor(s / 60)} min`;
  return plural(Math.floor(s / 3600), "hour");
}

/** Who left notes on a branch, as "reviewer left 2 comments". */
function noted(authors: string[]) {
  return [...new Set(authors)].map((a) => ({ author: a, n: authors.filter((x) => x === a).length }));
}

/** The card's own state, not what its agent does elsewhere: only a card in Doing follows the agent live. */
export const cardState = (card: Pick<BoardCard, "status" | "needs_you">, live: string | undefined) =>
  card.needs_you ? "asking" : card.status === "doing" ? live ?? "idle" : card.status === "todo" ? "idle" : "done";

/** An agent as its sprite beside its name, as on Paper's board cards. */
function Seat({ team, role, state }: { team: string; role: string; state: string }) {
  const band = useBand(team);
  const seat = band[role] ?? guessSeat(role);
  return (
    <span className="task-seat">
      <Musician instrument={seat.musician} state={state} role={role} scale={1} noDot />
      <span className="mono name">{role}</span>
    </span>
  );
}

/** What a change says after it is done, and the words of its Undo ("Move back", "Put it back"). */
type Said = { text: ReactNode; undo?: string };
type Run = (card: BoardCard, change: () => Promise<unknown>, done: (told: boolean) => Said) => Promise<void>;
const LABEL = Object.fromEntries(COLUMNS) as Record<BoardStatus, string>;

/** The ••• of Paper IconButton, as the label of a menu's button. */
const Dots = () => (
  <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
    <g fill="currentColor"><circle cx="3" cy="8" r="1.5" /><circle cx="8" cy="8" r="1.5" /><circle cx="13" cy="8" r="1.5" /></g>
  </svg>
);

/** A card's "•••": give it to an agent, edit it, move it to another column, or remove it. Paper "Board: card menu". */
function CardMenu({ card, onMove, onRemove, onGive, onEdit }: {
  card: BoardCard;
  onMove: (status: BoardStatus) => void;
  onRemove: () => void;
  onGive: () => void;
  onEdit: () => void;
}) {
  return (
    <MenuButton label={<Dots />} className="ui-icon-button task-more" ariaLabel={`More for ${card.title}`} align="end" width={312}>
      <MenuItem hint={card.role ? <code>{card.role}</code> : undefined} onSelect={onGive}>Give it to…</MenuItem>
      <MenuItem onSelect={onEdit}>Edit…</MenuItem>
      <MenuDivider />
      <MenuHeading>Move to</MenuHeading>
      {COLUMNS.map(([id, label], i) => (
        <MenuItem key={id} checked={card.status === id} disabled={card.status === id} hint={`⌘${i + 1}`}
          detail={id === "done" && card.role && card.status !== "done" ? <><code>{card.role}</code> is told the task is done</> : undefined}
          onSelect={() => onMove(id)}>
          {label}
        </MenuItem>
      ))}
      <MenuDivider />
      <MenuItem hint="⌫" detail={card.role ? <><code>{card.role}</code> stops this task. Its edits stay in its copy.</> : undefined}
        onSelect={onRemove}>Remove</MenuItem>
    </MenuButton>
  );
}

/** "Give it to…": hand a card to an agent, or take it back. */
function GiveSheet({ card, roles, onClose, onGive }: { card: BoardCard; roles: string[]; onClose: () => void; onGive: (role: string | null) => void }) {
  const [role, setRole] = useState(card.role ?? "");
  return (
    <Sheet title="Give it to…" onClose={onClose}
      actions={<><TextAction onClick={onClose}>Cancel</TextAction><Key kind="primary" onClick={() => onGive(role || null)}>Give it</Key></>}>
      <label className="board-field">
        <span>{card.title}</span>
        <select className={role ? "mono" : ""} value={role} onChange={(e) => setRole(e.target.value)}>
          <option value="">Not assigned yet</option>
          {roles.map((r) => <option key={r} value={r}>{r}</option>)}
        </select>
      </label>
    </Sheet>
  );
}

/** The brain keeps 120 characters of a card's title. */
const MAX_TITLE = 120;

/** "What needs doing": stops at the brain's limit and says how near it is. Words pasted past it go to the front of Notes, so nothing
 *  typed is lost without a word (bug 64). */
const TitleField = forwardRef<HTMLInputElement, { title: string; setTitle: (t: string) => void; setNote: (f: (n: string) => string) => void }>(
  function TitleField({ title, setTitle, setNote }, ref) {
    const [moved, setMoved] = useState(false);
    const change = (v: string) => {
      if (v.length <= MAX_TITLE) return setTitle(v);
      if (v.length - title.length <= 1) return; // typing at the limit: the counter says so
      setTitle(v.slice(0, MAX_TITLE));
      setNote((n) => v.slice(MAX_TITLE) + (n ? `\n\n${n}` : ""));
      setMoved(true);
    };
    return (
      <label className="board-field">
        <span>What needs doing</span>
        <input {...PLAIN_TEXT} ref={ref} value={title} aria-label="What needs doing" onChange={(e) => { setMoved(false); change(e.target.value); }} />
        {(title.length >= MAX_TITLE - 20 || moved) && (
          <small role="status">{moved ? "The rest went into Notes." : `${title.length} of ${MAX_TITLE} characters${title.length >= MAX_TITLE ? ". That is the most a task title takes." : ""}`}</small>
        )}
      </label>
    );
  });

/** "Edit…": the card's words and its notes. */
function EditSheet({ card, onClose, onSave }: { card: BoardCard; onClose: () => void; onSave: (change: { title: string; note: string }) => void }) {
  const [title, setTitle] = useState(card.title);
  const [note, setNote] = useState(card.note);
  return (
    <Sheet title="Edit task" onClose={onClose}
      actions={<><TextAction onClick={onClose}>Cancel</TextAction><Key kind="primary" disabled={!title.trim()} onClick={() => onSave({ title: title.trim(), note })}>Save</Key></>}>
      <TitleField title={title} setTitle={setTitle} setNote={setNote} />
      <label className="board-field"><span>Notes</span><textarea {...PLAIN_TEXT} rows={3} value={note} onChange={(e) => setNote(e.target.value)} /></label>
    </Sheet>
  );
}

/** The New task panel. Paper "Board: new task". */
export function NewTask({ team, roles, onClose }: {
  team: string;
  roles: string[];
  /** `note`: what the person should know, such as an agent that could not be told. */
  onClose: (added: boolean, note?: string) => void;
}) {
  const [title, setTitle] = useState("");
  const [role, setRole] = useState("");
  const [note, setNote] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const adding = useRef(false); // a second Enter before React re-renders must not add a second card
  const first = useRef<HTMLInputElement>(null);

  // The panel starts on its primary key (disabled until there is a title): the title field is where typing begins.
  useEffect(() => {
    const t = setTimeout(() => first.current?.focus(), 0);
    return () => clearTimeout(t);
  }, []);

  const add = async (e: React.FormEvent) => {
    e.preventDefault();
    if (adding.current || !title.trim()) return;
    adding.current = true;
    setPending(true);
    setError("");
    try {
      const got = await boardAdd(team, title, role || null, note.trim() || undefined);
      onClose(true, role && !got.told ? `${role} isn’t running, so it wasn’t told about the new task.` : undefined);
    } catch (err) {
      setError(words(err));
    } finally {
      adding.current = false;
      setPending(false);
    }
  };

  return (
    <SidePanel title="New task" subtitle={<>A card on <code>{team}</code>’s board.</>} onClose={() => onClose(false)}
      footer={<>
        <TextAction onClick={() => onClose(false)}>Cancel</TextAction>
        <Key kind="primary" type="submit" form="new-task" disabled={pending || !title.trim()}>{pending ? "Adding…" : "Add task"}</Key>
      </>}>
      <form id="new-task" className="new-task" onSubmit={add}>
        <TitleField ref={first} title={title} setTitle={setTitle} setNote={setNote} />
        <label className="board-field">
          <span>Give it to</span>
          <select className={role ? "mono" : ""} value={role} onChange={(e) => setRole(e.target.value)}>
            <option value="">Not assigned yet</option>
            {roles.map((r) => <option key={r} value={r}>{r}</option>)}
          </select>
          <small>Or choose “Not assigned yet”. The planner, or you, can hand it out later.</small>
        </label>
        <label className="board-field">
          <span>Notes <em>Optional</em></span>
          <textarea {...PLAIN_TEXT} rows={3} value={note} placeholder="Links, files to read, what done looks like" onChange={(e) => setNote(e.target.value)} />
        </label>
        {error && <p className="error" role="alert">{error}</p>}
        <p className="new-task-says">{role
          ? <>The card goes in To do. <code>{role}</code> gets it after its current task and moves the card as it works.</>
          : "The card goes in To do. Nobody is told about it until it is given to an agent."}</p>
      </form>
    </SidePanel>
  );
}

function Task({ team, card, pv, onChanged, onOpenTerminal, onReview, onMove, onRemove, onGive, onEdit, chosen, choosing, onChoose, dragging, onDrag }: {
  team: string;
  card: BoardCard;
  pv: Previews;
  onChanged: () => void;
  onOpenTerminal: (role: string) => void;
  onReview: (team: string, role: string) => void;
  onMove: (status: BoardStatus) => void;
  onRemove: () => void;
  onGive: () => void;
  onEdit: () => void;
  /** Paper "Board: two cards chosen": ⌘-click or Shift-click chooses; once one is, each card shows its checkbox. */
  chosen: boolean;
  choosing: boolean;
  onChoose: () => void;
  dragging: boolean;
  onDrag: (height: number | null) => void;
}) {
  const agent = card.status === "doing" ? card.agent ?? null : null;
  const branch = card.status === "review" ? card.branch ?? null : null;
  const needs = !!agent && !!SAYS[agent.state];
  const done = card.status === "done";
  const line = agent ? (agent.state === "working" ? `Working for ${since(agent.since_s ?? 0)}` : [DOING[agent.state], since(agent.since_s ?? 0)].join(" · "))
    : done ? [card.note, card.moved_s < 60 ? "just now" : `${since(card.moved_s)} ago`].filter(Boolean).join(" · ") : "";
  const shown = branch && branch.ahead > 0 && card.role ? card.role : null; // Paper "Preview: states"
  const pr = shown ? pv.of(team, shown) : undefined;
  const asker = card.role ?? (card.by !== "you" ? card.by : null); // who waits for the answer
  const classes = ["task", needs && "needs", done && "finished", done && card.note.startsWith("merged into") && card.moved_s < MERGED_GLOW_S && "merged",
    chosen && "chosen", dragging && "dragging"];
  // The card's own keys, as its menu shows them: ⌘1–⌘4 move it, ⌫ removes it.
  const keys = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget) return;
    const n = Number(e.key);
    if ((e.metaKey || e.ctrlKey) && n >= 1 && n <= COLUMNS.length) {
      e.preventDefault();
      const to = COLUMNS[n - 1][0];
      if (to !== card.status) onMove(to);
    } else if ((e.key === "Backspace" || e.key === "Delete") && !e.metaKey && !e.ctrlKey) {
      e.preventDefault();
      onRemove();
    }
  };
  return (
    <div className={classes.filter(Boolean).join(" ")} data-testid={`task-${card.id}`} tabIndex={0} role="group" aria-label={card.title}
      draggable onDragStart={(e) => {
        e.dataTransfer.setData("text/plain", card.id);
        e.dataTransfer.effectAllowed = "move";
        onDrag(e.currentTarget.offsetHeight);
      }} onDragEnd={() => onDrag(null)}
      onClick={(e) => {
        if (!(e.metaKey || e.ctrlKey || e.shiftKey) || (e.target as Element).closest("button, a, input, select, textarea")) return;
        e.preventDefault();
        onChoose();
      }}
      onKeyDown={keys}>
      <div className="task-head">
        {(choosing || chosen) && <Checkbox checked={chosen} onChange={onChoose} aria-label={`Choose ${card.title}`} />}
        <div className="task-title">{card.title}</div>
        <CardMenu card={card} onGive={onGive} onEdit={onEdit} onMove={onMove} onRemove={onRemove} />
      </div>
      {card.needs_you && (
        <div className="task-line task-waits"><StatusMark state="needs" label="Needs you" />
          <span>{card.note || "Waiting for your answer"}</span>
        </div>
      )}
      {!card.role && !done && (
        <div className="task-unassigned">
          <span className="task-quiet">Not assigned yet</span>
          {card.needs_you && asker && <Key size="sm" onClick={() => onOpenTerminal(asker)}>Answer</Key>}
        </div>
      )}
      {(card.role || line) && (
        <div className="task-who">
          {card.role && <Seat team={team} role={card.role} state={cardState(card, agent?.state)} />}
          {branch ? <span>{plural(branch.files, "file")} · <b className="add">+{branch.add}</b> <b className="del">−{branch.del}</b></span>
            : line && <span className={needs ? "says" : ""}>{line}</span>}
        </div>
      )}
      {!done && !card.needs_you && card.note && <div>{card.note}</div>}
      {agent?.state === "asking" && agent.fix && <div>“{agent.fix.text}”</div>}
      {branch && (branch.tests || branch.notes.length > 0 || pr) && (
        <div className="task-checks">
          {branch.tests && (
            <div className={`task-line check-${branch.tests.state}`}>
              <StatusMark state={branch.tests.state === "ok" ? "done" : branch.tests.state === "bad" ? "failed" : branch.tests.state === "running" ? "checking" : "note"} />
              <span>{branch.tests.text}</span>
            </div>
          )}
          {noted(branch.notes).map(({ author, n }) => (
            <div key={author} className="task-line check-warn"><StatusMark state="note" /><span><code>{author}</code> left {plural(n, "comment")}</span></div>
          ))}
          {pr?.state === "running" && (
            <div className="task-line"><StatusMark state="checking" label="Running" /><span>Preview running at <code>{host(pr)}</code></span>
              <TextAction size="sm" disabled={pv.busy} onClick={() => pv.stop(team, shown!)}>Stop preview</TextAction></div>
          )}
          {pr?.state === "starting" && <div className="task-line check-running"><StatusMark state="checking" label="Starting" /><span>Starting the preview…</span></div>}
          {pr?.state === "failed" && <div className="task-line check-bad"><StatusMark state="failed" /><span>The preview didn’t start</span></div>}
        </div>
      )}
      {agent && needs && agent.fix && <FixButtons team={team} pane={agent} onChanged={onChanged} onOpenTerminal={onOpenTerminal} />}
      {shown && (
        <div className="card-buttons">
          <Key size="sm" onClick={() => onReview(team, shown)}>Review changes</Key>
          {!pr && <TextAction size="sm" disabled={pv.busy} onClick={() => pv.start(team, shown)}>Start preview</TextAction>}
          {pr?.state === "running" && <TextAction size="sm" onClick={() => pr.url && openLink(pr.url)}>Open preview</TextAction>}
          {pr?.state === "failed" && <TextAction size="sm" onClick={() => onReview(team, shown)}>See why</TextAction>}
        </div>
      )}
    </div>
  );
}

/** The Board tab: what the team is doing, as cards the agents and the person move through four columns. */
export default function Board({ team, pollMs = 5000, refreshKey = 0, roles, onNewTeam, onNewTask, onOpenTerminal, onReview }: {
  team: string | null;
  pollMs?: number;
  /** Changes when a card was added from outside, so the board reads again at once. */
  refreshKey?: number;
  /** Who a card can be given to; the agents on the board when the window does not say. */
  roles?: string[];
  onNewTeam: () => void;
  onNewTask: () => void;
  onOpenTerminal: (role: string) => void;
  onReview: (team: string, role: string) => void;
}) {
  const [data, setData] = useState<BoardData | null>(null);
  const [offline, setOffline] = useState(false);
  const [toast, setToast] = useState<{ text: ReactNode; cards?: string[]; undo?: string; n: number; failed?: boolean } | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [drag, setDrag] = useState<{ id: string; height: number } | null>(null);
  const [over, setOver] = useState<BoardStatus | null>(null);
  const shown = useRef(0); // each toast has its own key, so a second change restarts the wait
  const [giving, setGiving] = useState<BoardCard | null>(null);
  const [editing, setEditing] = useState<BoardCard | null>(null);
  const pv = usePreviews(pollMs, onReview);

  // Another team: nothing open, no toast, so an Undo can never reach a card of the old team.
  useEffect(() => {
    setToast(null);
    setGiving(null);
    setEditing(null);
    setChosen(new Set());
  }, [team]);

  // Escape lets go of the chosen cards, unless a menu or sheet is open and takes it.
  const choosing = chosen.size > 0;
  useEffect(() => {
    if (!choosing) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector('[aria-modal="true"], [role="menu"]')) return;
      setChosen(new Set());
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [choosing]);

  const refresh = useQueuedPoll(async (live) => {
    try {
      const d = await boardGet(team!);
      if (live()) {
        setData(d);
        setOffline(false);
      }
    } catch (e) {
      if (live()) setOffline(brainGone(e));
    }
  }, pollMs, [team, refreshKey], !!team);

  if (!team) {
    return (
      <div className="team empty">
        <p>No team is running. Start one from New team.</p>
        <Key kind="primary" onClick={onNewTeam}>New team</Key>
      </div>
    );
  }
  if (!data)
    return <div className="board">{offline ? <Offline team /> : <p className="board-loading"><Spinner label={null} />Loading the tasks…</p>}</div>;

  const cards = data.cards;
  const planners = [...new Set(cards.map((c) => c.by).filter((by) => by !== "you"))];
  const count = (s: string) => cards.filter((c) => c.status === s).length;
  const givable = roles ?? [...new Set(cards.map((c) => c.role).filter((r): r is string => !!r))];
  const planner = planners[0] ?? givable.find((r) => /plan/i.test(r)); // who the empty board names
  const dropping = drag ? cards.find((c) => c.id === drag.id) ?? null : null;
  const picked = cards.filter((c) => chosen.has(c.id));
  const toldRoles = [...new Set(picked.filter((c) => c.status !== "done" && c.role).map((c) => c.role!))];

  /** A change to a card: what the brain says back is the toast, with Undo for as long as the brain keeps it. */
  const run: Run = async (card, change, done) => {
    try {
      const got = await change();
      setToast({ ...done(!!(got as { told?: boolean } | null)?.told), cards: [card.id], n: ++shown.current });
    } catch (e) {
      setToast({ text: words(e), n: ++shown.current, failed: true });
    }
    refresh();
  };
  const move = (card: BoardCard, status: BoardStatus) => run(card, () => boardMoveTell(team, card.id, status), (told) =>
    status === "done" && card.role && told
      ? { text: <>Moved to Done. <code>{card.role}</code> was told the task is done.</>, undo: "Move back" }
      : { text: `Moved to ${LABEL[status]}.` });
  const remove = (card: BoardCard) => run(card, () => boardRemove(team, card.id), (told) =>
    card.role && told
      ? { text: <>Removed “{card.title}”. <code>{card.role}</code> stopped this task and stays stopped. Its edits stay in its copy.</>, undo: "Put it back" }
      : { text: `Removed “${card.title}”.` });
  /** The chosen cards to one column, each told as one card would be; one Undo takes them all back. */
  const moveChosen = async (status: BoardStatus) => {
    const ids = cards.filter((c) => chosen.has(c.id) && c.status !== status).map((c) => c.id);
    const moved: string[] = [];
    setChosen(new Set());
    try {
      for (const id of ids) {
        await boardMoveTell(team, id, status);
        moved.push(id);
      }
      setToast({ text: `Moved ${plural(moved.length, "task")} to ${LABEL[status]}.`, cards: moved, n: ++shown.current });
    } catch (e) {
      setToast({ text: words(e), cards: moved.length ? moved : undefined, n: ++shown.current, failed: true });
    }
    refresh();
  };
  const undo = async () => {
    const ids = toast?.cards;
    if (!ids?.length) return;
    try {
      for (const id of ids) await boardUndo(team, id);
      setToast({ text: "Undone.", n: ++shown.current });
    } catch (e) {
      setToast({ text: words(e), n: ++shown.current, failed: true });
    }
    refresh();
  };

  return (
    <div className="board">
      {offline && <Offline team />}
      <div className="board-body">
        <div className="board-head">
          <h1>{data.title || "Board"}</h1>
          {cards.length > 0 && <p>{plural(cards.length, "task")}{planners.length > 0 && <> planned by <code>{planners.join(", ")}</code></>}, {count("done")} done</p>}
        </div>
        <div className={`board-columns${choosing ? " choosing" : ""}`}>
          {COLUMNS.map(([id, label]) => (
            <section key={id} className="board-col" aria-label={label}
              onDragOver={(e) => {
                if (!dropping) return;
                e.preventDefault();
                e.dataTransfer.dropEffect = "move";
                setOver(id);
              }}
              onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && setOver(null)}
              onDrop={(e) => {
                e.preventDefault();
                const card = dropping;
                setDrag(null);
                setOver(null);
                if (card && card.status !== id) void move(card, id);
              }}>
              <div className="board-col-head">
                <h2>{label}</h2>
                <span className="board-count">{count(id)}</span>
                <span className="grow" />
                {id === "todo" && cards.length > 0 && <Key size="xs" onClick={onNewTask}>+ New task</Key>}
              </div>
              <div className="board-cards">
                {cards.filter((c) => c.status === id).map((c) => (
                  <Task key={c.id} team={data.team} card={c} pv={pv} onChanged={refresh} onOpenTerminal={onOpenTerminal}
                    onReview={onReview} onMove={(to) => void move(c, to)} onRemove={() => void remove(c)}
                    onGive={() => setGiving(c)} onEdit={() => setEditing(c)}
                    chosen={chosen.has(c.id)} choosing={choosing} onChoose={() => setChosen((was) => {
                      const now = new Set(was);
                      if (!now.delete(c.id)) now.add(c.id);
                      return now;
                    })}
                    dragging={drag?.id === c.id} onDrag={(height) => { setDrag(height === null ? null : { id: c.id, height }); if (height === null) setOver(null); }} />
                ))}
                {dropping && over === id && dropping.status !== id && (
                  <div className="board-drop" style={{ height: drag!.height }}>
                    {id === "done" && dropping.role && <span><code>{dropping.role}</code> is told the task is done</span>}
                  </div>
                )}
                {id === "todo" && cards.length === 0 && (
                  <div className="board-empty">
                    <h3>No tasks yet</h3>
                    <p>{planner ? <><code>{planner}</code> adds tasks here when it plans the work.</> : "Agents add tasks here when they plan the work."} You can add one yourself.</p>
                    <Key size="sm" onClick={onNewTask}>+ New task</Key>
                  </div>
                )}
                {id === "review" && cards.length > 0 && count(id) === 0 && (
                  <div className="board-none">No work to review yet. Finished work lands here with its diff and checks.</div>
                )}
              </div>
            </section>
          ))}
        </div>
      </div>
      {giving && (
        <GiveSheet card={giving} roles={givable} onClose={() => setGiving(null)}
          onGive={(role) => {
            const card = giving;
            setGiving(null);
            void run(card, () => boardAssign(team, card.id, role), (told) => ({ text: role ? <>Given to <code>{role}</code>.{told ? "" : " It wasn’t told: it isn’t running."}</> : "Taken back: not assigned." }));
          }} />
      )}
      {editing && (
        <EditSheet card={editing} onClose={() => setEditing(null)}
          onSave={(change) => {
            const card = editing;
            setEditing(null);
            void run(card, () => boardEdit(team, card.id, change), () => ({ text: "Saved." }));
          }} />
      )}
      {choosing && (
        <div className="board-chosen" role="toolbar" aria-label="Chosen tasks">
          <strong>{plural(picked.length, "task")} chosen</strong>
          <span className="board-chosen-rule" />
          <MenuButton label="Move to…" className="ui-key ui-key-secondary ui-key-sm" width={312}>
            <MenuHeading>Move {plural(picked.length, "task")} to</MenuHeading>
            {COLUMNS.map(([id, label], i) => {
              const all = picked.every((c) => c.status === id);
              return (
                <MenuItem key={id} checked={all} disabled={all} hint={`⌘${i + 1}`} onSelect={() => void moveChosen(id)}
                  detail={id === "done" && toldRoles.length ? (toldRoles.length === 1
                    ? <><code>{toldRoles[0]}</code> is told the task is done</>
                    : <>{andList(toldRoles)} are told their tasks are done</>) : undefined}>
                  {label}
                </MenuItem>
              );
            })}
          </MenuButton>
          <TextAction size="sm" onClick={() => setChosen(new Set())}>Clear</TextAction>
        </div>
      )}
      {toast && (
        <Notice key={toast.n} ms={UNDO_MS} state={toast.failed ? "failed" : "done"} onDone={() => setToast(null)}
          action={toast.cards && !toast.failed && <TextAction size="sm" onClick={() => { setToast(null); void undo(); }}>{toast.undo ?? "Undo"}</TextAction>}>
          {toast.text}
        </Notice>
      )}
      {pv.sheet}
    </div>
  );
}
