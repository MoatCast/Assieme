import { useEffect, useRef, useState } from "react";
import { budgetSet, budgetWarnAt, fieldOf, teamMap, type AgentKind, type Budget, type Limit } from "./bridge";
import { guessSeat, useBand } from "./band";
import { kindName } from "./kinds";
import Musician from "./Musician";
import { Dropdown, Key, MenuItem, SidePanel, TextAction, TextField, Tooltip } from "./ui";
import useChanges from "./useChanges";
import "./Sheets.css";
import { tokens } from "./format";

const ALL = "*";
const WARN = "%"; // which field is open; no agent can have this name
/** The team's daily limits its menu offers, in millions of tokens. */
export const TEAM_LIMITS = [10, 25, 50, 100];
const AGENT_LIMITS = [5, 10, 20];
const WARN_AT = [50, 80, 90];
const PLANS: Partial<Record<string, string>> = { claude: "Claude", codex: "Codex" };
const shown = (n: number | null) => (n ? String(n / 1e6) : "");
const millions = (text: string) => Number(text.replace(",", "."));
const SAME_DAY = (a: Date, b: Date) => a.toDateString() === b.toDateString();

/** When a plan's limit starts again: "18:00" today, the weekday within the next week, else the date. */
export function resetsAt(seconds: number, now = Date.now()) {
  const at = new Date(seconds * 1000);
  if (SAME_DAY(at, new Date(now))) return at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
  if (at.getTime() - now < 6 * 864e5) return at.toLocaleDateString([], { weekday: "long" });
  return at.toLocaleDateString([], { day: "numeric", month: "short" });
}
/** Why a limit someone typed cannot be saved; null when it can be. `most`: the team's limit in millions. */
export function limitError(text: string, most: number | null): string | null {
  const m = millions(text);
  if (!Number.isFinite(m) || m <= 0) return "Enter a number above 0.";
  if (most !== null && m > most) return `The team’s limit is ${most}M. Enter ${most} or less.`;
  return null;
}
const warnError = (text: string) => {
  const m = millions(text);
  return m >= 1 && m <= 100 ? null : "Enter a number from 1 to 100.";
};

/** One limit's menu. A number that is not in it is added in its place; "Other…" opens a field for any number. */
function Choice({ label, list, unit, value, error, tip, onPick, onOther }: {
  label: string; list: number[]; unit: "M" | "%"; value: string; error: string | null; tip?: string;
  onPick: (value: string) => void; onOther: () => void;
}) {
  const n = millions(value);
  const valid = Number.isFinite(n) && n > 0;
  const numbers = valid && !list.includes(n) ? [...list, n].sort((a, b) => a - b) : list;
  return (
    <Dropdown size="inline" align="end" label={label} value={valid ? String(n) : value} error={error} tip={tip} onChange={onPick}
      options={[{ value: "", label: "None" }, ...numbers.map((x) => ({ value: String(x), label: `${x}${unit}` })),
        ...(value && !valid ? [{ value, label: value }] : [])]}
      more={<MenuItem onSelect={onOther}>Other…</MenuItem>} />
  );
}

/** Daily limits for one team and its agents, in millions of tokens. Paper "Team: daily limits sheet" and its states. Save is
 *  unavailable until every field is valid; Return in a field then moves to the first one that is not. */
