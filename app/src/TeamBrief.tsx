import { useEffect, useRef, useState } from "react";
import { briefGet, briefRemove, briefSave, fieldOf, getSettings, type TeamBriefData } from "./bridge";
import { PLAIN_TEXT, Key, SidePanel, TextAction } from "./ui";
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
  const [ruleCount, setRuleCount] = useState<number | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);

  useEffect(() => {
    void briefGet(team).then((b) => { setBrief(b); setGoal(b.goal); setConstraints(b.rules); }).catch((e) => setError(fieldOf(e).message));
    void getSettings().then((s) => setRuleCount(Object.values(s.practices).filter(Boolean).length)).catch(() => {});
  }, [team]);

  const save = async () => {
    if (saving.current) return;
    saving.current = true;
    setPending(true);
    setError("");
    try {
      await briefSave(team, goal, constraints);
      for (const id of removed) await briefRemove(team, id);
      onClose();
    } catch (e) {
      setError(fieldOf(e).message);
    } finally {
      saving.current = false;
      setPending(false);
    }
  };
  const decisions = (brief?.decisions ?? []).filter((d) => !removed.includes(d.id));

  return (
    <SidePanel title="Team brief" subtitle="Agents read the team brief when they start and before they ask for a decision." onClose={onClose}
      footer={<>
        {error && <span className="sp-error" role="alert">{error}</span>}
        <TextAction onClick={onClose}>Cancel</TextAction>
        <Key kind="primary" disabled={pending || !brief} onClick={save}>{pending ? "Saving…" : "Save"}</Key>
      </>}>
      <div className="sp-body">
        <label className="sp-grow">
          <span className="sp-mute">Goal</span>
          <textarea {...PLAIN_TEXT} className="sp-input" rows={3} value={goal} disabled={!brief} onChange={(e) => setGoal(e.target.value)} />
        </label>
        <label className="sp-grow">
          <span className="sp-mute">Constraints</span>
          <textarea {...PLAIN_TEXT} className="sp-input" rows={3} value={constraints} disabled={!brief} onChange={(e) => setConstraints(e.target.value)} />
          <span className="sp-small">Constraints for this team only. {ruleCount === null ? "The team rules" : `The ${ruleCount} team rules`} apply as well.</span>
        </label>
        <div className="sp-grow">
          <div className="sp-decisions-head">
            <span className="sp-mute">Decisions</span>
            <span className="sp-mute">Your answers are saved here, so no agent asks twice.</span>
          </div>
          <div>
            {decisions.map((d) => (
              <div key={d.id} className="sp-decision">
                <div>
                  <p>{d.q}</p>
                  <b>{d.a}</b>
                  <span className="sp-small">Asked by <code>{d.role}</code> {when(d.ms)}</span>
                </div>
                <TextAction aria-label={`Remove: ${d.q}`} onClick={() => setRemoved([...removed, d.id])}>Remove</TextAction>
              </div>
            ))}
            {brief && !decisions.length && <p className="sp-mute">None yet.</p>}
          </div>
        </div>
      </div>
    </SidePanel>
  );
}
