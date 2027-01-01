import { useEffect, useRef, useState } from "react";
import AgentFace from "./AgentFace";
import { briefAnswer, briefGet, briefRemove, briefSave, fieldOf, type TeamBriefData } from "./bridge";
import { guessSeat, useBand } from "./band";
import PictureBand from "./PictureBand";
import { Dropdown, IconButton, Key, MenuItem, SidePanel, TextAction, TextField, Tooltip } from "./ui";
import useChanges from "./useChanges";
import picture from "./assets/sheets/brief.png";
import "./Sheets.css";

/** "today at 14:02", "yesterday", or the date for an older one. */
export function when(ms: number, now = Date.now()) {
  const d = new Date(ms);
  const today = new Date(now);
  if (d.toDateString() === today.toDateString()) return `today at ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}`;
  if (d.toDateString() === new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1).toDateString()) return "yesterday";
  return d.toLocaleDateString([], { day: "numeric", month: "short" });
}

const OTHER = ""; // the menu's "Another answer…": no real answer is empty
const PARTS = [
  { key: "goal", label: "Goal", none: "No goal yet", lines: 3, tip: undefined as string | undefined },
  { key: "rules", label: "Constraints", none: "No constraints yet", lines: 5, tip: "Constraints: for this team, on top of each agent’s own" },
] as const;

/** The brief every agent in the team reads, Paper "Team: team brief". Nothing changes until Save. */
export default function TeamBrief({ team, onClose }: { team: string; onClose: () => void }) {
  const [brief, setBrief] = useState<TeamBriefData | null>(null);
  const [editing, setEditing] = useState<string[]>([]); // "goal", "rules": shown as fields
  const [custom, setCustom] = useState<string[]>([]); // decisions whose answer is being typed
  const [tried, setTried] = useState(false); // Save was pressed with one of those empty
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);
  const band = useBand(team);
  const form = useChanges({ goal: brief?.goal ?? "", rules: brief?.rules ?? "", answers: {} as Record<string, string>, removed: [] as string[] });
  const { goal, rules, answers, removed } = form.value;

  useEffect(() => {
    void briefGet(team).then(setBrief).catch((e) => setError(fieldOf(e).message));
  }, [team]);
  useEffect(() => { // the removed row took the focus with it: Escape must still reach the panel
    if (removed.length && document.activeElement === document.body) document.querySelector<HTMLElement>(".ui-side")?.focus();
  }, [removed.length]);

  const save = async () => {
    if (saving.current) return;
    const empty = custom.some((id) => !removed.includes(id) && !answers[id]?.trim());
    setTried(empty);
    if (empty) return;
    saving.current = true;
    setPending(true);
    setError("");
    try {
      await briefSave(team, goal, rules);
      for (const d of brief?.decisions ?? []) {
        const a = answers[d.id]?.trim();
        if (a && a !== d.a && !removed.includes(d.id)) await briefAnswer(team, d.id, a);
      }
      for (const id of removed) await briefRemove(team, id);
      onClose();
    } catch (e) {
      setError(fieldOf(e).message);
    } finally {
      saving.current = false;
      setPending(false);
    }
  };
  const choose = (id: string, was: string, a: string) => {
    const next = { ...answers, [id]: a };
    if (a === was) delete next[id];
    setCustom(a === OTHER ? [...new Set([...custom, id])] : custom.filter((x) => x !== id));
    form.set({ answers: next });
  };
  const decisions = (brief?.decisions ?? []).filter((d) => !removed.includes(d.id));

  return (
    <SidePanel title="Team brief" subtitle="Every agent reads it at the start and before it asks you." changed={form.changed} onClose={onClose}
      picture={{ src: picture, height: 168, children: <PictureBand at="brief" people={Object.values(band).map((m) => m.musician)} /> }}
      footer={form.changed ? <>
        {error && <span className="sp-error" role="alert">{error}</span>}
        <TextAction size="sm" onClick={onClose}>Cancel</TextAction>
        <Key kind="primary" disabled={pending} onClick={save}>{pending ? "Saving…" : "Save"}</Key>
      </> : undefined}>
      {!brief ? error && <p className="sp-error" role="alert">{error}</p> : <>
        <div className="sp-brief">
          {PARTS.map((p) => {
            const value = p.key === "goal" ? goal : rules;
            const open = editing.includes(p.key);
            const label = <label htmlFor={`brief-${p.key}`} tabIndex={p.tip ? 0 : undefined}>{p.label}</label>;
            return (
              <div key={p.key} className={`sp-brief-part ${p.key}`}>
                <div>
                  {p.tip ? <Tooltip text={p.tip}>{label}</Tooltip> : label}
                  {!open && <IconButton icon="edit" aria-label={`Edit the ${p.label.toLowerCase()}`} onClick={() => setEditing([...editing, p.key])} />}
                </div>
                {open ? <TextField id={`brief-${p.key}`} autoFocus lines={p.lines} value={value} onChange={(v) => form.set({ [p.key]: v })} />
                  : <p className={value ? undefined : "none"}>{value || p.none}</p>}
              </div>
            );
          })}
        </div>
        <div className="sp-decisions">
          <Tooltip text="Decisions: your answers, so no agent asks twice"><h3 tabIndex={0}>Decisions you made</h3></Tooltip>
          {decisions.map((d) => {
            const now = answers[d.id]?.trim() || d.a;
            const listed = [...new Set([...(d.options?.includes(d.a) ? [] : [d.a]), ...(d.options ?? []), now])];
            return (
              <div key={d.id} className="sp-decision">
                <AgentFace instrument={band[d.role]?.musician ?? guessSeat(d.role).musician} />
                <div>
                  <span className="sp-small"><code>{d.role}</code> {d.by === "agent" ? "noted" : "asked"} {when(d.ms)}</span>
                  <p>{d.q}</p>
                  <Dropdown label={`Answer: ${d.q}`} value={now} onChange={(a) => choose(d.id, d.a, a)}
                    options={[...listed.map((o) => ({ value: o, label: o })), { value: OTHER, label: "Another answer…" }]}
                    more={<MenuItem onSelect={() => form.set({ removed: [...removed, d.id] })}>Remove this decision</MenuItem>} />
                  {custom.includes(d.id) && <TextField autoFocus label="Your answer" value={answers[d.id] ?? ""}
                    onChange={(a) => form.set({ answers: { ...answers, [d.id]: a } })} error={tried && !answers[d.id]?.trim() ? "Enter an answer." : null} />}
                </div>
              </div>
            );
          })}
          {!decisions.length && <p>When an agent asks you a question, your answer is saved here, so no agent asks it again.</p>}
        </div>
      </>}
    </SidePanel>
  );
}
