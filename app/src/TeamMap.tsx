import { useEffect, useState } from "react";
import { teamTimeline, type ActivityRow, type Span, type TeamMap } from "./bridge";
import { errorText } from "./format";
import { usePoll } from "./usePoll";
import "./TeamMap.css";

export type Mark = { at: number; kind: "fixed" | "checking" };

/** Fix marks per agent from the team map's done rows, from `midnight` on; other outcomes draw nothing. A row's times are
 *  "14:22" on its `day`; an outcome earlier in the day than its fix came after midnight. */
export function marksFor(done: ActivityRow[], role: string, midnight: number): Mark[] {
  return done.flatMap((r) => {
    if (r.agent !== role || (r.outcome !== "fixed" && r.outcome !== "checking")) return [];
    const at = new Date(`${r.day}T${r.outcome_at ?? r.at}`);
    if (r.outcome_at && r.outcome_at < r.at) at.setDate(at.getDate() + 1);
    return at.getTime() >= midnight ? [{ at: at.getTime(), kind: r.outcome }] : [];
  });
}

/** Where a span sits on the strip, in percent of the axis; an open span runs to now. */
export function place(from: number, to: number | null, start: number, now: number) {
  const total = Math.max(now - start, 1);
  const a = Math.min(Math.max(from, start), now);
  const b = Math.min(Math.max(to ?? now, a), now);
  return { left: ((a - start) / total) * 100, width: ((b - a) / total) * 100 };
}

/** Legend items appear only when such a mark is on the timeline. */
export function legendItems(rows: { spans: Span[]; marks: Mark[] }[]) {
  const has = (f: (r: { spans: Span[]; marks: Mark[] }) => boolean) => rows.some(f);
  return [
    has((r) => r.spans.some((s) => s.state === "busy")) && "Working",
    has((r) => r.spans.some((s) => s.state === "waiting")) && "Waiting for you",
    has((r) => r.marks.some((m) => m.kind === "fixed")) && "Fixed by Assieme",
    has((r) => r.marks.some((m) => m.kind === "checking")) && "Checking",
  ].filter((x): x is string => !!x);
}

const hhmm = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });

/** "planner: working 11:30 to 12:40, 13:10 to now; waiting for you since 14:19". */
export function describe(role: string, spans: Span[], marks: Mark[]) {
  const list = (state: Span["state"]) =>
    spans.filter((s) => s.state === state).map((s) => (s.to === null ? `${hhmm(Date.parse(s.from))} to now` : `${hhmm(Date.parse(s.from))} to ${hhmm(Date.parse(s.to))}`));
  const parts = [
    list("busy").length ? `working ${list("busy").join(", ")}` : "",
    ...spans.filter((s) => s.state === "waiting").map((s) => `waiting for you since ${hhmm(Date.parse(s.from))}`),
    ...marks.map((m) => `${m.kind === "fixed" ? "fixed by Assieme" : "checking"} at ${hhmm(m.at)}`),
  ].filter(Boolean);
  return `${role}: ${parts.length ? parts.join("; ") : "no messages yet today"}`;
}

type Row = { role: string; spans: Span[] };

/** "Today, agent by agent": one strip per agent, busy and waiting spans, Assieme's fixes as ticks. */
export default function TodayTimeline({ team, map, lines }: { team: string; map: TeamMap; lines?: Record<string, string> }) {
  const [rows, setRows] = useState<Row[] | null>(null);
  const [reading, setReading] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  // An agent's state changing (working → done) reloads at once: a 15 s wait left its bar open and growing after it finished.
  const states = map.panes.map((p) => `${p.role}:${p.state}`).join(",");

  useEffect(() => setRows(null), [team]); // another team's bars never carry over; a failed reload of this team's keeps its own (bug 62)

  usePoll(async (live) => {
    let next: number | undefined;
    try {
      const t = await teamTimeline(team);
      if (!live()) return;
      setRows(t.roles);
      setProblem(null);
      setReading(t.ready === false);
      if (t.ready === false) next = 2000; // the service has just started and is still reading today's logs
    } catch (e) {
      if (!live()) return;
      setProblem(errorText(e));
    }
    setNow(Date.now());
    return next;
  }, 15000, [team, states]);

  const midnight = new Date(now).setHours(0, 0, 0, 0);
  const strips = map.nodes.map((n) => {
    const spans = rows?.find((r) => r.role === n.role)?.spans ?? [];
    return { role: n.role, spans, marks: marksFor(map.done, n.role, midnight) };
  });
  const times = [...strips.flatMap((s) => s.spans.map((x) => Date.parse(x.from))), ...strips.flatMap((s) => s.marks.map((m) => m.at))].filter((t) => !Number.isNaN(t));
  // a team that has run since yesterday: the day still starts at midnight
  const start = Math.max(midnight,
    times.length ? Math.min(...times) : map.started_ms ?? (map.running_min != null ? now - map.running_min * 60000 : now));
  const legend = legendItems(strips);

  return (
    <section className="today" aria-label="Today, agent by agent">
      <div className="today-head">
        <h3>Today, agent by agent</h3>
        <div className="today-legend">
          {legend.map((l) => (
            <span key={l}><i className={`mark ${l === "Working" ? "busy" : l === "Waiting for you" ? "wait" : l === "Fixed by Assieme" ? "fixed" : "checking"}`} />{l}</span>
          ))}
        </div>
      </div>
      {problem ? <p className="today-note">{problem}</p> : reading && <p className="today-note">Reading today’s logs…</p>}
      <div className="today-rows">
        {strips.map((s) => (
          <div className="today-row" key={s.role}>
            <span className="today-role">{s.role}</span>
            <div className="today-strip" role="img" aria-label={describe(s.role, s.spans, s.marks)}>
              {s.spans.map((x, i) => {
                const p = place(Date.parse(x.from), x.to === null ? null : Date.parse(x.to), start, now);
                return <span key={i} className={`span ${x.state}`} style={{ left: `${p.left}%`, width: `${p.width}%` }} />;
              })}
              {s.marks.map((m, i) => (
                <span key={i} className={`tick ${m.kind}`} style={{ left: `${place(m.at, m.at, start, now).left}%` }} />
              ))}
            </div>
            {lines && <span className="today-line">{lines[s.role] ?? ""}</span>}
          </div>
        ))}
        <div className="today-row">
          <span className="today-role" />
          <div className="today-axis"><span>{hhmm(start)}</span><span>Now</span></div>
          {lines && <span className="today-line" />}
        </div>
      </div>
    </section>
  );
}
