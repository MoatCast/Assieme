import { useEffect, useState } from "react";
import { ladderStatus, quietPairs, quietSet, type FixMode, type LadderStatus, type QuietPair, type Settings as Values } from "../bridge";
import { errorText } from "../format";
import { Key, MenuButton, MenuItem, Segmented, Toggle } from "../ui";
import { Head, Row } from "./parts";

const FIXES = [
  ["nudge", "No progress", "Ask the agent to try another way when it repeats a command or makes no progress for {quiet_minutes} min."],
  ["compact", "Memory full", "Free up an agent’s memory when it is idle and its memory is over {memory_full} full."],
  ["tell", "Refused commands", "Explain why a command is blocked when an agent keeps retrying it."],
  ["quiet", "Messages with no new work", "Hold routine messages until the other agent is free."],
] as const;
const MODES: { mode: FixMode; label: string; says: string }[] = [
  { mode: "auto", label: "Automatic", says: "Assieme fixes it and lists it in Activity" },
  { mode: "ask", label: "Ask first", says: "Assieme asks you before it acts" },
  { mode: "off", label: "Off", says: "Assieme does not act; it lists the problem in Activity" },
];

type Threshold = "quiet_minutes" | "memory_full";
const THRESHOLD_DEFAULTS = { quiet_minutes: 15, memory_full: 0.75 };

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
    <input className="threshold" type="text" inputMode="numeric" size={percent ? 3 : 2}
      aria-label={percent ? "Memory full, in percent" : "Minutes of quiet"} value={draft ?? shown}
      onChange={(e) => setDraft(e.target.value)} onBlur={save}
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

/** Settings › Fixes, "Pause an agent": the two pause rules, then the switches back to the earlier rules (Paper). */
function PauseRules({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const [status, setStatus] = useState<LadderStatus | null>(null);
  useEffect(() => { void ladderStatus().then(setStatus).catch(() => {}); }, []);
  const bound = status?.bound ?? 3;
  const rules = [
    ["high_tokens", "High token use", `Pause an agent whose last 20 steps used ${bound} times this repository’s usual tokens.`],
    ["keeps_acting", "Keeps acting when blocked", `Pause an agent that runs ${status?.after_blocked ?? 5} more commands after a command failed in a way it cannot fix.`],
  ] as const;
  const earlier = [["nudges", "Suggestions"], ["attention", "Notifications"]] as const;
  return (
    <div className="set-block">
      <div className="set-sub">
        <h2>Pause an agent</h2>
        <p>Assieme pauses the agent and asks you, at most 3 times a day for each rule and team. Each rule stays off until you turn it on.</p>
      </div>
      <div className="set-list">
        {rules.map(([id, title, sub]) => {
          const r = status?.rules[id];
          const state = r && (r.ready ? `Ready: ${status.target} checks, at most 1 in 10 wrong` : `Collecting evidence: ${r.scored} of ${status.target} checks`);
          return (
            <Row key={id} title={title} sub={<>{sub}{state && <small className={r.ready ? "rule-state ready" : "rule-state"}>{state}</small>}</>}>
              <Toggle label={title} checked={values.pause_rules?.[id] ?? false} onChange={(on) => set(`pause_rules.${id}`, on)} />
            </Row>
          );
        })}
        <Row title="Earlier rules" sub="Assieme now picks when to suggest a change to an agent and which notifications to send. Switch either back to the rule it used before.">
          <div className="earlier-rules">
            {earlier.map(([id, label]) => (
              <span key={id}>{label}
                <Segmented label={label} value={values.ladder?.[id] ?? "ladder"} onChange={(v) => set(`ladder.${id}`, v)}
                  options={[{ value: "ladder", label: "Current" }, { value: "today", label: "Earlier" }]} />
              </span>
            ))}
          </div>
        </Row>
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
  return (
    <>
      <Head title="Fixes">Assieme fixes these problems on its own and lists what it did. If a fix doesn’t work, it pauses the agent and asks you.</Head>
      <div className="set-list">
        {FIXES.map(([id, title, sub]) => {
          const mode = values.fixes[id] ?? "ask";
          const current = MODES.find((m) => m.mode === mode) ?? MODES[1];
          return (
            <Row key={id} title={title} sub={withField(sub, values, set)}>
              <MenuButton className="mode-menu" label={`${current.label} ⌄`} ariaLabel={`${title}: ${current.label}`} align="end" width={300}>
                {MODES.map((m) => (
                  <MenuItem key={m.mode} checked={m.mode === mode} onSelect={() => set(`fixes.${id}`, m.mode)}>
                    <span className="mode-item">{m.label}<small>{m.says}</small></span>
                  </MenuItem>
                ))}
              </MenuButton>
            </Row>
          );
        })}
      </div>
      <PauseRules values={values} set={set} />
      <div className="set-block">
        <div className="set-sub">
          <h2>Messages that can wait</h2>
          <p>Routine messages between these agents are held until the other agent is free, so they don’t interrupt it needlessly. Questions always go straight through.</p>
        </div>
        <div className="set-list">
          {pairs.map((p) => (
            <div className="pair" key={`${p.from_cwd}>${p.to_cwd}`}>
              {team && <span className="where">In <code>{team}</code></span>}
              <code>{p.label.replace(/ (to|->) /, " → ")}</code>
              <span className="grow saved">{p.saved ? `saved about ${Math.round(p.saved * 100)}% today` : ""}</span>
              <button type="button" className="text" onClick={() => remove(p)}>Remove</button>
            </div>
          ))}
          {adding ? (
            <div className="pair add">
              <select aria-label="From" value={from} onChange={(e) => setFrom(e.target.value)}>
                <option value="">From…</option>
                {choices.map((c) => <option key={c.cwd} value={c.cwd}>{c.role}</option>)}
              </select>
              <span aria-hidden="true">→</span>
              <select aria-label="To" value={to} onChange={(e) => setTo(e.target.value)}>
                <option value="">To…</option>
                {choices.filter((c) => c.cwd !== from).map((c) => <option key={c.cwd} value={c.cwd}>{c.role}</option>)}
              </select>
              <span className="grow" />
              <button type="button" className="text" onClick={() => setAdding(false)}>Cancel</button>
              <Key size="sm" disabled={!from || !to} onClick={add}>Add</Key>
            </div>
          ) : (
            <button type="button" className="pair add-pair" disabled={!choices.length} onClick={() => setAdding(true)}>
              {choices.length ? "+ Add a pair" : "Start a team in Assieme to add a pair"}
            </button>
          )}
          {pairError && <p className="set-error">{pairError}</p>}
        </div>
      </div>
    </>
  );
}
