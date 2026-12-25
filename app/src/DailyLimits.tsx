import { useEffect, useRef, useState, type ReactNode } from "react";
import { budgetSet, budgetWarnAt, fieldOf, teamMap, type AgentKind, type Budget, type Limit } from "./bridge";
import { guessSeat, useBand } from "./band";
import { kindName } from "./kinds";
import Musician from "./Musician";
import { Key, Segmented, SidePanel, TextAction, TextField } from "./ui";
import "./Sheets.css";
import { tokens } from "./format";

const ALL = "*";
const shown = (n: number | null) => (n ? String(n / 1e6) : "");
const millions = (text: string) => Number(text.replace(",", "."));

/** The early warning line (Paper "At 80% of a limit"): shown under Team overview's token bar once the team reaches its
 *  "Tell me at" share of the day's limit; null before that or when either number is off. */
export function earlyWarning(team: string, used: number, limit: number | null, warnAt: number | null | undefined) {
  if (!limit || !warnAt || used < (limit * warnAt) / 100) return null;
  return `${team} has used ${tokens(used)} of its ${tokens(limit)} tokens today.`;
}

const PLAN: Partial<Record<string, string>> = { claude: "Claude plan", codex: "Codex plan" };
const SAME_DAY = (a: Date, b: Date) => a.toDateString() === b.toDateString();

/** When a plan's limit starts again: "18:00" today, the weekday within the next week, else the date. */
export function resetsAt(seconds: number, now = Date.now()) {
  const at = new Date(seconds * 1000);
  if (SAME_DAY(at, new Date(now))) return at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
  if (at.getTime() - now < 6 * 864e5) return at.toLocaleDateString([], { weekday: "long" });
  return at.toLocaleDateString([], { day: "numeric", month: "short" });
}
const planUse = (l: Limit) => `${Math.round(l.used!)}% used${l.resets_at ? ` · resets ${resetsAt(l.resets_at)}` : ""}`;

/** Why a limit someone typed cannot be saved, in Paper's words; null when it can be. `most`: the team's limit in millions. */
export function limitError(text: string, most: number | null): string | null {
  if (!text.trim()) return null;
  const m = millions(text);
  if (!Number.isFinite(m)) return "Enter a number, for example 3.";
  if (m <= 0) return "Enter a number above 0, or leave it empty for no limit.";
  if (most !== null && m > most) return `Above the team’s ${most}M limit. Enter ${most} or less.`;
  return null;
}
const warnError = (text: string) => {
  if (!text.trim()) return null;
  const m = millions(text);
  return m >= 1 && m <= 100 ? null : "Enter a number from 1 to 100, or leave it empty for no early warning.";
};

/** Daily limits for one team and its agents, in millions of tokens. Paper "Team: daily limits sheet" and its states. Save is
 *  unavailable until every field is valid; Return in a field then moves to the first one that is not. */
