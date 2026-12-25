import { useState, type ReactNode } from "react";
import { agentRemove, agentRestart, agentStop, agentWindow } from "./bridge";
import { errorText } from "./format";
import { isFullKind } from "./kinds";
import { tickStep } from "./GettingStarted";
import { Key, MenuButton, MenuDivider, MenuItem, Sheet } from "./ui";

/** Paper IconButton "more" that opens a menu, drawn here because the menu's own button carries it. */
export const MoreMenu = ({ label, disabled, children }: { label: string; disabled?: boolean; children: ReactNode }) => (
  <MenuButton className="ui-icon-button panel-more" align="end" ariaLabel={label} label={MORE} buttonProps={{ disabled }}>{children}</MenuButton>
);
/** A stopped team's second choice, in its ··· menu (Paper "Recent teams"). */
export const StartFresh = ({ onSelect }: { onSelect: () => void }) => (
  <MenuItem detail="The same team and task, with new conversations" onSelect={onSelect}>Start fresh</MenuItem>
);
const MORE = (
  <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><circle cx="3" cy="8" r="1.5" /><circle cx="8" cy="8" r="1.5" /><circle cx="13" cy="8" r="1.5" /></svg>
);

/** Said until the panel itself shows the agent as stopped. */
export const stoppedNote = (role: string) => `${role} stopped.`;

/** The panel's ··· menu (Paper "the agent's ··· menu open"). Stop and Remove ask first in a sheet. alone: the menu of the
 *  agent's own window, which has no full size and is its own window already. */
export function AgentPanelMenu({ team, role, agent, full, alone = false, only = false, question, holds, onDetails, onFullSize, onChanged, onNote }: {
  team: string;
  role: string;
  agent: string;
  full: boolean;
  alone?: boolean;
  /** No other agent of the team runs: the stop sheet names none. */
  only?: boolean;
  /** Its question to the person, if any: the stop sheet says it stays. */
  question?: string | null;
  /** The title of the Board card that waits for that answer. */
  holds?: string;
  onDetails: () => void;
  onFullSize: (full: boolean) => void;
  onChanged: () => void;
  /** What happened, for the panel to say: "planner stopped." */
  onNote: (note: string) => void;
}) {
  const [asking, setAsking] = useState<"stop" | "remove" | null>(null);
  const [busy, setBusy] = useState(false);
  const fail = (e: unknown) => onNote(errorText(e));
  const run = async (call: () => Promise<{ ok: boolean; detail: string }>, done: string) => {
    setBusy(true);
    try {
      const r = await call();
      onNote(r.ok ? done : r.detail);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
      setAsking(null);
      onChanged();
    }
  };
  return (
    <>
      <MoreMenu label={`More for ${role}`}>
        <MenuItem onSelect={onDetails}>Agent details</MenuItem>
        {!alone && <MenuItem onSelect={() => onFullSize(!full)}>{full ? "Show the list" : "Open terminal full size"}</MenuItem>}
        {!alone && <MenuItem onSelect={() => void agentWindow(team, role).then(() => tickStep("agent_window"), fail)}>Open in its own window</MenuItem>}
        <MenuDivider />
        <MenuItem detail={isFullKind(agent) ? "Stops the current task and its background commands, then resumes with its memory" : "Stops the current task and its background commands, then starts a new conversation in the same copy"} onSelect={() => void run(() => agentRestart(team, role), `${role} is restarting.`)}>
          Restart <code>{role}</code>
        </MenuItem>
        <MenuItem detail="Its copy and changes stay, ready to review" onSelect={() => setAsking("stop")}>Stop <code>{role}</code>…</MenuItem>
        <MenuItem detail="Its copy and changes stay" onSelect={() => setAsking("remove")}>Remove <code>{role}</code> from the team…</MenuItem>
      </MoreMenu>
      {asking === "stop" && (
        <Sheet title={<>Stop <code>{role}</code>?</>} onClose={() => setAsking(null)}
          actions={<><Key disabled={busy} onClick={() => void run(() => agentStop(team, role), stoppedNote(role))}>Stop <code>{role}</code></Key>
            <Key kind="primary" onClick={() => setAsking(null)}>Keep it running</Key></>}>
          <p>Its copy and changes stay, ready to review.{question && <> Its question stays until you bring <code>{role}</code> back{holds && `, and “${holds}” is not handed out`}.</>}{!only && " The other agents keep working."}</p>
        </Sheet>
      )}
      {asking === "remove" && (
        <Sheet title={<>Remove <code>{role}</code> from the team?</>} onClose={() => setAsking(null)}
          actions={<><Key disabled={busy} onClick={() => void run(() => agentRemove(team, role), `${role} was removed from the team.`)}>Remove</Key>
            <Key kind="primary" onClick={() => setAsking(null)}>Keep it</Key></>}>
          <p>Its copy and changes stay.</p>
        </Sheet>
      )}
    </>
  );
}
