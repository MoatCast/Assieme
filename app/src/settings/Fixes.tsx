import { useEffect, useState } from "react";
import { quietPairs, quietSet, type FixMode, type QuietPair, type Settings as Values } from "../bridge";
import { guessSeat, useBand } from "../band";
import { errorText } from "../format";
import Musician from "../Musician";
import { Dropdown, IconButton, Key, TextAction } from "../ui";
import { Group, Head, MESSAGE_ICON, Row } from "./parts";

const TITLES = { nudge: "No progress", compact: "Memory full", quiet: "Messages with no new work" };
const CLOCK_ICON = "M12 6v6l4 2M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0z";
const BRAIN_ICON = "M12 18V5M15 13a4.17 4.17 0 0 1-3-4 4.17 4.17 0 0 1-3 4M17.707 6.294A3 3 0 1 0 12 5a3 3 0 1 0-5.707 1.294M17.996 5.125a4 4 0 0 1 2.526 5.77M18 18a4 4 0 0 0 2-7.465M19.967 17.482a4 4 0 1 1-7.967.517 4 4 0 1 1-7.967-.517M6 18a4 4 0 0 1-2-7.465M6.004 5.125a4 4 0 0 0-2.526 5.77";
const MODES: { mode: FixMode; label: string; says: string }[] = [
  { mode: "auto", label: "Automatic", says: "Assieme fixes it and lists it in Activity" },
  { mode: "ask", label: "Ask first", says: "Assieme asks you before it acts" },
  { mode: "off", label: "Off", says: "Assieme does not act; it lists the problem in Activity" },
];
const MINUTES = [5, 10, 15, 20, 30, 60, 120];
const PERCENT = [50, 60, 70, 75, 80, 90, 95];

/** The menu's values, with a saved one that is not among them. */
export const choicesWith = (values: number[], saved: number): number[] =>
  (values.includes(saved) ? values : [...values, saved].sort((a, b) => a - b));

/** A pair whose notes can wait, each as its musician. */
function Pair({ p, onRemove }: { p: QuietPair; onRemove: () => void }) {
  const [a, b] = p.label.split(/ (?:to|->) /);
  const band = useBand(p.team);
  const player = (role: string) => (
    <>
      <Musician instrument={(band[role] ?? guessSeat(role)).musician} state="idle" role={role} noDot />
      <code>{role}</code>
    </>
  );
  return (
    <div className="set-row pair">
      {player(a)}
      <svg className="arrow" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" role="img" aria-label="to">
        <path d="M3 8h10M9.5 4.5L13 8l-3.5 3.5" />
      </svg>
      {player(b)}
      <span className="where">{p.team && <>in <code>{p.team}</code></>}</span>
      {!!p.saved && <span className="saved">Saved about {Math.round(p.saved * 100)}% today</span>}
      <IconButton icon="remove" aria-label={`Remove ${a} to ${b}`} onClick={onRemove} />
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
  const mode = (id: keyof typeof TITLES) => (
    <Dropdown size="inline" align="end" label={TITLES[id]} value={values.fixes[id] ?? "ask"}
      onChange={(m) => set(`fixes.${id}`, m)} options={MODES.map((m) => ({ value: m.mode, label: m.label, detail: m.says }))} />
  );
  const minutes = values.thresholds?.quiet_minutes ?? 10;
  const percent = Math.round((values.thresholds?.memory_full ?? 0.75) * 100);
  const threshold = (label: string, saved: number, listed: number[], words: (n: number) => string, onChange: (n: number) => void) => (
    <Dropdown size="inline" align="end" label={label} value={String(saved)} onChange={(v) => onChange(Number(v))}
      options={choicesWith(listed, saved).map((n) => ({ value: String(n), label: words(n) }))} />
  );
  return (
    <>
      <Head title="Fixes">Assieme fixes these on its own. If a fix doesn’t work, it pauses the agent and asks you.</Head>
      <Group className="roomy">
        <Row title={TITLES.nudge} icon={CLOCK_ICON} help={["No progress means no saved edit and no passing test."]} sub="Asks the agent to try another way.">
          {threshold("No progress after", minutes, MINUTES, (n) => `After ${n} min`, (n) => set("thresholds.quiet_minutes", n))}
          {mode("nudge")}
        </Row>
        <Row title={TITLES.compact} icon={BRAIN_ICON} sub="Sums up an idle agent’s conversation. Small details can be lost.">
          {values.fixes.compact !== "off" && threshold("Memory full at", percent, PERCENT, (n) => `At ${n}%`, (n) => set("thresholds.memory_full", n / 100))}
          {mode("compact")}
        </Row>
      </Group>
      <Group className="roomy">
        <Row title={TITLES.quiet} icon={MESSAGE_ICON} sub="Wait up to 20 minutes for the other agent. Questions go straight through.">
          {mode("quiet")}
        </Row>
        {pairs.map((p) => <Pair key={`${p.from_cwd}>${p.to_cwd}`} p={p} onRemove={() => remove(p)} />)}
        <div className="set-row pair">
          {adding ? (
            <>
              <Dropdown size="inline" label="From" value={from} onChange={setFrom} options={[{ value: "", label: "From…" }, ...choices.map((c) => ({ value: c.cwd, label: c.role }))]} />
              <span className="arrow" aria-hidden="true">→</span>
              <Dropdown size="inline" label="To" value={to} onChange={setTo}
                options={[{ value: "", label: "To…" }, ...choices.filter((c) => c.cwd !== from).map((c) => ({ value: c.cwd, label: c.role }))]} />
              <span className="where" />
              <TextAction size="sm" onClick={() => setAdding(false)}>Cancel</TextAction>
              <Key size="sm" disabled={!from || !to} onClick={add}>Add</Key>
            </>
          ) : choices.length ? <TextAction size="sm" align="start" onClick={() => setAdding(true)}>Add a pair…</TextAction>
            : <span>Start a team in Assieme to add a pair</span>}
        </div>
        {pairError && <p className="set-error">{pairError}</p>}
      </Group>
    </>
  );
}