export default function DailyLimits({ team, budget, onClose }: { team: string; budget: Budget; onClose: () => void }) {
  const [typed, setTyped] = useState<Record<string, string>>(() =>
    Object.fromEntries([[ALL, shown(budget.limit)], ...budget.agents.map((a) => [a.role, shown(a.limit)])]));
  const [warn, setWarn] = useState(budget.warn_at ? String(budget.warn_at) : "");
  const [mode, setMode] = useState(budget.at_limit);
  const [plans, setPlans] = useState<[string, Limit][]>([]);
  const [uncounted, setUncounted] = useState<string[]>([]); // agents on the older Cursor CLI, which stores no token counts
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);
  const form = JSON.stringify([typed, warn, mode]);
  const [opened] = useState(form);
  const body = useRef<HTMLDivElement>(null);
  const band = useBand(team);

  useEffect(() => {
    void teamMap(team).then((m) => {
      setPlans(Object.entries(m.limits ?? {}).filter(([, l]) => l.used !== null));
      setUncounted((m.panes ?? []).filter((p) => p.uncounted).map((p) => p.role));
    }).catch(() => {}); // both are extra: without them the limits can still be set
  }, [team]);

  const set = (key: string, value: string) => setTyped((t) => ({ ...t, [key]: value }));
  const teamError = limitError(typed[ALL], null);
  const most = typed[ALL].trim() && !teamError ? millions(typed[ALL]) : null;
  const errors: Record<string, string | null> = { [ALL]: teamError, ...Object.fromEntries(budget.agents.map((a) => [a.role, limitError(typed[a.role] ?? "", most)])) };
  const warnProblem = warnError(warn);
  const invalid = !!warnProblem || Object.values(errors).some(Boolean);
  const focusFirstError = () => body.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();

  const save = async () => {
    if (saving.current) return;
    if (invalid) return focusFirstError();
    const limits: Record<string, number> = {};
    for (const [key, text] of Object.entries(typed)) if (text.trim()) limits[key] = Math.round(millions(text) * 1e6);
    const percent = warn.trim() ? millions(warn) : null;
    saving.current = true;
    setPending(true);
    setError("");
    try {
      await budgetSet(team, limits, mode);
      if (percent !== (budget.warn_at ?? null)) {
        try {
          await budgetWarnAt(team, percent);
        } catch (e) {
          setError(`The limits were saved. “Tell me at” was not: ${fieldOf(e).message}`);
          return;
        }
      }
      onClose();
    } catch (e) {
      setError(fieldOf(e).message);
    } finally {
      saving.current = false;
      setPending(false);
    }
  };

  const teamLimit = most !== null ? most * 1e6 : null;
  const share = teamLimit ? Math.min(100, Math.round((budget.used / teamLimit) * 100)) : 0;
  /** The line under a row whose new limit is already below today's use; Save stays available. */
  const below = (used: number, text: string, label: ReactNode) => {
    const m = millions(text);
    if (!text.trim() || !(m > 0) || m * 1e6 >= used) return null;
    return <p className="sp-warn">{label}{" "}has used {tokens(used)} today, so {mode === "pause" ? "it would pause" : "you would be told"} as soon as you save.</p>;
  };
  const sum = budget.agents.reduce((n, a) => n + (typed[a.role]?.trim() && !errors[a.role] ? millions(typed[a.role]) * 1e6 : 0), 0);
  const reached = plans.filter(([, l]) => l.reached || l.used! >= 100);

  return (
    <SidePanel title="Daily limits" changed={form !== opened} onClose={onClose}
      subtitle={<>How many tokens <code>{team}</code> may use in a day, counted from each agent’s own log up to two minutes behind. The count starts again at midnight.</>}
      footer={<>
        {error && <span className="sp-error" role="alert">{error}</span>}
        <TextAction size="sm" onClick={onClose}>Cancel</TextAction>
        <Key kind="primary" disabled={pending || invalid} onClick={save}>{pending ? "Saving…" : "Save"}</Key>
      </>}>
      <div ref={body} className="sp-body" style={{ flex: 1 }}
        onKeyDown={(e) => { if (e.key === "Enter" && (e.target as HTMLElement).tagName === "INPUT") { e.preventDefault(); void save(); } }}>
        <div className="sp-field">
          <span className="sp-mute">The whole team</span>
          <div className="sp-whole sp-gridded">
            <TextField aria-label="The whole team, in millions of tokens a day" inputMode="decimal" value={typed[ALL]} placeholder="No limit" error={errors[ALL]}
              onChange={(v) => set(ALL, v)} />
            <span className="unit">M tokens a day</span>
          </div>
          {below(budget.used, typed[ALL], <code>{team}</code>)}
          <div className="sp-line">
            {teamLimit ? <div className="sp-bar"><i style={{ width: `${share}%` }} /></div> : <span className="sp-grow" />}
            <span>{teamLimit ? `${tokens(budget.used)} of ${tokens(teamLimit)} tokens today` : `${tokens(budget.used)} tokens today`}</span>
          </div>
          {plans.length > 0 && (
            <div>{plans.map(([kind, l]) => (
              <div className="sp-plan" key={kind}><span>{PLAN[kind] ?? `${kindName(kind as AgentKind)} plan`}</span><span>{planUse(l)}</span></div>
            ))}</div>
          )}
          <div className="sp-warnat sp-gridded">
            <label htmlFor="warn-at">Tell me at</label>
            <TextField id="warn-at" inputMode="decimal" value={warn} placeholder="Off" error={warnProblem} onChange={setWarn} />
            <span className="unit">% of any limit, including plans</span>
          </div>
        </div>
        <div>
          <div className="sp-head" style={{ borderBottom: 0, paddingBottom: "var(--spacing-1_5)" }}>
            <span>One agent, in M tokens a day</span>
            <span>Leave empty for no limit of its own</span>
          </div>
          {budget.agents.map((a) => {
            const seat = band[a.role] ?? guessSeat(a.role);
            return (
              <div key={a.role}>
                <div className="sp-limit sp-gridded">
                  <span className="face"><Musician instrument={seat.musician} state="idle" role={a.role} noDot /></span>
                  <span className="who">{a.role}</span>
                  <span className="used">{uncounted.includes(a.role) ? "" : `${tokens(a.used)} today`}</span>
                  <TextField aria-label={`${a.role}, in millions of tokens a day`} inputMode="decimal" value={typed[a.role] ?? ""} placeholder="No limit"
                    error={errors[a.role]} onChange={(v) => set(a.role, v)} />
                </div>
                {uncounted.includes(a.role) ? <p className="sp-warn">Not counted: the older Cursor CLI doesn’t record its tokens</p>
                  : below(a.used, typed[a.role] ?? "", <code>{a.role}</code>)}
              </div>
            );
          })}
        </div>
        {teamLimit !== null && sum > teamLimit && (
          <p className="sp-line-note">Agent limits add up to {tokens(sum)} a day, above the team’s {tokens(teamLimit)}. The team limit is reached first and {mode === "pause" ? "pauses every agent" : "tells you"}.</p>
        )}
        {reached.map(([kind, l]) => (
          <p className="sp-line-note" key={kind}>{PLAN[kind] ?? `${kindName(kind as AgentKind)} plan`} {planUse(l)}. {kindName(kind as AgentKind)} agents stop until then, whatever the limits above say.</p>
        ))}
        <div className="sp-bottom">
          <div className="sp-head" style={{ borderBottom: 0, padding: 0 }}>
            <span>When a limit is reached</span>
            {mode === "pause" && <span>The team limit pauses every agent</span>}
          </div>
          <Segmented label="When a limit is reached" value={mode} onChange={setMode}
            options={[{ value: "pause", label: "Pause and ask me" }, { value: "tell", label: "Keep going and tell me" }]} />
        </div>
      </div>
    </SidePanel>
  );
}
