import { forwardRef, useEffect, useRef, useState, type ReactNode } from "react";
import { boardAdd, isNotAvailableYet, reviewWaiting, teamMap, type Pane, type ReviewWaiting, type TaskDraft, type TeamMap, type Told } from "./bridge";
import { Dropdown, Key, PLAIN_TEXT, SidePanel, TextAction } from "./ui";
import "./NewTask.css";
import { errorText, NOT_YET } from "./format";
import { useQueuedPoll } from "./usePoll";
import { stateWord } from "./listModel";
import { askCheck } from "./findingText";

export const words = (e: unknown) => (isNotAvailableYet(e) ? NOT_YET : errorText(e));

/** The brain keeps 120 characters of a card's title, and refuses notes past 2,000. */
const MAX_TITLE = 120, MAX_NOTE = 2000;

/** When a message the brain holds arrives. The other states hold nothing: it went in, or it never will. */
const WAITS: Partial<Record<Told, string>> = {
  question: "is told after you answer its question.",
  paused: "is told when it carries on.",
  brief: "is told once it has its brief.",
  unsent_text: "is told once you send or clear your text in its terminal.",
};
export const heldLine = (role: string, told: Told) => (WAITS[told] ? `${role} ${WAITS[told]}` : "");

/** What happens if `role` is given a task now; "" for an agent that can't get it, so nothing is claimed. */
export function toldLine(role: string, pane: Pane | undefined): string {
  if (!pane || pane.state === "exited" || pane.reachable === false) return "";
  // the brain's own order: a pause holds the message first, then its brief, then a question on screen, then your unsent text
  const held: Told | null = pane.paused_by_fix || pane.fix?.budget || pane.fix?.pause ? "paused"
    : pane.brief_coming ? "brief" : pane.state === "asking" ? "question" : pane.waiting ? "unsent_text" : null;
  return held ? heldLine(role, held) : `${role} is told now and moves the card as it works.`;
}

/** The agents whose stall Assieme is working on. */
export const helpedRoles = ({ panes, done }: Pick<TeamMap, "panes" | "done">) =>
  panes.filter((p) => p.state === "stuck" && !p.paused_by_fix && done.some((r) => r.agent === p.role && r.outcome === "checking"))
    .map((p) => p.role);

/** What each agent is doing, by role, for "Give it to". */
export const agentStates = (team: string, panes: Pane[], helping: string[], waiting: ReviewWaiting[]) =>
  Object.fromEntries(panes.map((p) => [p.role, stateWord(p, helping.includes(p.role), waiting.some((w) => w.team === team && w.role === p.role))]));

/** The rows of "Give it to", here and in a card's menu: not assigned yet, then each agent with what it is doing. `reads`:
 *  the agents that only read; for a task from a `finding` they can't be chosen, as they can't fix it. */
export const giveRows = ({ roles, states = {}, reads = [], finding }: {
  roles: string[]; states?: Record<string, string>; reads?: string[]; finding?: boolean;
}): { value: string; label: ReactNode; hint?: string; disabled?: boolean }[] => [
  { value: "", label: "Not assigned yet" },
  ...roles.map((r) => ({ value: r, label: <code>{r}</code>, ...(reads.includes(r) ? { hint: "Only reads", disabled: finding } : { hint: states[r] }) })),
];

const GiveTo = ({ role, onChange, label, ...who }: Parameters<typeof giveRows>[0] & { role: string; onChange: (role: string) => void; label: string }) => (
  <Dropdown label={label} wide value={role} onChange={onChange} options={giveRows(who)} />
);

/** "What needs doing": stops at the brain's limit and says how near it is. Words pasted past it go to the front of Notes, so nothing
 *  typed is lost without a word (bug 64). `bare`: no label of its own, under one that names several. */
export const TitleField = forwardRef<HTMLInputElement, { title: string; setTitle: (t: string) => void; setNote: (f: (n: string) => string) => void; bare?: boolean }>(
  function TitleField({ title, setTitle, setNote, bare }, ref) {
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
        {!bare && <span>What needs doing</span>}
        <input {...PLAIN_TEXT} ref={ref} value={title} aria-label="What needs doing" onChange={(e) => { setMoved(false); change(e.target.value); }} />
        {(title.length >= MAX_TITLE - 20 || moved) && (
          <small role="status">{moved ? "The rest went into Notes." : `${title.length} of ${MAX_TITLE} characters${title.length >= MAX_TITLE ? ". That is the most a task title takes." : ""}`}</small>
        )}
      </label>
    );
  });

/** "… of 2,000 characters" near the limit, as under the title; past it, why the task can't be added. */
function NoteCount({ length }: { length: number }) {
  if (length < MAX_NOTE - 20) return null;
  return <small role="status">{length > MAX_NOTE ? "Notes can have up to 2,000 characters."
    : `${length.toLocaleString("en-US")} of 2,000 characters`}</small>;
}

