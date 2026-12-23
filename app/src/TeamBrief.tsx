import { useEffect, useRef, useState } from "react";
import { briefAnswer, briefGet, briefRemove, briefSave, fieldOf, type TeamBriefData } from "./bridge";
import { EXPLAIN } from "./Explain";
import { Dropdown, Key, SidePanel, TextAction, TextField } from "./ui";
import "./Sheets.css";

/** "today at 14:02", "yesterday", or the date for an older one. */
export function when(ms: number, now = Date.now()) {
  const d = new Date(ms);
  const today = new Date(now);
  if (d.toDateString() === today.toDateString()) return `today at ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}`;
  if (d.toDateString() === new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1).toDateString()) return "yesterday";
  return d.toLocaleDateString([], { day: "numeric", month: "short" });
}

/** The brief every agent in the team reads, Paper "Team: team brief". Nothing changes until Save. */
export default function TeamBrief({ team, onClose }: { team: string; onClose: () => void }) {
  const [brief, setBrief] = useState<TeamBriefData | null>(null);
  const [goal, setGoal] = useState("");
  const [constraints, setConstraints] = useState("");
  const [removed, setRemoved] = useState<string[]>([]);
  const [answers, setAnswers] = useState<Record<string, string>>({}); // changed answers, sent on Save with the rest
  const [rules, setRules] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);

  useEffect(() => {
    void briefGet(team).then((b) => { setBrief(b); setGoal(b.goal); setConstraints(b.rules); }).catch((e) => setError(fieldOf(e).message));
  }, [team]);

  const save = async () => {
    if (saving.current) return;
    saving.current = true;
    setPending(true);
    setError("");
    try {
      await briefSave(team, goal, constraints);
      for (const d of brief?.decisions ?? []) if (!removed.includes(d.id) && answers[d.id] !== undefined && answers[d.id] !== d.a) await briefAnswer(team, d.id, answers[d.id]);
      for (const id of removed) await briefRemove(team, id);
      onClose();
    } catch (e) {
      setError(fieldOf(e).message);
    } finally {
      saving.current = false;
      setPending(false);
    }
  };
  const changed = !!brief && (goal !== brief.goal || constraints !== brief.rules || removed.length > 0
    || brief.decisions.some((d) => (answers[d.id] ?? d.a) !== d.a));
  const decisions = (brief?.decisions ?? []).filter((d) => !removed.includes(d.id));

  return (
    <SidePanel title="Team brief" subtitle="Agents read the team brief when they start and before they ask for a decision." changed={changed} onClose={onClose}
      footer={<>
        {error && <span className="sp-error" role="alert">{error}</span>}
        <TextAction size="sm" onClick={onClose}>Cancel</TextAction>
        <Key kind="primary" disabled={pending || !brief} onClick={save}>{pending ? "Saving…" : "Save"}</Key>
      </>}>
      <div className="sp-field">
        <label htmlFor="brief-goal" className="sp-mute">Goal</label>
        <TextField id="brief-goal" lines={2} value={goal} disabled={!brief} onChange={setGoal} />
      </div>
      <div className="sp-field">
        <label htmlFor="brief-constraints" className="sp-mute">Constraints</label>
        <TextField id="brief-constraints" lines={2} value={constraints} disabled={!brief} onChange={setConstraints} />
        <span className="sp-mute">Constraints for this team only. The <TextAction size="sm" aria-expanded={rules} onClick={() => setRules(!rules)}>
          {brief?.rule_count == null ? "team rules" : `${brief.rule_count} team rules`}</TextAction> apply as well.</span>
        {rules && <span className="sp-hint" role="note">{EXPLAIN["team-rules"]}</span>}
      </div>
      <div>
        <div className="sp-head">
          <span>Decisions</span>
          <span>Your answers are saved here, so no agent asks twice.</span>
        </div>
        {decisions.map((d) => (
          <div key={d.id} className="sp-decision">
            <div>
              <p>{d.q}</p>
              {d.options?.length
                ? <Dropdown size="inline" label={`Answer: ${d.q}`} value={answers[d.id] ?? d.a} onChange={(v) => setAnswers({ ...answers, [d.id]: v })}
                  options={(d.options.includes(d.a) ? d.options : [d.a, ...d.options]).map((o) => ({ value: o, label: o }))} />
                : <b className="answer">{answers[d.id] ?? d.a}</b>}
              <span className="sp-small">Asked by <code>{d.role}</code> {when(d.ms)}</span>
            </div>
            <TextAction size="sm" aria-label={`Remove: ${d.q}`} onClick={() => setRemoved([...removed, d.id])}>Remove</TextAction>
          </div>
        ))}
        {brief && !decisions.length && <p className="sp-mute" style={{ paddingTop: "var(--spacing-3)" }}>None yet.</p>}
      </div>
    </SidePanel>
  );
}
