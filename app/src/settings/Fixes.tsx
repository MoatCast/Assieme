import { useEffect, useState } from "react";
import { ladderStatus, quietPairs, quietSet, type FixMode, type LadderStatus, type QuietPair, type Settings as Values } from "../bridge";
import { errorText } from "../format";
import { Dropdown, Key, Segmented, TextAction, TextField, Toggle } from "../ui";
import { Head, Row } from "./parts";

const FIXES = [
  ["nudge", "No progress", "Ask the agent to try another way when it has no saved edit or passing test for {quiet_minutes} min."],
  ["compact", "Memory full", "Free up an agent’s memory when it is idle and its memory is over {memory_full} full."],
  ["tell", "Refused commands", "Explain why a command is blocked when an agent keeps retrying it."],
] as const;
const QUIET = ["quiet", "Messages with no new work", "Hold routine messages until the other agent is working, for up to 20 minutes. Questions always go straight through."] as const;
const MODES: { mode: FixMode; label: string; says: string }[] = [
  { mode: "auto", label: "Automatic", says: "Assieme fixes it and lists it in Activity" },
  { mode: "ask", label: "Ask first", says: "Assieme asks you before it acts" },
  { mode: "off", label: "Off", says: "Assieme does not act; it lists the problem in Activity" },
];

type Threshold = "quiet_minutes" | "memory_full";
const THRESHOLD_DEFAULTS = { quiet_minutes: 10, memory_full: 0.75 };

/** Paper "Settings: fixes": the number inside a fix's description, saved on blur and Return. The brain checks the
 * bounds, so text or a number out of range is refused with them and the saved value stays. */
function ThresholdField({ name, saved, set }: { name: Threshold; saved: number; set: (k: string, v: unknown) => void }) {
  const percent = name === "memory_full";
  const shown = percent ? `${Math.round(saved * 100)}%` : String(saved);
  const [draft, setDraft] = useState<string | null>(null);
  const save = () => {
    if (draft === null) return;
    const text = draft.trim().replace(/%$/, "");
    const n = text && /^\d+(\.\d+)?$/.test(text) ? Number(text) : NaN;
    setDraft(null);
    if (draft.trim() === shown) return;
    set(`thresholds.${name}`, Number.isNaN(n) ? draft : percent ? n / 100 : n);
  };
  return (
    <TextField className={`threshold-field${percent ? " wide" : ""}`} inputMode="numeric"
      aria-label={percent ? "Memory full, in percent" : "Minutes of quiet"} value={draft ?? shown}
      onChange={setDraft} onBlur={save}
      onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); save(); } }} />
  );
}

/** A fix's description with its threshold as a field. */
function withField(sub: string, values: Values, set: (k: string, v: unknown) => void) {
  const m = sub.match(/^(.*?) \{(\w+)\} (.*)$/);
  if (!m) return sub;
  const name = m[2] as Threshold;
  return (
    <span className="threshold-line">{m[1]} <ThresholdField name={name} saved={values.thresholds?.[name] ?? THRESHOLD_DEFAULTS[name]} set={set} /> {m[3]}</span>
  );
}

/** Settings › Fixes, "Pause an agent": the two pause rules, then Troubleshooting, the switches back to the earlier rules
 *  (until the next release). Closed unless one is already switched back. */