/** A card as the panel holds it: filled in from a finding, or typed. */
export type Draft = { title: string; notes: string; finding?: number; fixer?: string | null; confirmedBy?: string | null };

/** The New task panel. Paper "Board: new task"; filled in from findings, "Findings: new task(s)" on "Main window". */
export default function NewTask({ team, drafts, picked: joining, onClose, onAddAgent }: {
  team: string;
  /** One card each, filled in from findings; without them the panel starts empty. */
  drafts?: TaskDraft[] | Draft[];
  /** The agent just added for these cards: they go to it, also before its terminal is listed. */
  picked?: string;
  /** `note`: what the person should know, such as when a held message arrives. */
  onClose: (added: boolean, note?: string) => void;
  /** With the cards as the person left them, so they can come back once the agent is added. */
  onAddAgent: (drafts: Draft[]) => void;
}) {
  const filled = !!drafts?.some((d) => d.finding !== undefined);
  const [items, setItems] = useState<Draft[]>(() => (drafts?.length ? drafts : [{ title: "", notes: "" }]));
  const several = items.length > 1;
  const [map, setMap] = useState<TeamMap | null>(null);
  const panes = map?.panes ?? null;
  const [waiting, setWaiting] = useState<ReviewWaiting[]>([]);
  const [unread, setUnread] = useState(false);
  useQueuedPoll(async (live) => {
    try {
      const got = await teamMap(team);
      if (live()) setMap(got);
      const changes = await reviewWaiting();
      if (live()) setWaiting(changes ?? []);
    } catch {
      if (live()) setUnread(true); // the panel still adds tasks; adding says what is wrong
    }
  }, 3000, [team]);
  const running = (panes ?? []).filter((p) => p.state !== "exited");
  const pane = (role: string) => running.find((p) => p.role === role);

  // Until the person picks: the agent that suits them all, while it runs and can edit.
  const [picked, setPicked] = useState<string | null>(joining ?? null);
  const fixer = items[0].fixer;
  const suited = fixer && items.every((i) => i.fixer === fixer) && pane(fixer) && pane(fixer)!.edits !== false ? fixer : "";
  const coming = joining && !pane(joining) ? joining : null; // it starts, or has just been added
  const role = picked === null ? suited : (panes && !pane(picked) && picked !== coming) || (filled && pane(picked)?.edits === false) ? "" : picked;

  // The notes of one task, or the line added to each of several. It asks whoever confirmed them all for a check, unless
  // that agent gets the work or can't be asked; once the person types, the words are theirs.
  const [edited, setEdited] = useState<string | null>(null);
  const checker = items[0].confirmedBy;
  const ask = checker && items.every((i) => i.confirmedBy === checker) && (!panes || pane(checker)) ? askCheck(checker, role) : "";
  const field = edited ?? [several ? "" : items[0].notes, ask].filter(Boolean).join(" ");
  const noteOf = (i: Draft) => (several ? [i.notes, field.trim()].filter(Boolean).join(" ") : field.trim());
  const longest = Math.max(...items.map((i) => [...noteOf(i)].length)); // by character, as the brain counts

  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const adding = useRef(false); // a second Enter before React re-renders must not add a second card
  const added = useRef(false);
  const held = useRef(new Set<string>());
  const gone = useRef(false); // closed: what still waits to be added stays off the Board
  useEffect(() => {
    gone.current = false;
    return () => { gone.current = true; };
  }, []);
  const close = () => onClose(added.current, [...held.current].join(" ") || undefined);
  const ready = !pending && items.every((i) => i.title.trim()) && longest <= MAX_NOTE
    && !(filled && !panes && !unread); // who gets it is not known yet

  const first = useRef<HTMLInputElement>(null), who = useRef<HTMLDivElement>(null);
  // The panel starts on its primary key (disabled until there is a title): the title field is where typing begins, and
  // "Give it to" is what a task filled in from a finding was opened for.
  useEffect(() => {
    const t = setTimeout(() => (filled ? who.current?.querySelector("button") : first.current)?.focus(), 0);
    return () => clearTimeout(t);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const add = async (e: React.FormEvent) => {
    e.preventDefault();
    if (adding.current || !ready) return;
    adding.current = true;
    setPending(true);
    setError("");
    setPicked(role); // a retry gives what is left to the same agent
    const left: Draft[] = [];
    const why = new Set<string>();
    for (const item of items) {
      if (gone.current) break;
      try {
        const got = await boardAdd(team, item.title.trim(), role || null, noteOf(item) || undefined, item.finding);
        added.current = true;
        const note = !role ? "" : got.told === "no_brief" ? `${role} never got its brief, so it wasn’t told. Restart it first.`
          : got.told !== "not_running" ? heldLine(role, got.told)
          : `${role} isn’t running, so it wasn’t told${several ? "." : " about the new task."}`;
        if (note) held.current.add(note);
      } catch (err) {
        left.push(item);
        why.add(words(err));
      }
    }
    adding.current = false;
    if (gone.current) return;
    setPending(false);
    if (!left.length) return close();
    // one left of several: its notes field takes the words the shared line had
    if (several && left.length === 1 && edited !== null) setEdited(noteOf(left[0]));
    setItems(left);
    setError([...why].join(" "));
  };

  const setTitle = (at: number, title: string) => setItems((all) => all.map((x, i) => (i === at ? { ...x, title } : x)));
  /** Where a title's overflow goes: that task's own notes. */
  const spill = (at: number) => (f: (n: string) => string) =>
    several ? setItems((all) => all.map((x, i) => (i === at ? { ...x, notes: f(x.notes) } : x))) : setEdited(f(field));
  const planner = running.find((p) => p.kind === "planner" || /plan/i.test(p.role))?.role;
  const goes = several ? "The cards go in To do." : "The card goes in To do.";
  const rest = role ? toldLine(role, pane(role)).slice(role.length) : "";
  const shared = <textarea {...PLAIN_TEXT} rows={2} value={field}
    onChange={(e) => setEdited(e.target.value)} />;

  return (
    <SidePanel title={several ? `${items.length} new tasks` : "New task"} onClose={close}
      subtitle={<>{several ? `${items.length} cards` : "A card"} on <code>{team}</code>’s board.</>}
      footer={<>
        <TextAction onClick={close}>Cancel</TextAction>
        <Key kind="primary" type="submit" form="new-task" disabled={!ready}>
          {pending ? "Adding…" : several ? `Add ${items.length} tasks` : "Add task"}
        </Key>
      </>}>
      <form id="new-task" className="new-task" onSubmit={add}>
        {filled && <p className="new-task-text">{several ? "Filled in from the findings. Change them if you need to."
          : "Filled in from the finding. Change it if you need to."}</p>}
        {several ? (
          <div className="board-field">
            <span>What needs doing</span>
            {items.map((item, i) => (
              <TitleField bare key={item.finding} ref={i === 0 ? first : undefined} title={item.title} setTitle={(t) => setTitle(i, t)} setNote={spill(i)} />
            ))}
          </div>
        ) : <TitleField key={items[0].finding ?? "new"} ref={first} title={items[0].title} setTitle={(t) => setTitle(0, t)} setNote={spill(0)} />}
        <div ref={who} className="board-field">
          <span>{several ? "Give them to" : "Give it to"}</span>
          <GiveTo label={several ? "Give them to" : "Give it to"} roles={[...running.map((p) => p.role), ...(coming ? [coming] : [])]} role={role} onChange={setPicked}
            reads={running.filter((p) => p.edits === false).map((p) => p.role)} finding={filled}
            states={map ? agentStates(team, running, helpedRoles(map), waiting) : {}} />
          {running.length > 0 && !coming && running.every((p) => p.edits === false) && (
            <div className="new-task-no-editor">
              <span>No agent in this team can edit files.</span>
              {/* edited notes keep what they say: the check is not asked for a second time when they come back */}
              <Key size="sm" onClick={() => onAddAgent(edited === null ? items : items.map((i) => ({ ...i, notes: noteOf(i), confirmedBy: null })))}>+ Add agent</Key>
            </div>
          )}
        </div>
        {several ? <>
          <div className="board-field">
            <span>Notes</span>
            <p className="new-task-text">Each card gets its finding’s place, priority, explanation and confirmation. You can edit each card on the Board.</p>
          </div>
          <div className="board-field">
            <label className="board-field"><span>{items.length === 2 ? "Add to both notes" : "Add to every note"} <em>Optional</em></span>{shared}</label>
            <NoteCount length={longest} />
          </div>
        </> : (
          <div className="board-field">
            <label className="board-field">
              <span>Notes <em>Optional</em></span>
              <textarea {...PLAIN_TEXT} rows={filled ? 6 : 3} value={field} placeholder={filled ? undefined : "Links, files to read, what done looks like"}
                onChange={(e) => setEdited(e.target.value)} />
            </label>
            <NoteCount length={longest} />
          </div>
        )}
        {error && <p className="error" role="alert">{error}</p>}
        <p className="new-task-says">{role
          ? <>{goes}{rest && <> <code>{role}</code>{several ? rest.replace("moves the card", "moves each card") : rest}</>}</>
          : several ? goes
          : planner ? <>{goes} <code>{planner}</code>, or you, can give it to an agent later.</>
          : `${goes} You can give it to an agent later.`}</p>
      </form>
    </SidePanel>
  );
}
