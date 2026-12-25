import { useState } from "react";
import type { Practices } from "./bridge";
import { ruleCount, type Choice } from "./Practices";
import { SetupPage } from "./TaskStep";
import { Key, Toggle } from "./ui";

/** How many rules the team gets with these switches: a rule counts while it and its group are on. */
export const rulesOn = (practices: Practices, value: Choice) =>
  practices.groups.filter((g) => value[g.id] !== false).reduce((n, g) => n + g.rules.filter((r) => value[r.id] !== false).length, 0);

/** The rules a person can turn off: every rule in a group. */
export const changeable = (practices: Practices) => practices.groups.reduce((n, g) => n + g.rules.length, 0);

/** Team rules (Paper 5f), opened from Team and start: the rules that can change, in groups, one group open at a
 *  time, and the rules that are always on. Changes apply to this team; Done and Back to team keep them, Discard
 *  rule changes (or Escape) puts back what was there. */
export default function TeamRules({ practices, value, onChange, onDone }: {
  practices: Practices; value: Choice; onChange: (v: Choice) => void;
  /** `kept` false: Discard rule changes, after the switches went back to what they were. */
  onDone: (kept: boolean) => void;
}) {
  const [open, setOpen] = useState<string | null>(practices.groups[0]?.id ?? null);
  const [was] = useState(value);
  const set = (key: string, on: boolean) => onChange({ ...value, [key]: on });
  const total = changeable(practices);
  return (
    <SetupPage className="rules-page" backLabel="‹ Back to team" onBack={() => onDone(true)}
      cancelLabel="Discard rule changes" onCancel={() => { onChange(was); onDone(false); }}
      footer={<><span /><Key kind="primary" onClick={() => onDone(true)}>Done</Key></>}>
      <div className="setup-body">
        <div className="setup-head wide">
          <h1>Team rules</h1>
          <p>{`The ${total} rules you can change, in ${practices.groups.length === 5 ? "five" : practices.groups.length} groups. ${practices.basics.length} more are always on. Changes here apply to this team only. Defaults for new teams are in Settings › Team rules.`}</p>
        </div>
        <div className="newteam-rules-layout">
          <div className="rules-card">
            {practices.groups.map((g) => (
              <div key={g.id} className={`rules-group${open === g.id ? " open" : ""}`}>
                <div className="rules-head">
                  <span className="rules-text">
                    {open === g.id ? <b>{g.title}</b> : (
                      <button type="button" className="rules-open" aria-expanded={false} onClick={() => setOpen(g.id)}>
                        <b>{g.title}</b>{"  "}<span className="rules-count">{`Show ${ruleCount(g.rules.length)}`}</span>
                      </button>
                    )}
                    <span>{open === g.id ? g.detail : g.summary}</span>
                  </span>
                  <Toggle label={g.title} checked={value[g.id] !== false} onChange={(on) => set(g.id, on)} />
                </div>
                {open === g.id && g.rules.map((r) => (
                  <div key={r.id} className="rules-rule">
                    <span className="rules-text">
                      <b>{r.title}</b>
                      <span>{r.detail}</span>
                      {r.note && <small>{r.note}</small>}
                    </span>
                    <Toggle label={r.title} checked={value[r.id] !== false} disabled={value[g.id] === false} onChange={(on) => set(r.id, on)} />
                  </div>
                ))}
              </div>
            ))}
          </div>
          <div className="rules-always">
            <b>Always on</b>
            <small>Built into how Assieme runs every team. They can’t be turned off.</small>
            <ol>{practices.basics.map((b, i) => <li key={b.title}><span>{`${i + 1}.`}</span><span>{b.title}</span></li>)}</ol>
          </div>
        </div>
      </div>
    </SetupPage>
  );
}
