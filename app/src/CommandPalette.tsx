// The ⌘K palette (Paper "Main window: command palette, plan limits"): answers, agents and actions, filtered by what is
// typed, moved through with ↑↓, opened with Return, closed with Escape.
import { Fragment, useEffect, useId, useMemo, useRef, useState } from "react";
import type { Row } from "./listModel";
import { PLAIN_TEXT, withCode } from "./ui";
import "./CommandPalette.css";

export type PaletteAgent = { row: Row; key: string | null };
/** `label`: names in backticks. `asks`: the question an answer belongs to, drawn once above its answers. */
export type PaletteAction = { label: string; asks?: string; key?: string; run(): void };
const plain = (s = "") => s.replace(/`/g, "");

export default function CommandPalette({ agents, actions, answers = [], onAgent, onClose }: {
  agents: PaletteAgent[];
  /** Open questions, e.g. "`planner`: 1 Behind a flag"; running one sends that answer. */
  answers?: PaletteAction[];
  actions: PaletteAction[];
  onAgent: (role: string) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const id = useId();

  // Focus returns to where it was once the palette closes.
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    input.current?.focus();
    return () => before?.focus?.();
  }, []);

  const q = query.trim().toLowerCase();
  const found = useMemo(() => {
    const has = (...s: string[]) => !q || s.some((x) => x.toLowerCase().includes(q));
    const a = agents.filter((x) => has(x.row.role, x.row.line)).sort((x, y) => x.row.role.localeCompare(y.row.role));
    return { answers: answers.filter((x) => has(plain(x.label), plain(x.asks))), agents: a, actions: actions.filter((x) => has(plain(x.label))) };
  }, [agents, actions, answers, q]);
  // A typed name means that agent: Return opens it, and never sends the first answer to its question.
  const named = !!q && agents.some((x) => x.row.role.toLowerCase().includes(q));
  const answersAt = named ? found.agents.length : 0;
  const agentsAt = named ? 0 : found.answers.length;
  const runAnswers = found.answers.map((x) => x.run);
  const openAgents = found.agents.map((x) => () => onAgent(x.row.role));
  const all: (() => void)[] = [...(named ? [...openAgents, ...runAnswers] : [...runAnswers, ...openAgents]), ...found.actions.map((x) => x.run)];
  const active = Math.min(at, Math.max(0, all.length - 1));

  useEffect(() => { document.getElementById(`${id}-${active}`)?.scrollIntoView?.({ block: "nearest" }); }, [id, active]);

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      setAt(Math.min(all.length - 1, Math.max(0, active + (e.key === "ArrowDown" ? 1 : -1))));
    } else if (e.key === "Enter" && all[active]) {
      e.preventDefault();
      onClose();
      all[active]();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    }
  };
  const option = (i: number) => ({
    id: `${id}-${i}`, role: "option", "aria-selected": i === active,
    className: i === active ? "palette-row on" : "palette-row",
    onMouseMove: () => setAt(i), onClick: () => { onClose(); all[i](); },
  });

  const answerRows = found.answers.length > 0 && <>
    <div className="palette-label" role="presentation">Answers</div>
    {found.answers.map((x, i) => (
      <Fragment key={x.label}>
        {x.asks && x.asks !== found.answers[i - 1]?.asks && <div className="palette-asks" role="presentation">{withCode(x.asks)}</div>}
        <div {...option(answersAt + i)} aria-description={x.asks && plain(x.asks)}><span className="palette-action">{withCode(x.label)}</span></div>
      </Fragment>
    ))}
  </>;
  const agentRows = found.agents.length > 0 && <>
    <div className="palette-label" role="presentation">Agents</div>
    {found.agents.map((x, i) => (
      <div key={x.row.role} {...option(agentsAt + i)}>
        <span className="palette-name">{x.row.role}</span>
        <span className={x.row.tone === "assieme" ? "palette-line assieme" : "palette-line"}>{withCode(x.row.line)}</span>
        {x.key && <span className="palette-hint">{x.key}</span>}
      </div>
    ))}
  </>;
  return (
    <div className="palette-scrim" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="palette" role="dialog" aria-modal="true" aria-label="Command palette" onKeyDown={onKey}>
        <div className="palette-search">
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
            <circle cx="7" cy="7" r="5" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.6" />
            <path d="M11 11l3.5 3.5" stroke="var(--color-text-soft)" strokeWidth="1.6" strokeLinecap="round" />
          </svg>
          <input ref={input} role="combobox" aria-expanded="true" aria-controls={`${id}-list`} aria-autocomplete="list"
            aria-activedescendant={all.length ? `${id}-${active}` : undefined} aria-label="Search agents and actions"
            placeholder="Search agents and actions" value={query} onChange={(e) => { setQuery(e.target.value); setAt(0); }} {...PLAIN_TEXT} />
          <span className="palette-esc">Esc</span>
        </div>
        <div className="palette-results" role="listbox" id={`${id}-list`} aria-label="Answers, agents and actions">
          {named ? <>{agentRows}{answerRows}</> : <>{answerRows}{agentRows}</>}
          {found.actions.length > 0 && <div className="palette-label" role="presentation">Actions</div>}
          {found.actions.map((x, j) => (
            <div key={x.label} {...option(found.answers.length + found.agents.length + j)}>
              <span className="palette-action">{withCode(x.label)}</span>
              {x.key && <span className="palette-hint">{x.key}</span>}
            </div>
          ))}
          {all.length === 0 && <div className="palette-empty" role="status">No agent or action matches “{query.trim()}”.</div>}
        </div>
        <div className="palette-foot"><span>↑↓ Move</span><span>Return Open</span><span>Esc Close</span></div>
      </div>
    </div>
  );
}
