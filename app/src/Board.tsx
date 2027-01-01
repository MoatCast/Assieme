import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  boardAssign, boardEdit, boardGet, boardMoveTell, boardRemove, boardUndo, openLink,
  type BoardCard, type BoardData, type BoardStatus, type Pane, type Preview, type ReviewWaiting, type TeamFinding, type Told,
} from "./bridge";
import { host, usePreviews, type Previews } from "./Preview";
import Offline, { brainGone } from "./Offline";
import { agentStates, GiveTo, heldLine, TitleField, words } from "./NewTask";
import Musician from "./Musician";
import { guessSeat, useBand } from "./band";
import { useMusicianMode } from "./musicianMode";
import { PLAIN_TEXT, Checkbox, IconButton, Key, MenuButton, MenuDivider, MenuHeading, MenuItem, Notice, Sheet, Spinner, StatusMark, TextAction, Tooltip, withCode } from "./ui";
import "./Board.css";
import { andList, clock, plural, taskTitle } from "./format";
import { useCardDrag } from "./useCardDrag";
import { useKept } from "./useKept";
import { useQueuedPoll } from "./usePoll";
import { typing } from "./useShortcuts";

export const COLUMNS = [["todo", "To do"], ["doing", "Doing"], ["review", "Review"], ["done", "Done"]] as const;
/** The brain keeps a card's undo for 30 s, so the notice that offers it stays that long. */
export const UNDO_MS = 30_000;

/** A moment `s` seconds ago, as "13:06". */
const at = (s: number) => clock(new Date(Date.now() - s * 1000));

/** The card's agent has commits that aren't merged. */
const unmerged = (c: BoardCard) => !!c.role && (c.branch?.ahead ?? 0) > 0;

/** What Done does, said in its menus and its drop place before the person lets go. */
const toldDone = (card: BoardCard) => <><code>{card.role}</code> is told the task is done.{unmerged(card) && " Its changes are not merged."}</>;

/** One line of a card: what is new about it, and a second fact on pointing. */
type Line = { mark?: "done" | "needs" | "failed" | "note" | "checking"; text: ReactNode; tone?: "needs" | "note" | "assieme" | "mute"; tip?: ReactNode };
type News = { lines: Line[]; key?: "answer" | "review"; link?: "see-why" | "resume" | "start-preview" | "open-preview" };
const TEST_LINE: Record<string, Pick<Line, "mark" | "tone">> = {
  ok: { mark: "done" }, bad: { mark: "failed", tone: "needs" }, running: { mark: "checking", tone: "assieme" } };

/** What a card has to say beside its title and its agent, from Paper BoardCard: a few words and one key, or nothing. The
 *  first that fits wins, so a pause and Assieme's help hide the agent's question. */
