import { useEffect, useRef, useState } from "react";
import { agentDetail, agentRestart, agentSetMusician, agentSetTools, agentTools, type AgentDetail as Detail, type AgentTools,
  type ToolChoice } from "./bridge";
import { isFullKind, kindName } from "./kinds";
import ToolPicker, { toolLabel, toolSummary } from "./ToolPicker";
import { forgetBand, useBand } from "./band";
import Musician from "./Musician";
import { useMusicianMode } from "./musicianMode";
import { Key, SidePanel } from "./ui";
import type { Instrument } from "./instruments";
import { errorText } from "./format";
import { usePoll } from "./usePoll";

/** "Ran pytest, failed" with the program in the mono face, as on Paper. */
function Recent({ text }: { text: string }) {
  // "Ran the tests: 708 passed" and "Committed" are plain; "Ran git 4 times" sets only `git` in code
  const m = /^((?:Ran|Not allowed to run)(?! the tests\b)|Edited|Not allowed to edit|Took a note from) (.+?)((?:, failed)?(?: \d+ times)?)$/.exec(text);
  if (!m) return <>{text}</>;
  return <>{m[1]} <code>{m[2]}</code>{m[3]}</>;
}

/** "2 of 3 on. You turned off gsap-timeline and 6 more." from Paper "v2 — Tools: agent details, changed". */
function toolsLine(t: AgentTools, v: ToolChoice) {
  const off = t.items.filter((i) => !i.locked && v.tools_off.includes(i.id)).map((i) => (i.id === "skill:*" ? "all skills" : toolLabel(i)));
  const more = off.length > 1 ? ` and ${off.length - 1} more` : "";
  return `${toolSummary(t.items, v)} on.${off.length ? ` You turned off ${off[0]}${more}.` : ""}`;
}

/** Skills and servers (step 32): what this agent gets, changed here; a change applies when it next starts. */
function ToolsSection({ team, role, onChanged }: { team: string; role: string; onChanged: () => void }) {
  const [t, setT] = useState<AgentTools | null>(null);
  const [picking, setPicking] = useState(false);
  const [changed, setChanged] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const restarting = useRef(false);
  useEffect(() => {
    Promise.resolve(agentTools(team, role)).then((got) => setT(got ?? null), () => setT(null));
  }, [team, role]);
  if (!t) return null;
  if (!toolSummary(t.items, t.value)) {
    return t.notices.length ? <section><b>Skills and servers</b>{t.notices.map((n) => <p className="fine" key={n}>{n}</p>)}</section> : null;
  }
  const fail = (e: unknown) => setError(errorText(e));
  const done = async (v: ToolChoice) => {
    setPicking(false);
    setError("");
    try {
      await agentSetTools(team, role, v);
      setT({ ...t, value: v });
      setChanged(true);
    } catch (e) {
      fail(e);
    }
  };
  const restart = async () => {
    if (restarting.current) return;  // a second click must not start the agent twice
    restarting.current = true;
    setBusy(true);
    try {
      await agentRestart(team, role);
      setChanged(false);
      onChanged();
    } catch (e) {
      fail(e);
    } finally {
      restarting.current = false;
      setBusy(false);
    }
  };
  return (
    <section className="detail-tools">
      <div className="meter-head"><b>Skills and servers</b>
        <button type="button" className="link-btn" onClick={() => setPicking(true)}>Change…</button></div>
      <p className="fine">{toolsLine(t, t.value)}</p>
      {changed && (
        <div className="detail-tools-next">
          <p>{`This applies when ${role} next starts. Restarting now stops what it is doing and ${isFullKind(t.agent) ? "picks up its" : "starts a new"} conversation.`}</p>
          <div>
            <Key kind="primary" disabled={busy} onClick={restart}>Restart with these</Key>
            <Key onClick={() => setChanged(false)}>Later</Key>
          </div>
        </div>
      )}
      {error && <p className="fine error" role="alert">{error}</p>}
      {picking && (
        <ToolPicker items={t.items} value={t.value} suggested={t.suggested} roleName={role} roleKind={t.role_kind}
          kindName={kindName(t.agent)} onDone={done} onClose={() => setPicking(false)} />
      )}
    </section>
  );
}

const PLAYS: [Instrument, string][] = [["piano", "Piano"], ["reviewer", "Score"], ["violin", "Violin"], ["cello", "Cello"],
  ["bass", "Bass"], ["timpani", "Timpani"], ["flute", "Flute"], ["clarinet", "Clarinet"], ["trumpet", "Trumpet"],
  ["harp", "Harp"], ["horn", "Horn"], ["tuba", "Tuba"]];

/** Step 31: the instrument this agent plays (Paper "v2 — Musicians: agent details, instrument"). Only how it looks changes. */
function InstrumentSection({ team, role }: { team: string; role: string }) {
  const seat = useBand(team)[role];
  const mode = useMusicianMode();
  const [error, setError] = useState("");
  if (!seat || mode === "off") return null; // no saved instruments, or no musicians at all
  const pick = async (m: Instrument) => {
    setError("");
    try {
      await agentSetMusician(team, role, m);
      forgetBand(team);
    } catch (e) {
      setError(errorText(e));
    }
  };
  const name = PLAYS.find(([m]) => m === seat.musician)?.[1] ?? seat.musician;
  return (
    <section className="detail-instrument">
      <b>Instrument</b>
      <div className="instrument-tiles" role="group" aria-label="Instrument">
        {PLAYS.map(([m, label]) => (
          <button key={m} type="button" aria-label={label} aria-pressed={seat.musician === m}
            className={seat.musician === m ? "on" : ""} onClick={() => seat.musician !== m && pick(m)}>
            <Musician instrument={m} state="idle" role={role} scale={1} noDot />
          </button>
        ))}
      </div>
      <p className="fine">{`${name}${seat.chosen_for ? `, chosen for ${seat.chosen_for}` : ""}. Changing it changes only how ${role} looks.`}</p>
      {error && <p className="fine error" role="alert">{error}</p>}
    </section>
  );
}

export { Recent };

/** The agent's settings, from the agent panel's "•••": its instrument, skills and servers. */
export default function AgentDetail({ team, role, pollMs = 5000, onClose, onChanged }: {
  team: string;
  role: string;
  pollMs?: number;
  onClose: () => void;
  onChanged: () => void;
}) {
  const [d, setD] = useState<Detail | null>(null);

  usePoll(async (live) => {
    try {
      const got = await agentDetail(team, role);
      if (live()) setD(got);
    } catch {
      // the last answer stays on screen; the map behind it says Reconnecting
    }
  }, pollMs, [team, role]);

  return (
    <SidePanel title={<span className="mono">{role}</span>} subtitle={d ? [kindName(d.cli), d.job].filter(Boolean).join(": ") : undefined} onClose={onClose}>
      <div className="agent-details">
        <InstrumentSection team={team} role={role} />
        <ToolsSection team={team} role={role} onChanged={onChanged} />
      </div>
    </SidePanel>
  );
}
