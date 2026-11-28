import { useEffect, useRef, useState, type ReactNode } from "react";
import { budgetAllowMore, budgetSet, budgetWarnAt, fieldOf, isNotAvailableYet, teamMap, type AgentKind, type Budget, type Limit } from "./bridge";
import { guessSeat, useBand } from "./band";
import { kindName } from "./kinds";
import { tokens } from "./listModel";
import Musician from "./Musician";
import { AnswerKeys, Key, Segmented, SidePanel, TextAction } from "./ui";
import "./Sheets.css";

const ALL = "*";
const shown = (n: number | null) => (n ? String(n / 1e6) : "");
const millions = (text: string) => Number(text.replace(",", "."));
const plain = (e: unknown) => (isNotAvailableYet(e) ? (e as Error).message : fieldOf(e).message);

/** The early warning line (Paper "At 80% of a limit"): shown under Team overview's token bar once the team reaches its
 *  "Tell me at" share of the day's limit; null before that or when either number is off. */
export function earlyWarning(team: string, used: number, limit: number | null, warnAt: number | null | undefined) {
  if (!limit || !warnAt || used < (limit * warnAt) / 100) return null;
  return `${team} has used ${tokens(used)} of its ${tokens(limit)} tokens today.`;
}

/** What the agent panel asks when an agent is paused at its limit (Paper "Paused at its limit"): its two answers.
 *  "Allow 1M more" raises that agent's limit for today; "Keep it paused until midnight" changes nothing. */
export function LimitQuestion({ team, role, limit, onDone }: { team: string; role: string; limit: number; onDone?: () => void }) {
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const busy = useRef(false); // a second press before React re-renders must not add 1M twice
  const answer = async (i: number) => {
    if (busy.current) return;
    setError("");
    if (i === 1) return onDone?.();
    busy.current = true;
    setPending(true);
    try {
      await budgetAllowMore(team, role, 1e6);
      onDone?.();
    } catch (e) {
      setError(plain(e));
    } finally {
      busy.current = false;
      setPending(false);
    }
  };
  return (
    <div className="sp-limit-question">
      <p>“<code>{role}</code> reached its {tokens(limit)} limit for today.”</p>
      <div className="sp-limit-answers"><AnswerKeys disabled={pending} answers={["Allow 1M more", "Keep it paused until midnight"]} onAnswer={(i) => void answer(i)} /></div>
      {error && <p className="sp-error" role="alert">{error}</p>}
    </div>
  );
}

const PLAN: Partial<Record<string, string>> = { claude: "Claude plan", codex: "Codex plan" };

