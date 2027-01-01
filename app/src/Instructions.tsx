import { useEffect, useRef, useState, type ReactNode } from "react";
import { rulesLines, type AgentLines, type Lines, type RoleDraft } from "./bridge";
import { errorText, upperFirst } from "./format";
import { fill, ownLines, setLine, tidy, unfill } from "./agentLines";
import { kindName } from "./kinds";
import { levelOf } from "./PermissionsEditor";
import { DropdownLabel, IconButton, Key, MenuButton, MenuItem, PLAIN_TEXT, SidePanel, TextAction, Tooltip, withCode } from "./ui";
import "./Instructions.css";

type Asked = { lines?: Record<string, AgentLines>; error?: string };
/** The lines Assieme writes for the agents of `of`, by name; asked again when the question changes, and not while it is null. */
export function useRulesLines(of: Parameters<typeof rulesLines>[0] | null): Asked {
  const asked = of && JSON.stringify(of);
  const [got, setGot] = useState<Asked>({});
  useEffect(() => {
    if (!asked) return;
    let gone = false;
    Promise.resolve(rulesLines(JSON.parse(asked))).then((lines) => !gone && setGot({ lines: lines ?? {} }), (e) => !gone && setGot({ error: errorText(e) }));
    return () => { gone = true; };
  }, [asked]);
  return got;
}
/** Of the person's own lines, only what the lines of the other agents follow: whom a report names, and whether the merge is told in
 *  their words. */