function PauseRules({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const [status, setStatus] = useState<LadderStatus | null>(null);
  const switched = values.ladder?.nudges === "today" || values.ladder?.attention === "today";
  const [open, setOpen] = useState(switched);
  useEffect(() => { void ladderStatus().then(setStatus).catch(() => {}); }, [values.pause_rules]);
  const bound = status?.bound ?? 3;
  const rules = [
    ["high_tokens", "High token use", `Pause an agent whose last 20 steps used ${bound} times this repository’s usual tokens.`],
    ["keeps_acting", "Keeps acting when blocked", `Pause an agent that runs ${status?.after_blocked ?? 5} more commands after a command failed in a way it cannot fix.`],
  ] as const;
  const minutes = values.thresholds?.quiet_minutes ?? THRESHOLD_DEFAULTS.quiet_minutes;
  const earlier = [
    ["nudges", "Suggestions", `Earlier: suggest a change after ${minutes} min with no saved edit or passing test`],
    ["attention", "Notifications", "Earlier: notify for every finished task"],
  ] as const;
  return (
    <div className="set-block">
      <div className="set-sub">
        <h2>Pause an agent</h2>
        <p>Assieme pauses the agent and asks you, at most 3 times a day for each rule and team. Each rule stays off until you turn it on.</p>
      </div>
      <div className="set-list">
        {rules.map(([id, title, sub]) => {
          const r = status?.rules[id];
          const on = (values.pause_rules?.[id] ?? false) && !!r?.live; // a rule moved back to learning no longer acts
          const state = r && (r.ready ? `Ready to turn on: tested on ${status.target} earlier runs, it paused an agent that was fine at most 1 time in 10.`
            : r.scored >= status.target ? `Not ready: tested on ${r.scored} earlier runs, it paused an agent that was fine ${r.wrong} ${r.wrong === 1 ? "time" : "times"}. It can be turned on once its results show that this happens at most 1 time in 10.`
            : id === "high_tokens" ? `Learning this repository’s usual token use: ${r.scored} of ${status.target} runs seen`
              : `Learning from earlier runs: ${r.scored} of ${status.target} seen`);
          return (
            <Row key={id} title={title} sub={<>{sub}{state && <div className={r.ready ? "rule-state ready" : "rule-state"}>{state}</div>}</>}>
              <Toggle label={title} checked={on} disabled={!on && !r?.ready} onChange={(to) => set(`pause_rules.${id}`, to)} />
            </Row>
          );
        })}
        <div className="trouble">
          <button type="button" className={`disclosure${open ? "" : " closed"}`} aria-expanded={open} onClick={() => setOpen(!open)}>
            <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M3 4.5 6 7.5l3-3" /></svg>
            <b>Troubleshooting</b><small>until the next release</small>
          </button>
          {open && (
            <>
              <p>Assieme now picks when to suggest a change to an agent and which notifications to send. If either works worse for you, switch it back to its earlier rule.</p>
              {earlier.map(([id, label, says]) => (
                <div className="set-choice" key={id}>
                  <div className="set-text"><span>{label}</span><span>{says}</span></div>
                  <Segmented size="sm" label={label} value={values.ladder?.[id] ?? "ladder"} onChange={(v) => set(`ladder.${id}`, v)}
                    options={[{ value: "ladder", label: "Current" }, { value: "today", label: "Earlier" }]} />
                </div>
              ))}
            </>
          )}
        </div>
      </div>
    </div>
  );
}

export function Fixes({ values, set, team }: { values: Values; set: (k: string, v: unknown) => void; team: string | null }) {
  const [pairs, setPairs] = useState<QuietPair[]>([]);
  const [choices, setChoices] = useState<{ role: string; cwd: string }[]>([]);
  const [adding, setAdding] = useState(false);
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [pairError, setPairError] = useState("");
  const load = () => quietPairs(team).then((r) => { setPairs(r.pairs); setChoices(r.agents); }).catch(() => {});
  useEffect(() => { void load(); }, [team]);
  const name = (cwd: string) => choices.find((c) => c.cwd === cwd)?.role ?? "";
  const remove = async (p: QuietPair) => {
    try {
      await quietSet({ from_cwd: p.from_cwd, to_cwd: p.to_cwd, label: p.label, on: false });
      setPairError("");
    } catch (e) {
      setPairError(errorText(e));
    }
    void load();
  };
  const add = async () => {
    if (!from || !to || from === to) return;
    try {
      await quietSet({ from_cwd: from, to_cwd: to, label: `${name(from)} to ${name(to)}`, on: true });
      setPairError("");
    } catch (e) {
      return setPairError(errorText(e));
    }
    setAdding(false);
    setFrom("");
    setTo("");
    void load();
  };
  const mode = (id: (typeof FIXES)[number][0] | "quiet") => (
    <Dropdown size="inline" label={id === "quiet" ? QUIET[1] : FIXES.find((f) => f[0] === id)![1]} value={values.fixes[id] ?? "ask"}
      onChange={(m) => set(`fixes.${id}`, m)} options={MODES.map((m) => ({ value: m.mode, label: m.label, detail: m.says }))} />
  );
  return (
    <>
      <Head title="Fixes">Assieme fixes these problems on its own and lists what it did. If a fix doesn’t work, it pauses the agent and asks you.</Head>
      <div className="set-list">
        {FIXES.map(([id, title, sub]) => (
          <Row key={id} title={title} sub={withField(sub, values, set)}>{mode(id)}</Row>
        ))}
        <div className="set-row start">
          <div className="set-text">
            <b>{QUIET[1]}</b>
            <div>{QUIET[2]}</div>
            <div className="pairs">
              {pairs.map((p) => {
                const [a, b] = p.label.split(/ (?:to|->) /);
                return (
                  <div className="pair" key={`${p.from_cwd}>${p.to_cwd}`}>
                    {p.team && <span className="where">In <code>{p.team}</code></span>}
                    <code>{a}</code><span className="arrow" aria-hidden="true">→</span><code>{b}</code>
                    <span className="grow saved">{p.saved ? `saved about ${Math.round(p.saved * 100)}% today` : ""}</span>
                    <TextAction size="sm" onClick={() => remove(p)}>Remove</TextAction>
                  </div>
                );
              })}
              {adding ? (
                <div className="pair">
                  <Dropdown size="inline" label="From" value={from} onChange={setFrom} options={[{ value: "", label: "From…" }, ...choices.map((c) => ({ value: c.cwd, label: c.role }))]} />
                  <span className="arrow" aria-hidden="true">→</span>
                  <Dropdown size="inline" label="To" value={to} onChange={setTo}
                    options={[{ value: "", label: "To…" }, ...choices.filter((c) => c.cwd !== from).map((c) => ({ value: c.cwd, label: c.role }))]} />
                  <span className="grow" />
                  <TextAction size="sm" onClick={() => setAdding(false)}>Cancel</TextAction>
                  <Key size="sm" disabled={!from || !to} onClick={add}>Add</Key>
                </div>
              ) : (
                <div className="pair">
                  {choices.length ? <TextAction size="sm" onClick={() => setAdding(true)}>Add a pair…</TextAction>
                    : <span>Start a team in Assieme to add a pair</span>}
                </div>
              )}
            </div>
          </div>
          {mode("quiet")}
        </div>
        {pairError && <p className="set-error">{pairError}</p>}
      </div>
      <PauseRules values={values} set={set} />
    </>
  );
}
