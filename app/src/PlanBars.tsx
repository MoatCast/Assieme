// Plan limits (Paper "Main window: command palette, plan limits"): a bar only near the limit (owner, 19 Dec), one per agent
// kind, the note amber once the limit is reached; the same for Tokens when the team has a daily limit.
import type { Limit } from "./bridge";
import { resetsAt } from "./DailyLimits";
import { tokens as short } from "./format";
import { IconButton } from "./ui";
import "./PlanBars.css";

/** Percent used from which a bar shows. */
const NEAR = 80;

const NAMES: Record<string, string> = { claude: "Claude", codex: "Codex" };

/** "Back at 15:00" today, "Back on Monday" or "Back on 28 Nov" another day. */
const backAt = (s: number) => `Back ${new Date(s * 1000).toDateString() === new Date().toDateString() ? "at" : "on"} ${resetsAt(s)}`;

/** `tokens`: the team's tokens today and its daily limit (spend.tokens, budget.limit); no limit, no bar. Its bar is also the
 *  early warning: it shows from the person's "Warn me at", and at the latest from 80%. */
export default function PlanBars({ limits, tokens }: { limits: Record<string, Limit>; tokens?: { used: number; limit: number | null; /** In percent. */ warnAt?: number | null } | null }) {
  const shown = Object.entries(limits).filter(([, l]) => l.reached || (l.used ?? 0) >= NEAR);
  const day = tokens?.limit && tokens.used * 100 >= tokens.limit * Math.min(tokens.warnAt ?? NEAR, NEAR) ? tokens : null;
  if (!shown.length && !day) return null;
  return (
    <div className="plan-use">
      <div className="plan-bars">
        {shown.map(([kind, l]) => {
          const back = l.resets_at ? backAt(l.resets_at) : "Limit reached";
          return (
            <div key={kind} className={l.reached ? "plan-bar reached" : "plan-bar"}>
              <span className="plan-name">{NAMES[kind] ?? kind}</span>
              <i className="plan-track" aria-hidden="true"><i style={{ width: l.reached ? "100%" : `${Math.min(100, l.used ?? 0)}%` }} /></i>
              <span className="plan-text">{l.reached ? back : `${Math.round(l.used ?? 0)}%${l.resets_at ? ` · resets ${resetsAt(l.resets_at)}` : " used"}`}</span>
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
      <IconButton icon="help" aria-label="About plan limits"
        tip={["Your Claude or ChatGPT plan allows a certain amount of work every few hours. Agents wait when it runs out."]} />
    </div>
  );
}