export default function DailyLimits({ team, budget, onClose }: { team: string; budget: Budget; onClose: () => void }) {
  const form = useChanges({
    limits: Object.fromEntries([[ALL, shown(budget.limit)], ...budget.agents.map((a) => [a.role, shown(a.limit)])]) as Record<string, string>,
    warn: budget.warn_at ? String(budget.warn_at) : "",
    mode: budget.at_limit,
  });
  const { limits, warn, mode } = form.value;
  const [fields, setFields] = useState<Record<string, boolean>>({}); // which "Other…" fields are open
  const [plans, setPlans] = useState<[string, Limit][]>([]);
  const [uncounted, setUncounted] = useState<string[]>([]); // agents on the older Cursor CLI, which stores no token counts
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);
  const body = useRef<HTMLDivElement>(null);
  const band = useBand(team);

  useEffect(() => {
    void teamMap(team).then((m) => {
      setPlans(Object.entries(m.limits ?? {}).filter(([, l]) => l.used !== null));
      setUncounted((m.panes ?? []).filter((p) => p.uncounted).map((p) => p.role));
    }).catch(() => {}); // both are extra: without them the limits can still be set
  }, [team]);

  const setLimit = (key: string, value: string) => form.set({ limits: { ...limits, [key]: value } });
  const open = (key: string, on: boolean) => setFields((f) => ({ ...f, [key]: on }));
  /** An empty limit is "None", which is fine; an open field wants a number. */
  const checked = (key: string, most: number | null) => (limits[key]?.trim() || fields[key] ? limitError(limits[key] ?? "", most) : null);
  const teamError = checked(ALL, null);
  const most = limits[ALL].trim() && !teamError ? millions(limits[ALL]) : null;
  const errors: Record<string, string | null> = { [ALL]: teamError, ...Object.fromEntries(budget.agents.map((a) => [a.role, checked(a.role, most)])) };
  const warnProblem = warn.trim() || fields[WARN] ? warnError(warn) : null;
  const problem = [errors[ALL], warnProblem, ...budget.agents.map((a) => errors[a.role])].find(Boolean);
  const focusFirstError = () => body.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();

  const save = async () => {
    if (saving.current) return;
    if (problem) return focusFirstError();
    if (!form.changed) return;
    const out: Record<string, number> = {};
    for (const [key, text] of Object.entries(limits)) if (text.trim()) out[key] = Math.round(millions(text) * 1e6);
    const percent = warn.trim() ? millions(warn) : null;
    saving.current = true;
    setPending(true);
    setError("");
    try {
      await budgetSet(team, out, mode);
      if (percent !== (budget.warn_at ?? null)) {
        try {
          await budgetWarnAt(team, percent);
        } catch (e) {
          setError(`The limits were saved. “Warn me at” was not: ${fieldOf(e).message}`);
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
  /** A new limit already below today's use; Save stays available. */
  const above = (used: number, key: string) => {
    const m = millions(limits[key] ?? "");
    return m > 0 && m * 1e6 < used;
  };
  const already = `Already above it: ${mode === "pause" ? "pauses when you save." : "you are told when you save."}`;
  const sum = budget.agents.reduce((n, a) => n + (limits[a.role]?.trim() && !errors[a.role] ? millions(limits[a.role]) * 1e6 : 0), 0);
  const limitChoice = (key: string, label: string, list: number[]) => (
    <Choice label={label} list={list} unit="M" value={limits[key] ?? ""} error={fields[key] ? null : errors[key]}
      onPick={(v) => { setLimit(key, v); open(key, false); }} onOther={() => open(key, true)} />
  );
  const otherField = (key: string, who: string) => fields[key] && (
    <TextField autoFocus label="Million tokens a day" aria-label={`${who}, million tokens a day`} inputMode="decimal"
      value={limits[key] ?? ""} error={errors[key]} onChange={(v) => setLimit(key, v)} />
  );
  const saveKey = <Key kind="primary" disabled={pending || !!problem} onClick={save}>{pending ? "Saving…" : "Save"}</Key>;

  return (
    <SidePanel title="Daily limits" subtitle={<code className="sp-team">{team}</code>} changed={form.changed} onClose={onClose}
      footer={form.changed ? <>
        {error && <span className="sp-error" role="alert">{error}</span>}
        <TextAction size="sm" onClick={onClose}>Cancel</TextAction>
        {problem ? <Tooltip text={problem}>{saveKey}</Tooltip> : saveKey}
      </> : undefined}>
      <div ref={body} className="sp-limits"
        onKeyDown={(e) => { if (e.key === "Enter" && (e.target as HTMLElement).tagName === "INPUT") { e.preventDefault(); void save(); } }}>
        <div>
          <div className="sp-use">
            <div className="sp-lrow">
              <Tooltip text={`${tokens(budget.used)}: up to two minutes behind. Starts again at midnight`}>
                <span className="sp-used" tabIndex={0}>{tokens(budget.used)}</span>
              </Tooltip>
              <span className="sp-name sp-quiet">tokens today</span>
              <span className="sp-quiet">Limit</span>
              {limitChoice(ALL, "The whole team", TEAM_LIMITS)}
            </div>
            {teamLimit !== null && <div className="sp-meter"><i style={{ width: `${Math.min(100, (budget.used / teamLimit) * 100)}%` }} /></div>}
            {otherField(ALL, "The whole team")}
            {above(budget.used, ALL) && <p className="sp-note">{already}</p>}
            {teamLimit !== null && sum > teamLimit && (
              <p className="sp-note">Agent limits add up to {tokens(sum)}. {mode === "pause" ? "The team stops" : "You are told"} at {tokens(teamLimit)} first.</p>
            )}
          </div>
          <div className="sp-set">
            <div className="sp-lrow">
              <span className="sp-name">Warn me at</span>
              <Choice label="Warn me at" list={WARN_AT} unit="%" value={warn} error={fields[WARN] ? null : warnProblem} tip="Warn me at: any limit, plans too"
                onPick={(v) => { form.set({ warn: v }); open(WARN, false); }} onOther={() => open(WARN, true)} />
            </div>
            {fields[WARN] && <TextField autoFocus label="Percent" aria-label="Warn me at, percent" inputMode="decimal" value={warn} error={warnProblem}
              onChange={(v) => form.set({ warn: v })} />}
          </div>
          <div className="sp-set">
            <div className="sp-lrow">
              <span className="sp-name">At a limit</span>
              <Dropdown size="inline" align="end" label="At a limit" value={mode} onChange={(v) => form.set({ mode: v })}
                tip={mode === "pause" ? "At a limit: the team’s limit pauses every agent" : undefined}
                options={[{ value: "pause", label: "Pause and ask me" }, { value: "tell", label: "Keep going and tell me" }]} />
            </div>
          </div>
        </div>
        {plans.length > 0 && (
          <div>
            <h3 className="sp-heads">Plans</h3>
            {plans.map(([kind, l]) => {
              const full = l.reached || l.used! >= 100;
              return (
                <div className={`sp-set${full ? " full" : ""}`} key={kind}>
                  <div className="sp-lrow">
                    <span className="sp-name">{PLANS[kind] ?? kindName(kind as AgentKind)}</span>
                    <span className="sp-meter" aria-hidden="true"><i style={{ width: `${Math.min(100, l.used!)}%` }} /></span>
                    <span className="sp-reset">{Math.round(l.used!)}%{l.resets_at ? `, resets ${resetsAt(l.resets_at)}` : ""}</span>
                  </div>
                  {full && <p className="sp-note">{kindName(kind as AgentKind)} agents wait until then.</p>}
                </div>
              );
            })}
          </div>
        )}
        <div>
          <div className="sp-heads"><span className="sp-name">Agents</span><span>Today</span><span className="sp-cap">Limit</span></div>
          {budget.agents.map((a) => {
            const seat = band[a.role] ?? guessSeat(a.role);
            const counted = !uncounted.includes(a.role);
            return (
              <div className="sp-agent" key={a.role}>
                <div className="sp-lrow">
                  <span className="sp-face"><Musician instrument={seat.musician} state="idle" role={a.role} noDot /></span>
                  <code className="sp-name">{a.role}</code>
                  {counted && <span className="sp-quiet">{tokens(a.used)}</span>}
                  {limitChoice(a.role, a.role, AGENT_LIMITS)}
                </div>
                {otherField(a.role, a.role)}
                {!counted ? <p className="sp-note sp-under">Not counted: the older Cursor CLI doesn’t record its tokens</p>
                  : above(a.used, a.role) && <p className="sp-note sp-under">{already}</p>}
              </div>
            );
          })}
        </div>
      </div>
    </SidePanel>
  );
}
