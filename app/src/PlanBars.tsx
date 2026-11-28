// Plan limits (Paper "Main window: command palette, plan limits"): one bar per agent kind with data, soft ivory while
// there is room, the note amber once the limit is reached; a Tokens bar when the team has a daily limit. No data gives no bar, never "0% used".
import type { Limit } from "./bridge";
import Explain from "./Explain";
import { tokens as short } from "./listModel";
import "./PlanBars.css";

const NAMES: Record<string, string> = { claude: "Claude", codex: "Codex" };

/** "15:00": local time of an epoch in seconds. */
export const hhmm = (s: number) => new Date(s * 1000).toTimeString().slice(0, 5);

/** `tokens`: the team's tokens today and its daily limit (spend.tokens, budget.limit); no limit, no bar. */
export default function PlanBars({ limits, tokens }: { limits: Record<string, Limit>; tokens?: { used: number; limit: number | null } | null }) {
  const shown = Object.entries(limits).filter(([, l]) => l.reached || l.used !== null);
  const day = tokens && tokens.limit ? tokens : null;
  if (!shown.length && !day) return null;
  return (
    <div className="plan-use">
      <div className="plan-bars">
        {shown.map(([kind, l]) => {
          const back = l.resets_at ? `Back at ${hhmm(l.resets_at)}` : "Limit reached";
          return (
            <div key={kind} className={l.reached ? "plan-bar reached" : "plan-bar"} title={l.resets_at ? `Resets at ${hhmm(l.resets_at)}` : undefined}>
              <span className="plan-name">{NAMES[kind] ?? kind}</span>
              <i className="plan-track" aria-hidden="true"><i style={{ width: l.reached ? "100%" : `${Math.min(100, l.used ?? 0)}%` }} /></i>
              <span className="plan-text">{l.reached ? back : `${Math.round(l.used ?? 0)}% used`}</span>
            </div>
          );
        })}
        {day && (
          <div className="plan-bar tokens">
            <span className="plan-name">Tokens</span>
            <i className="plan-track" aria-hidden="true"><i style={{ width: `${Math.min(100, (day.used / (day.limit ?? 1)) * 100)}%` }} /></i>
            <span className="plan-text">{short(day.used)} of {short(day.limit ?? 0)} today</span>
          </div>
        )}
      </div>
      <Explain term="plan-limits" />
    </div>
  );
}