function newsOf(card: BoardCard, { helping, planning, made, pr }: { helping: boolean; planning: boolean; made: number; pr?: Preview }): News {
  const { role, said } = card;
  const agent = card.status === "doing" ? card.agent : null;
  const mute = (text: ReactNode, tip?: ReactNode): News => ({ lines: [{ text, tone: "mute", tip }] });
  const needs = (text: ReactNode): Line => ({ mark: "needs", tone: "needs", text });
  if (agent?.fix?.pause) return { ...mute(`Paused at ${agent.fix.pause.at}`, <>The task waits until <code>{role}</code> resumes.</>), link: "resume" };
  if (agent?.fix?.budget) return { ...mute("Paused at the daily limit"), link: "resume" };
  if (agent?.state === "stuck" && helping) return { lines: [{ text: "Assieme is helping it", tone: "assieme" }] }; // the map may lag behind the card
  if (card.needs_you && !role)
    return { lines: [needs(said.startsWith(`${card.by} `) ? <><code>{card.by}</code>{said.slice(card.by.length)}</> : said || "Waiting for your answer")], key: "answer" };
  if (card.needs_you || agent?.state === "asking") return { lines: [needs("Has a question")], key: "answer" };
  if (agent?.state === "stuck" || agent?.state === "waiting") return { lines: [needs(agent.state === "stuck" ? "No progress" : "Has work waiting")], link: "see-why" };
  if (agent && agent.state !== "working") return mute({ "at-limit": "Waiting for a limit", idle: "Not working right now", exited: "Stopped" }[agent.state]);
  if (agent && planning) return mute("Planning. Its tasks appear here.");
  if (card.status === "todo" && role) return mute(<><code>{role}</code> takes it next</>);
  if (card.status === "done") {
    if (planning && made) return mute(<><code>{role}</code> made {plural(made, "task")}</>);
    const what = said.startsWith("merged into") ? `merged ${at(card.moved_s)}` : said.replace(/\.$/, "");
    return role || what ? mute(<>{role && <code>{role}</code>}{role && what && ", "}{what}</>) : { lines: [] };
  }
  if (card.status !== "review") return { lines: [] };
  const { branch } = card;
  if (!branch || !unmerged(card)) return said ? mute(said) : { lines: [] };
  const lines: Line[] = [], { tests, notes } = branch;
  // the service's own words when they say more than its counts do
  const counted = tests?.state === "ok" && !!tests.passed && !tests.failed;
  if (tests) lines.push({ ...(TEST_LINE[tests.state] ?? { mark: "note" }), text: counted ? "Tests pass" : tests.text,
    tip: counted && `${tests.passed} of ${tests.passed}, after the last edit` });
  if (notes.length) lines.push({ mark: "note", tone: "note", text: plural(notes.length, "comment"), tip: withCode(`From ${andList([...new Set(notes)].map((n) => `\`${n}\``))}`) });
  if (pr?.state === "starting") lines.push({ mark: "checking", tone: "assieme", text: "Starting the preview…" });
  if (pr?.state === "failed") lines.push({ mark: "failed", tone: "needs", text: "The preview didn’t start" });
  return { lines, key: "review", link: !pr ? "start-preview" : pr.state === "running" ? "open-preview" : pr.state === "failed" ? "see-why" : undefined };
}

/** The card's own state, not what its agent does elsewhere: only a card in Doing follows the agent live. */
export const cardState = (card: Pick<BoardCard, "status" | "needs_you">, live: string | undefined) =>
  card.needs_you ? "asking" : card.status === "doing" ? live ?? "idle" : card.status === "todo" ? "idle" : "done";

/** Words with a second fact on pointing; `tabIndex`, as the fact stands nowhere else. */
const Tipped = ({ tip, className, children }: { tip?: ReactNode; className?: string; children: ReactNode }) =>
  tip ? <Tooltip text={tip}><span className={className} tabIndex={0}>{children}</span></Tooltip> : <span className={className}>{children}</span>;

/** What a change says after it is done, and the words of its Undo ("Move back", "Put it back"). */
type Said = { text: ReactNode; undo?: string; review?: string };
type Run = (card: BoardCard, change: () => Promise<unknown>, done: (told: Told) => Said) => Promise<void>;
const LABEL = Object.fromEntries(COLUMNS) as Record<BoardStatus, string>;

/** The ••• of Paper IconButton, as the label of a menu's button. */
const Dots = () => (
  <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
    <g fill="currentColor"><circle cx="3" cy="8" r="1.5" /><circle cx="8" cy="8" r="1.5" /><circle cx="13" cy="8" r="1.5" /></g>
  </svg>
);

/** A card's "•••": give it to an agent, edit it, move it to another column, or remove it. Paper "Board: card menu". */
function CardMenu({ card, preview, onMove, onRemove, onGive, onEdit }: {
  card: BoardCard;
  /** Its preview runs at this address. */
  preview?: { at: string; stop: () => void };
  onMove: (status: BoardStatus) => void;
  onRemove: () => void;
  onGive: () => void;
  onEdit: () => void;
}) {
  return (
    <MenuButton label={<Dots />} className="ui-icon-button" ariaLabel={`More for ${card.title}`} width={312}>
      <MenuItem hint={card.role ? <code>{card.role}</code> : undefined} onSelect={onGive}>Give it to…</MenuItem>
      <MenuItem onSelect={onEdit}>Edit…</MenuItem>
      {preview && <MenuItem hint={<code>{preview.at}</code>} onSelect={preview.stop}>Stop preview</MenuItem>}
      <MenuDivider />
      <MenuHeading>Move to</MenuHeading>
      {COLUMNS.map(([id, label], i) => (
        <MenuItem key={id} checked={card.status === id} disabled={card.status === id} hint={`⌘${i + 1}`}
          detail={id === "done" && card.role && card.status !== "done" ? toldDone(card) : undefined}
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
function GiveSheet({ card, roles, states, reads, finding, onClose, onGive }: {
  card: BoardCard; roles: string[]; states: Record<string, string>; reads: string[]; finding: boolean;
  onClose: () => void; onGive: (role: string | null) => void;
}) {
  const [role, setRole] = useState(card.role ?? "");
  return (
    <Sheet title="Give it to…" onClose={onClose}
      actions={<><TextAction onClick={onClose}>Cancel</TextAction><Key kind="primary" onClick={() => onGive(role || null)}>Give it</Key></>}>
      <div className="board-field">
        <span>{card.title}</span>
        <GiveTo roles={roles} states={states} reads={reads} finding={finding} role={role} onChange={setRole} />
      </div>
    </Sheet>
  );
}

/** "Edit…": the card's words and its notes. It closes once they are saved; a refusal shows here, with the words still in
 *  their fields. */
function EditSheet({ card, onClose, onSave }: { card: BoardCard; onClose: () => void; onSave: (change: { title: string; note: string }) => Promise<void> }) {
  const [title, setTitle] = useState(card.title);
  const [note, setNote] = useState(card.note);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const save = async () => {
    setSaving(true);
    setError("");
    try {
      await onSave({ title: title.trim(), note });
    } catch (e) {
      setError(words(e));
      setSaving(false);
    }
  };
  return (
    <Sheet title="Edit task" onClose={onClose}
      actions={<><TextAction onClick={onClose}>Cancel</TextAction><Key kind="primary" disabled={saving || !title.trim()} onClick={() => void save()}>Save</Key></>}>
      <TitleField title={title} setTitle={setTitle} setNote={setNote} />
      <label className="board-field"><span>Notes</span><textarea {...PLAIN_TEXT} rows={3} value={note} onChange={(e) => setNote(e.target.value)} /></label>
      {error && <p className="error" role="alert">{error}</p>}
    </Sheet>
  );
}

/** The column ⌘1–⌘4 name, as the "Move to" menus show them; undefined for any other key. */
const columnKey = (e: React.KeyboardEvent) => (e.metaKey || e.ctrlKey ? COLUMNS[Number(e.key) - 1]?.[0] : undefined);

export function Task({ team, card, pv, helping, planning, made, onOpenTerminal, onReview, onMove, onRemove, onGive, onEdit, chosen, choosing, onChoose, dragging }: {
  team: string;
  card: BoardCard;
  pv: Previews;
  /** Assieme is working on its agent's stall. */
  helping: boolean;
  /** The team's own first card, held by its planner. */
  planning: boolean;
  /** How many tasks its agent added: the planner's own card says so once it is done. */
  made: number;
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
}) {
  const agent = card.status === "doing" ? card.agent : null;
  const shown = card.status === "review" && unmerged(card) ? card.role : null; // Paper "Preview: states"
  const pr = shown ? pv.of(team, shown) : undefined;
  const { lines, key, link } = newsOf(card, { helping, planning, made, pr });
  const done = card.status === "done";
  const paused = link === "resume";
  const helped = agent?.state === "stuck" && !paused && helping;
  // who waits for the answer, and whose page says why
  const who = card.role ?? (card.by !== "you" && card.by !== "assieme" ? card.by : null);
  const named = !done && !!card.role && (card.status !== "todo" || card.needs_you); // in To do its line names it
  const band = useBand(team);
  const faces = useMusicianMode() !== "off";
  const since = agent?.state === "working" && !paused && `Working since ${at(agent.since_s ?? 0)}`;
  const seat = card.role ? band[card.role] ?? guessSeat(card.role) : null;
  const title = card.own ? taskTitle(card.title) : card.title;
  const open = (act: () => void, words: string, tip?: string) => {
    const action = <TextAction size="sm" align="start" disabled={link === "start-preview" && pv.busy} onClick={act}>{words}</TextAction>;
    return tip ? <Tooltip text={tip}>{action}</Tooltip> : action;
  };
  const follow = link === "start-preview" ? open(() => pv.start(team, shown!), "Start preview")
    : link === "open-preview" ? open(() => pr!.url && openLink(pr!.url), "Open preview", `Running at ${host(pr!)}`)
    : link === "see-why" ? open(() => (shown ? onReview(team, shown) : onOpenTerminal(card.role!)), "See why")
    : link === "resume" && card.role ? open(() => onOpenTerminal(card.role!), "Resume") : null;
  const classes = ["task", (done || paused) && "resting", done && "done", chosen && "chosen", dragging && "dragging"];
  // The card's own keys, as its menu shows them: ⌘1–⌘4 move it, ⌫ removes it. In the open menu they click its item,
  // which also closes the menu.
  const keys = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const target = e.target as Element;
    if (typing(target)) return;
    const menu = target.closest('[role="menu"]');
    const to = columnKey(e);
    if (to) {
      e.preventDefault();
      if (menu) menu.querySelectorAll<HTMLElement>('[role="menuitemradio"]')[COLUMNS.findIndex(([id]) => id === to)].click();
      else if (to !== card.status) onMove(to);
    } else if ((menu || target === e.currentTarget) && (e.key === "Backspace" || e.key === "Delete") && !e.metaKey && !e.ctrlKey) {
      e.preventDefault();
      if (menu) [...menu.querySelectorAll<HTMLElement>('[role="menuitem"]')].pop()!.click();
      else onRemove();
    }
  };
  return (
    <div className={classes.filter(Boolean).join(" ")} data-testid={`task-${card.id}`} tabIndex={0} role="group" aria-label={card.title}
      data-card-id={card.id} data-move-keys
      onClick={(e) => {
        if (!(e.metaKey || e.ctrlKey || e.shiftKey) || (e.target as Element).closest("button, a, input, select, textarea")) return;
        e.preventDefault();
        onChoose();
      }}
      onKeyDown={keys}>
      <div className="task-head">
        {(choosing || chosen) && <Checkbox checked={chosen} onChange={onChoose} aria-label={`Choose ${card.title}`} />}
        {title === card.title ? <div className="task-title">{title}</div>
          : <Tooltip text={card.title}><div className="task-title">{title}</div></Tooltip>}
      </div>
      <div className="task-tools">
        <CardMenu card={card} onGive={onGive} onEdit={onEdit} onMove={onMove} onRemove={onRemove}
          preview={pr?.state === "running" ? { at: host(pr), stop: () => pv.stop(team, shown!) } : undefined} />
        {done && <IconButton icon="close" aria-label={`Remove ${card.title}`} tip="Remove" onClick={onRemove} />}
      </div>
      {(named || lines.length > 0) && (
        <div className="task-body">
          <div className="task-news">
            {named && <Tipped className="mono name" tip={!faces && since}>{card.role}</Tipped>}
            {lines.map((l, i) => (
              <div key={i} className={`task-line${l.tone ? ` ${l.tone}` : ""}`}>
                {l.mark && <StatusMark state={l.mark} label={l.mark === "needs" ? "Needs you" : undefined} inLine />}
                <Tipped tip={l.tip}>{l.text}</Tipped>
              </div>
            ))}
            {key && follow}
          </div>
          {named && faces && (
            <Tipped className="task-face" tip={since}>
              <Musician instrument={seat!.musician} state={paused ? "idle" : helped ? "working" : cardState(card, agent?.state)} role={card.role!} noDot />
            </Tipped>
          )}
        </div>
      )}
      {(key || follow) && (
        <div className="task-actions">
          {key === "answer" && who && <Key size="sm" onClick={() => onOpenTerminal(who)}>Answer</Key>}
          {key === "review" && <Key size="sm" onClick={() => onReview(team, shown!)}>Review</Key>}
          {!key && follow}
          {shown && <Tipped className="task-size" tip={plural(card.branch!.files, "file")}><b className="add">+{card.branch!.add}</b> <b className="del">−{card.branch!.del}</b></Tipped>}
        </div>
      )}
    </div>
  );
}

/** The Board tab: what the team is doing, as cards the agents and the person move through four columns. */
export default function Board({ team, pollMs = 5000, refreshKey = 0, roles, helping, panes = [], waiting = [], findings = [], onNewTask, onOpenTerminal, onReview }: {
  team: string;
  pollMs?: number;
  /** Changes when a card was added from outside, so the board reads again at once. */
  refreshKey?: number;
  /** Who a card can be given to; the agents on the board when the window does not say. */
  roles?: string[];
  /** The agents whose stall Assieme is working on. */
  helping: string[];
  /** The team's agents, and the changes that wait for review: what "Give it to…" says about each. */
  panes?: Pane[];
  waiting?: ReviewWaiting[];
  /** The team's findings: a task made from one can't be given to an agent that only reads. */
  findings?: TeamFinding[];
  onNewTask: () => void;
  onOpenTerminal: (role: string) => void;
  onReview: (team: string, role: string) => void;
}) {
  const [data, setData] = useKept<BoardData>(`board/${team}`);
  const [offline, setOffline] = useState(false);
  const [toast, setToast] = useState<(Said & { cards?: string[]; n: number; failed?: boolean }) | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const { drag, over, props: dragProps } = useCardDrag((id, to) => {
    const card = data?.cards.find((c) => c.id === id);
    if (card && card.status !== to) void move(card, to as BoardStatus);
  });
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
      const d = await boardGet(team);
      if (live()) {
        setData(d);
        setOffline(false);
      }
    } catch (e) {
      if (live()) setOffline(brainGone(e));
    }
  }, pollMs, [team, refreshKey]);

  if (!data)
    return <div className="board">{offline ? <Offline team /> : <p className="board-loading"><Spinner label={null} />Loading the tasks…</p>}</div>;

  const cards = data.cards.filter((c) => !c.cleared); // a finished card taken off the board still counts in the head
  const count = (s: string) => cards.filter((c) => c.status === s).length;
  /** The planner's own card, the team's first: it plans, and its tasks are the work. */
  const planning = (c: BoardCard) => !!c.own && !!c.role && (panes.find((p) => p.role === c.role)?.kind === "planner" || /plan/i.test(c.role));
  const listed = data.cards.filter((c) => !planning(c)); // the head counts the work, not the planning of it
  const planners = listed.some((c) => c.by === "you") ? [] : [...new Set(listed.map((c) => c.by))]; // named only when they planned them all
  const givable = roles ?? [...new Set(cards.map((c) => c.role).filter((r): r is string => !!r))];
  const dropping = drag ? cards.find((c) => c.id === drag.id) ?? null : null;
  const picked = cards.filter((c) => chosen.has(c.id));
  const told = picked.filter((c) => c.status !== "done" && c.role);
  const toldRoles = [...new Set(told.map((c) => c.role!))];

  /** A change to a card: what the brain says back is the toast, with Undo for as long as the brain keeps it. */
  const run: Run = async (card, change, done) => {
    try {
      const got = await change();
      setToast({ ...done((got as { told?: Told } | null)?.told ?? "nobody"), cards: [card.id], n: ++shown.current });
    } catch (e) {
      setToast({ text: words(e), n: ++shown.current, failed: true });
    }
    refresh();
  };
  /** When a held message reaches the card's agent, or null when it went in or none was sent. */
  const later = (card: BoardCard, told: Told) => {
    const line = card.role && heldLine(card.role, told);
    return line ? <><code>{card.role}</code>{line.slice(card.role!.length)}</> : null;
  };
  const move = (card: BoardCard, status: BoardStatus) => run(card, () => boardMoveTell(team, card.id, status), (told) =>
    status === "done" && unmerged(card)
      ? { text: <>Moved to Done. {later(card, told) ? <>{later(card, told)} Its changes are not merged.</> : <><code>{card.role}</code>’s changes are not merged.</>}</>,
        undo: "Move back", review: card.role! }
    : status === "done" && card.role && told === "now"
      ? { text: <>Moved to Done. <code>{card.role}</code> was told the task is done.</>, undo: "Move back" }
      : status === "done" && later(card, told) ? { text: <>Moved to Done. {later(card, told)}</>, undo: "Move back" }
      : { text: `Moved to ${LABEL[status]}.` });
  const remove = (card: BoardCard) => run(card, () => boardRemove(team, card.id), (told) =>
    card.role && told === "now"
      ? { text: <>Removed “{card.title}”. <code>{card.role}</code> stopped this task. Its edits stay in its copy.</>, undo: "Put it back" }
      : later(card, told) ? { text: <>Removed “{card.title}”. {later(card, told)}</>, undo: "Put it back" }
      : { text: `Removed “${card.title}”.` });
  /** One change to several cards; one Undo takes them all back. `says` gets "3 tasks", or "2 of 3 tasks" when one was refused. */
  const several = async (changing: BoardCard[], change: (id: string) => Promise<unknown>, says: (count: string) => string, after = (_: BoardCard[]) => "") => {
    const done: BoardCard[] = [];
    setChosen(new Set());
    const all = plural(changing.length, "task");
    const cardsDone = () => done.map((c) => c.id);
    try {
      for (const c of changing) {
        await change(c.id);
        done.push(c);
      }
      setToast({ text: says(all) + after(done), cards: cardsDone(), n: ++shown.current });
    } catch (e) {
      setToast({ text: done.length ? `${says(`${done.length} of ${all}`)} ${words(e)}${after(done)}` : words(e),
        cards: done.length ? cardsDone() : undefined, n: ++shown.current, failed: true });
    }
    refresh();
  };
  /** The chosen cards to one column, each told as one card would be. */
  const moveChosen = (status: BoardStatus) => several(cards.filter((c) => chosen.has(c.id) && c.status !== status),
    (id) => boardMoveTell(team, id, status), (count) => `Moved ${count} to ${LABEL[status]}.`,
    (moved) => (status === "done" && moved.some(unmerged) ? ` ${moved.length === 1 ? "Its" : "Their"} changes are not merged.` : ""));
  const clearDone = () => several(cards.filter((c) => c.status === "done"), (id) => boardRemove(team, id), (count) => `Cleared ${count} from Done.`);
  const undo = async () => {
    const ids = toast?.cards;
    if (!ids?.length) return;
    const left: string[] = [];
    let why = "";
    for (const id of ids) { // one refused card never keeps the others from going back
      try {
        await boardUndo(team, id);
      } catch (e) {
        why ||= words(e);
        left.push(id);
      }
    }
    const back = ids.length - left.length;
    setToast(left.length ? { text: back ? `Undone for ${back} of ${plural(ids.length, "task")}. ${why}` : why,
      cards: ids.length > 1 ? left : undefined, n: ++shown.current, failed: true } : { text: "Undone.", n: ++shown.current });
    refresh();
  };

  const back = toast?.cards && <TextAction size="sm" onClick={() => { setToast(null); void undo(); }}>{toast.undo ?? "Undo"}</TextAction>;

  return (
    <div className="board">
      {offline && <Offline team />}
      <div className="board-body">
        <div className="board-head">
          <h1>{data.title || "Board"}</h1>
          {listed.length > 0 && <p>{plural(listed.length, "task")}{planners.length > 0 && <> planned by <code>{planners.join(", ")}</code></>}, {listed.filter((c) => c.status === "done").length} done</p>}
        </div>
        <div className={`board-columns${choosing ? " choosing" : ""}`} {...dragProps}>
          {COLUMNS.map(([id, label]) => (
            <section key={id} className="board-col" aria-label={label} data-column={id}>
              <div className="board-col-head">
                <h2>{label}</h2>
                <span className="board-count">{count(id)}</span>
                <span className="grow" />
                {id === "done" && count(id) > 0 && <TextAction size="sm" align="end" onClick={() => void clearDone()}>Clear all</TextAction>}
                {id === "todo" && data.cards.length > 0 && <Key size="xs" onClick={onNewTask}>+ New task</Key>}
              </div>
              <div className="board-cards">
                {cards.filter((c) => c.status === id).map((c) => (
                  <Task key={c.id} team={data.team} card={c} pv={pv} helping={!!c.role && helping.includes(c.role)}
                    planning={planning(c)} made={data.cards.filter((x) => x !== c && x.by === c.role).length} onOpenTerminal={onOpenTerminal}
                    onReview={onReview} onMove={(to) => void move(c, to)} onRemove={() => void remove(c)}
                    onGive={() => setGiving(c)} onEdit={() => setEditing(c)}
                    chosen={chosen.has(c.id)} choosing={choosing} onChoose={() => setChosen((was) => {
                      const now = new Set(was);
                      if (!now.delete(c.id)) now.add(c.id);
                      return now;
                    })}
                    dragging={drag?.id === c.id} />
                ))}
                {dropping && over === id && dropping.status !== id && (
                  <div className="board-drop" style={{ height: drag!.height }}>
                    {id === "done" && dropping.role && <span>{toldDone(dropping)}</span>}
                  </div>
                )}
                {id === "todo" && data.cards.length === 0 && (
                  <div className="board-empty">
                    <h3>No tasks yet</h3>
                    <p>Tasks you add appear here, and any agent can take one.</p>
                    <Key size="sm" onClick={onNewTask}>+ New task</Key>
                  </div>
                )}
              </div>
            </section>
          ))}
        </div>
      </div>
      {giving && (
        <GiveSheet card={giving} roles={givable} states={agentStates(data.team, panes, helping, waiting)}
          reads={panes.filter((p) => p.edits === false).map((p) => p.role)} finding={findings.some((f) => f.task?.id === giving.id)}
          onClose={() => setGiving(null)}
          onGive={(role) => {
            const card = giving;
            setGiving(null);
            void run(card, () => boardAssign(team, card.id, role), (told) => ({ text: role
              ? <>Given to <code>{role}</code>.{told === "not_running" ? " It wasn’t told: it isn’t running."
                : told === "no_brief" ? " It wasn’t told: it never got its brief. Restart it first." : later({ ...card, role }, told) && <> {later({ ...card, role }, told)}</>}</>
              : "Taken back: not assigned." }));
          }} />
      )}
      {editing && (
        <EditSheet card={editing} onClose={() => setEditing(null)}
          onSave={async (change) => {
            const card = editing;
            await boardEdit(team, card.id, change);
            setEditing((now) => (now === card ? null : now));
            setToast({ text: "Saved.", cards: [card.id], n: ++shown.current });
            refresh();
          }} />
      )}
      {choosing && (
        <div className="board-chosen" role="toolbar" aria-label="Chosen tasks" data-move-keys
          onKeyDown={(e) => {
            const to = columnKey(e);
            if (!to) return;
            e.preventDefault();
            if (picked.some((c) => c.status !== to)) void moveChosen(to);
          }}>
          <strong>{plural(picked.length, "task")} chosen</strong>
          <span className="board-chosen-rule" />
          <MenuButton label="Move to…" className="ui-key ui-key-secondary ui-key-sm" width={312}>
            <MenuHeading>Move {plural(picked.length, "task")} to</MenuHeading>
            {COLUMNS.map(([id, label], i) => {
              const all = picked.every((c) => c.status === id);
              return (
                <MenuItem key={id} checked={all} disabled={all} hint={`⌘${i + 1}`} onSelect={() => void moveChosen(id)}
                  detail={id === "done" && toldRoles.length ? (toldRoles.length === 1
                    ? <><code>{toldRoles[0]}</code> is told the task is done.{told.some(unmerged) && " Its changes are not merged."}</>
                    : <>{withCode(andList(toldRoles.map((r) => `\`${r}\``)))} are told their tasks are done.{told.some(unmerged) && " Their changes are not merged."}</>) : undefined}>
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
          action={!toast.review && back}
          actionBelow={toast.review && (
            <><TextAction size="sm" align="start" onClick={() => { setToast(null); onReview(data.team, toast.review!); }}>Review changes</TextAction>{back}</>
          )}>
          {toast.text}
        </Notice>
      )}
      {pv.sheet}
    </div>
  );
}
