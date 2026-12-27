import { useEffect, useRef, useState, type ReactNode } from "react";
import { rulesLines, type AgentLines, type Lines, type RoleDraft } from "./bridge";
import { errorText } from "./format";
import { fill, ownLines, sameLines, setLine, tidy, unfill } from "./agentLines";
import { kindName } from "./kinds";
import { leads, levelOf } from "./PermissionsEditor";
import { Key, PLAIN_TEXT, SidePanel, TextAction, withCode } from "./ui";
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

/** "a Safe builder on Claude Code", "a lead with Full control on Codex": whom Assieme wrote the lines for. */
export function writtenFor(r: RoleDraft, roles: Pick<RoleDraft, "name" | "parent">[]) {
  const level = levelOf(r), kind = level === "full" && leads(r.name, roles) ? "lead" : r.kind ?? "agent";
  const who = level === "full" ? `a ${kind} with Full control` : `a ${{ "read-only": "read-only", safe: "Safe", trusted: "Trusted" }[level]} ${kind}`;
  return `${who} on ${kindName(r.agent)}`;
}

/** One text that reads as a row and, once chosen, is a field that grows with what is typed. */
function Text({ label, text, on, many, onChoose, onChange, onDone }: {
  label: string; text: string; on: boolean; /** More than one paragraph: Return starts a new one. */ many?: boolean;
  onChoose: () => void; onChange: (text: string) => void; onDone: () => void;
}) {
  if (!on) return <button type="button" className="instr-text" onClick={onChoose}>{withCode(text)}</button>;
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

/** Instructions for an agent or a role (Paper "Instructions"): its part of the task, then each line on how it works. Every change
 *  applies as it is made, so each way of closing keeps it. */
export default function Instructions({ title, subtitle, icon, who, brief, onBrief, lines, onLines, asked, name, links, onClose }: {
  title: ReactNode; subtitle: string; icon?: ReactNode;
  /** `writtenFor`. */
  who: string;
  /** Its part of the task; left out for a role. */
  brief?: string; onBrief?: (brief: string) => void;
  lines: Lines | null | undefined; onLines: (lines: Lines) => void;
  asked: Asked;
  /** The agent whose lines in `asked` these are. */
  name: string;
  links?: ReactNode; onClose: () => void;
}) {
  const [on, setOn] = useState<string | null>(null); // the row being edited: "brief", a line's id or "+0"
  const [firstBrief] = useState(brief);
  const box = useRef<HTMLDivElement>(null);
  const left = useRef<string | null>(null); // the row whose field just closed: focus goes back to its text
  useEffect(() => {
    if (left.current) box.current?.querySelector<HTMLElement>(`[data-row="${left.current}"] button`)?.focus();
    left.current = null;
  });
  const of = asked.lines?.[name];
  const mine: Required<Lines> = { changed: lines?.changed ?? {}, added: lines?.added ?? [] };
  const clean = () => { const to = tidy(mine, of); if (JSON.stringify(to) !== JSON.stringify(mine)) onLines(to); };
  /** Another row, or none: an added line left empty goes, and those below it move up. */
  const choose = (row: string | null) => {
    clean();
    if (row === null) left.current = on;
    const at = row?.startsWith("+") ? Number(row.slice(1)) : -1;
    setOn(at < 0 ? row : `+${mine.added.slice(0, at).filter((t) => t.trim()).length}`);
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
  const row = (id: string) => ({ on: on === id, onChoose: () => choose(id), onDone: () => choose(null) });
  const put = (id: string, text: string) => onLines(setLine(mine, id, text, of!));

  return (
    <SidePanel title={title} subtitle={subtitle} icon={icon} onClose={close}
      footer={<><span className="instr-links">{links}</span><Key kind="primary" onClick={close}>Done</Key></>}>
      <div className="instr" ref={box}>
        {brief !== undefined && (
          <div className="instr-part" data-row="brief">
            <span className="instr-label">Its part of the task</span>
            <Text label="Its part of the task" text={brief} many {...row("brief")} onChange={(t) => onBrief?.(t)} />
            {!brief.trim() && <span className="row-error" role="alert">Every agent needs instructions.</span>}
          </div>
        )}
        <div className="instr-part">
          <span className="instr-label">{`How it works, written by Assieme for ${who}`}</span>
          {asked.error ? <p className="row-error" role="alert">{asked.error}</p> : !of ? <p className="instr-soft" role="status">Loading…</p> : <>
            <div className="instr-box">
              {of.lines.map(({ id, text: own }) => {
                const change = mine.changed[id];
                const text = change === undefined ? own : fill(change, of.words);
                const deleted = !text.trim(), open = on === id;
                return (
                  <div key={id} data-row={id} className={`instr-line${open ? " on" : ""}${deleted ? " deleted" : ""}`}>
                    {deleted && !open ? <span className="instr-text">{withCode(own)}</span>
                      : <Text label="Line" text={text} {...row(id)} onChange={(t) => put(id, t)} />}
                    {(open || change !== undefined) && (
                      <div className="instr-yours">
                        {change !== undefined && <span>{deleted ? "Deleted by you." : "Changed by you."}</span>}
                        {change !== undefined && <TextAction size="sm" onClick={() => { put(id, own); setOn(null); }}>Put back Assieme’s line</TextAction>}
                        {!deleted && <TextAction size="sm" align={change === undefined ? "start" : undefined} onClick={() => { put(id, ""); setOn(null); }}>Delete</TextAction>}
                      </div>
                    )}
                  </div>
                );
              })}
              {mine.added.map((t, i) => (
                <div key={`+${i}`} data-row={`+${i}`} className={`instr-line added${on === `+${i}` ? " on" : ""}`}>
                  <Text label="Your line" text={fill(t, of.words)} {...row(`+${i}`)} onChange={(x) => setAdded(i, x)} />
                  <div className="instr-yours">
                    <span>Added by you.</span>
                    <TextAction size="sm" align="end" onClick={() => { setAdded(i, null); setOn(null); }}>Delete</TextAction>
                  </div>
                </div>
              ))}
              <div className="instr-line add"><TextAction size="sm" align="start" onClick={add}>Add a line</TextAction></div>
            </div>
            <span className="instr-soft">Assieme’s lines change when you choose another permission level. Lines you changed or added stay as you wrote them.</span>
          </>}
        </div>
      </div>
    </SidePanel>
  );
}

/** A link in the panel's footer that gives these lines to others; once they have them, it says so. Not shown while there are none to give. */
export function GiveLines({ lines, theirs, label, given, onGive }: {
  lines: Lines | null | undefined; theirs: Lines | null | undefined; label: string; given: string; onGive: () => void;
}) {
  if (!sameLines(lines, theirs)) return <TextAction size="sm" align="start" onClick={onGive}>{label}</TextAction>;
  return ownLines(lines) ? <span className="instr-soft" role="status">{given}</span> : null;
}