const route = ({ changed = {} }: Lines) => {
  const report = changed["report-line"], kept: Record<string, string> = {};
  if (report !== undefined) kept["report-line"] = (report.match(/\{reviewer\}|`[^`]+`/g) ?? []).join(" ");
  if (changed.merge !== undefined) kept.merge = "";
  return Object.keys(kept).length ? { changed: kept, added: [] } : undefined;
};
/** The agents of a form for `useRulesLines`, without the text the person types: it changes at every key. */
export const forLines = (roles: RoleDraft[]) => roles.map((r) => ({ ...r, brief: "", lines: route(r.lines ?? {}) }));

/** "Safe builder on Claude Code", "Planner with Full control on Codex": whom Assieme wrote the lines for. */
export function writtenFor(r: RoleDraft) {
  const level = levelOf(r), kind = r.kind ?? "agent";
  const who = level === "full" ? `${upperFirst(kind)} with Full control` : `${{ "read-only": "Read-only", safe: "Safe", trusted: "Trusted" }[level]} ${kind}`;
  return `${who} on ${kindName(r.agent)}`;
}

/** A field that grows with what is typed. */
function Field({ label, text, many, onChange, onDone }: {
  label: string; text: string; /** More than one paragraph: Return starts a new one. */ many?: boolean; onChange: (text: string) => void; onDone: () => void;
}) {
  return (
    <div className="instr-field" data-text={text}>
      <textarea {...PLAIN_TEXT} aria-label={label} autoFocus rows={1} value={text} onChange={(e) => onChange(e.target.value)}
        onFocus={(e) => e.target.setSelectionRange(text.length, text.length)}
        onKeyDown={(e) => {
          if (e.key !== "Escape" && (e.key !== "Enter" || e.shiftKey || many)) return;
          e.preventDefault();
          e.stopPropagation(); // Escape leaves the line, not the panel
          onDone();
        }} />
    </div>
  );
}

const SHOW = "Show the exact words";
const STAYS = "Stays as you wrote it at every permission level";

/** One line on how it works: closed, a row with its title that opens to its exact words. */
function Line({ id, title, state, open, onToggle, children }: {
  id: string; title: string; state: "Changed" | "Added" | "Deleted" | null; open: boolean; onToggle: () => void; children: ReactNode;
}) {
  // on the title the hover says what a press does; elsewhere on a line of the person's own, and on focus, that it stays
  const [onTitle, setOnTitle] = useState(false);
  return (
    <div data-row={id} className={`instr-line${state === "Deleted" ? " deleted" : ""}`}
      onKeyDown={(e) => { if (open && e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onToggle(); } }}>
      <Tooltip text={state && !onTitle ? STAYS : SHOW}>
        <button type="button" data-back className={`instr-row${state ? " own" : ""}`} aria-expanded={open} onClick={onToggle} onBlur={() => setOnTitle(false)}>
          <span className="title" onPointerEnter={() => setOnTitle(true)}>{withCode(title)}</span>
          {state && <>{" "}<span className="state" onPointerEnter={() => setOnTitle(false)}>{state}</span></>}
          <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round"
            strokeLinejoin="round" aria-hidden="true"><path d={open ? "M3 4.5 6 7.5l3-3" : "M4.5 3 7.5 6l-3 3"} /></svg>
        </button>
      </Tooltip>
      {open && <div className="instr-open">{children}</div>}
    </div>
  );
}

export type AlsoUse = { label: string; detail?: string; mono?: boolean; /** They have these lines already. */ same: boolean; onUse: () => void };

/** Instructions for an agent or a role (Paper "Instructions"): its part of the task, then each line on how it works. Every change
 *  applies as it is made, so each way of closing keeps it. */
export default function Instructions({ title, subtitle, icon, who, brief, onBrief, lines, onLines, asked, name, links, also = [], onClose }: {
  title: ReactNode; icon?: ReactNode;
  /** `writtenFor`. */
  who: string;
  /** Under the title in place of `who`. */
  subtitle?: string;
  /** Its part of the task; left out for a role. */
  brief?: string; onBrief?: (brief: string) => void;
  lines: Lines | null | undefined; onLines: (lines: Lines) => void;
  asked: Asked;
  /** The agent whose lines in `asked` these are. */
  name: string;
  /** At the left of the footer. */
  links?: ReactNode;
  /** Who else these lines can go to. */
  also?: AlsoUse[]; onClose: () => void;
}) {
  const [on, setOn] = useState<string | null>(null); // the row that is open: "brief", a line's id or "+0"
  const [showOld, setShowOld] = useState(false); // the open line was deleted when it opened: its old words, not a field
  const [firstBrief] = useState(brief);
  const box = useRef<HTMLDivElement>(null);
  const left = useRef<string | null>(null); // the row that just closed: focus goes back to it
  useEffect(() => {
    if (left.current) box.current?.querySelector<HTMLElement>(`[data-row="${left.current}"] [data-back]`)?.focus();
    left.current = null;
  });
  const of = asked.lines?.[name];
  const mine: Required<Lines> = { changed: lines?.changed ?? {}, added: lines?.added ?? [] };
  const clean = () => { const to = tidy(mine, of); if (JSON.stringify(to) !== JSON.stringify(mine)) onLines(to); };
  const shut = () => { left.current = on; setOn(null); };
  /** Another row, or none: an added line left empty goes, and those below it move up. */
  const choose = (row: string | null) => {
    clean();
    if (row === null) return shut();
    const at = row.startsWith("+") ? Number(row.slice(1)) : -1;
    setOn(at < 0 ? row : `+${mine.added.slice(0, at).filter((t) => t.trim()).length}`);
  };
  const toggle = (row: string) => {
    if (on === row) return choose(null);
    setShowOld(mine.changed[row]?.trim() === "");
    choose(row);
  };
  const close = () => {
    clean();
    if (brief !== undefined && !brief.trim() && firstBrief?.trim()) onBrief?.(firstBrief);
    onClose();
  };
  const add = () => {
    const added = mine.added.filter((t) => t.trim());
    onLines({ ...mine, added: [...added, ""] });
    setOn(`+${added.length}`);
  };
  const setAdded = (i: number, text: string | null) =>
    onLines({ ...mine, added: text === null ? mine.added.filter((_, j) => j !== i) : mine.added.map((t, j) => (j === i ? unfill(text, of!.words) : t)) });
  const put = (id: string, text: string) => onLines(setLine(mine, id, text, of!));
  const bin = (onClick: () => void) => <IconButton icon="remove" aria-label="Delete" onClick={onClick} />;
  const give = also.length > 0 && (!!ownLines(lines) || also.some((a) => !a.same));

  return (
    <SidePanel title={title} subtitle={subtitle ?? who} icon={icon} onClose={close}
      footer={<>
        <span className="instr-links">
          {give && (
            <span className="ui-dropdown inline">
              <MenuButton className="ui-dropdown-field" width={312} label={<DropdownLabel>Also use for</DropdownLabel>}>
                {also.map((a) => <MenuItem key={a.label} checked={a.same} keepOpen mono={a.mono} detail={a.detail} onSelect={a.same ? undefined : a.onUse}>{a.label}</MenuItem>)}
              </MenuButton>
            </span>
          )}
          {links}
        </span>
        <Key kind="primary" onClick={close}>Done</Key>
      </>}>
      <div className="instr" ref={box}>
        {brief !== undefined && (
          <div className="instr-part" data-row="brief">
            <div className="instr-head">
              <span className="instr-label">Its part of the task</span>
              <IconButton icon="edit" aria-label="Edit its part of the task" onClick={() => choose("brief")} />
            </div>
            {on === "brief" ? <Field label="Its part of the task" text={brief} many onChange={(t) => onBrief?.(t)} onDone={() => choose(null)} />
              : <button type="button" data-back className="instr-brief" onClick={() => choose("brief")}>{withCode(brief)}</button>}
            {!brief.trim() && <span className="row-error" role="alert">Every agent needs instructions.</span>}
          </div>
        )}
        <div className="instr-part">
          <div className="instr-head">
            <span className="instr-label">{onBrief ? "How it works" : "How they work"}</span>
            {of && <TextAction size="sm" align="end" onClick={add}>Add a line</TextAction>}
          </div>
          {asked.error ? <p className="row-error" role="alert">{asked.error}</p> : !of ? <p className="instr-soft" role="status">Loading…</p> : (
            <div>
              {of.lines.map(({ id, title, text: own }) => {
                const change = mine.changed[id];
                const text = change === undefined ? own : fill(change, of.words);
                const deleted = !text.trim();
                return (
                  <Line key={id} id={id} title={title ?? (deleted ? own : text)} state={deleted ? "Deleted" : change === undefined ? null : "Changed"}
                    open={on === id} onToggle={() => toggle(id)}>
                    {deleted && showOld ? <p className="instr-old">{withCode(own)}</p>
                      : <Field label="Line" text={text} onChange={(t) => put(id, t)} onDone={() => choose(null)} />}
                    <div className="instr-acts">
                      {change !== undefined && <TextAction size="sm" align="start" onClick={() => { put(id, own); shut(); }}>Put back Assieme’s line</TextAction>}
                      {!deleted && bin(() => { put(id, ""); shut(); })}
                    </div>
                  </Line>
                );
              })}
              {mine.added.map((t, i) => (
                <Line key={`+${i}`} id={`+${i}`} title={fill(t, of.words)} state="Added" open={on === `+${i}`} onToggle={() => toggle(`+${i}`)}>
                  <Field label="Your line" text={fill(t, of.words)} onChange={(x) => setAdded(i, x)} onDone={() => choose(null)} />
                  <div className="instr-acts">{bin(() => { setAdded(i, null); setOn(null); })}</div>
                </Line>
              ))}
            </div>
          )}
        </div>
      </div>
    </SidePanel>
  );
}