/** Daily limits for one team and its agents, in millions of tokens. Paper "Team: daily limits sheet" and its states. */
export default function DailyLimits({ team, budget, onClose }: { team: string; budget: Budget; onClose: () => void }) {
  const [typed, setTyped] = useState<Record<string, string>>(() =>
    Object.fromEntries([[ALL, shown(budget.limit)], ...budget.agents.map((a) => [a.role, shown(a.limit)])]));
  const [warn, setWarn] = useState(budget.warn_at ? String(budget.warn_at) : "");
  const [mode, setMode] = useState(budget.at_limit);
  const [plans, setPlans] = useState<[string, Limit][]>([]);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);
  const band = useBand(team);

  useEffect(() => {
    void teamMap(team).then((m) => setPlans(Object.entries(m.limits ?? {}).filter(([, l]) => l.used !== null)))
      .catch(() => {}); // the plan lines are extra: without them the sheet is complete
  }, [team]);

  const set = (key: string, value: string) => setTyped((t) => ({ ...t, [key]: value }));
  const save = async () => {
    if (saving.current) return;
    const limits: Record<string, number> = {};
    for (const [key, text] of Object.entries(typed)) {
      if (!text.trim()) continue;
      const m = millions(text);
      if (!Number.isFinite(m) || m <= 0) return setError("A limit is a number above zero, in millions of tokens. Leave it empty for no limit.");
      limits[key] = Math.round(m * 1e6);
    }
    const percent = warn.trim() ? millions(warn) : null;
    if (percent !== null && !(percent >= 1 && percent <= 100)) return setError("“Tell me at” is a share from 1 to 100 percent. Leave it empty for no early warning.");
    saving.current = true;
    setPending(true);
    setError("");
    try {
      await budgetSet(team, limits, mode);
      if (percent !== (budget.warn_at ?? null)) {
        try {
          await budgetWarnAt(team, percent);
        } catch (e) {
          setError(`The limits were saved. “Tell me at” was not: ${plain(e)}`);
          return;
        }
      }
      onClose();
    } catch (e) {
      setError(plain(e));
    } finally {
      saving.current = false;
      setPending(false);
    }
  };

  const teamLimit = typed[ALL].trim() && millions(typed[ALL]) > 0 ? millions(typed[ALL]) * 1e6 : null;
  const share = teamLimit ? Math.min(100, Math.round((budget.used / teamLimit) * 100)) : 0;
  /** The line under a row whose new limit is already below today's use; Save stays available. */
  const below = (used: number, text: string, label: ReactNode) => {
    const m = millions(text);
    if (!text.trim() || !(m > 0) || m * 1e6 >= used) return null;
    return <p className="sp-warn">{label}{" "}has used {tokens(used)} today, so {mode === "pause" ? "it would pause" : "you would be told"} as soon as you save.</p>;
  };

  return (
    <SidePanel title="Daily limits" onClose={onClose}
      subtitle={<>How many tokens <code>{team}</code> may use in a day. The count starts again at midnight.</>}
      footer={<>
        {error && <span className="sp-error" role="alert">{error}</span>}
        <TextAction onClick={onClose}>Cancel</TextAction>
        <Key kind="primary" disabled={pending} onClick={save}>{pending ? "Saving…" : "Save"}</Key>
      </>}>
      <div className="sp-body">
        <div className="sp-grow">
          <span className="sp-mute">The whole team</span>
          <div className="sp-line">
            <input className="sp-input" style={{ width: 96 }} inputMode="decimal" aria-label="The whole team, in millions of tokens a day" value={typed[ALL]}
              placeholder="No limit" onChange={(e) => set(ALL, e.target.value)} />
            <span>million tokens a day</span>
          </div>
          {below(budget.used, typed[ALL], <code>{team}</code>)}
          <div className="sp-line">
            {teamLimit ? <div className="sp-bar"><i style={{ width: `${share}%` }} /></div> : <span className="sp-grow" />}
            <span>{teamLimit ? `${tokens(budget.used)} of ${tokens(teamLimit)} tokens today` : `${tokens(budget.used)} tokens today`}</span>
          </div>
          {plans.length > 0 && (
            <div>{plans.map(([kind, l]) => (
              <div className="sp-plan" key={kind}><span>{PLAN[kind] ?? `${kindName(kind as AgentKind)} plan`}</span><span>{Math.round(l.used!)}% used</span></div>
            ))}</div>
          )}
          <div className="sp-line">
            <label htmlFor="warn-at">Tell me at</label>
            <input id="warn-at" className="sp-input num" style={{ width: 64 }} inputMode="decimal" value={warn} placeholder="Off" onChange={(e) => setWarn(e.target.value)} />
            <span>% of any limit</span>
          </div>
        </div>
        <div className="sp-grow" style={{ gap: 0 }}>
          <div className="sp-decisions-head" style={{ paddingBottom: 6 }}>
            <span className="sp-mute">One agent, in M tokens a day</span>
            <span className="sp-mute">Leave empty for no limit of its own</span>
          </div>
          {budget.agents.map((a) => {
            const seat = band[a.role] ?? guessSeat(a.role);
            return (
              <div key={a.role}>
                <div className="sp-limit">
                  <span className="face"><Musician instrument={seat.musician} state="idle" role={a.role} scale={1} noDot /></span>
                  <span className="who">{a.role}</span>
                  <span className="used">{tokens(a.used)} today</span>
                  <input className="sp-input num" inputMode="decimal" aria-label={`${a.role}, in millions of tokens a day`} value={typed[a.role] ?? ""}
                    placeholder="No limit" onChange={(e) => set(a.role, e.target.value)} />
                </div>
                {below(a.used, typed[a.role] ?? "", <code>{a.role}</code>)}
              </div>
            );
          })}
        </div>
        <div className="sp-grow">
          <span className="sp-mute">When a limit is reached</span>
          <Segmented label="When a limit is reached" value={mode} onChange={setMode}
            options={[{ value: "pause", label: "Pause the agent and ask me" }, { value: "tell", label: "Keep going and tell me" }]} />
          <p className="sp-mute" style={{ paddingTop: 6 }}>Tokens are counted from each agent’s own log, up to two minutes behind.</p>
        </div>
      </div>
    </SidePanel>
  );
}
