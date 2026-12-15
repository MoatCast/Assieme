import { useState } from "react";
import { agentRemove, agentRestart, agentStop, agentWindow } from "./bridge";
import { errorText } from "./format";
import { Key, MenuButton, MenuDivider, MenuItem, Sheet } from "./ui";

/** The panel's ··· menu (Paper "the agent's ··· menu open"). Stop and Remove ask first in a sheet. alone: the menu of the
 *  agent's own window, which has no full size and is its own window already. */
export function AgentPanelMenu({ team, role, full, alone = false, question, onDetails, onFullSize, onChanged, onNote }: {
  team: string;
  role: string;
  full: boolean;
  alone?: boolean;
  /** Its question to the person, if any: the stop sheet says it closes. */
  question?: string | null;
  onDetails: () => void;
  onFullSize: (full: boolean) => void;
  onChanged: () => void;
  /** What happened, for the panel to say: "planner stopped." */
  onNote: (note: { text: string; startAgain?: boolean }) => void;
}) {
  const [asking, setAsking] = useState<"stop" | "remove" | null>(null);
  const [busy, setBusy] = useState(false);
  const fail = (e: unknown) => onNote({ text: errorText(e) });
  const run = async (call: () => Promise<{ ok: boolean; detail: string }>, done: string, startAgain = false) => {
    setBusy(true);
    try {
      const r = await call();
      onNote(r.ok ? { text: done, startAgain } : { text: r.detail });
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
      <MenuButton className="panel-more" align="end" width={330} ariaLabel={`More for ${role}`} label="•••">
        <MenuItem onSelect={onDetails}>Agent details</MenuItem>
        {!alone && <MenuItem onSelect={() => onFullSize(!full)}>{full ? "Show the list" : "Open terminal full size"}</MenuItem>}
        {!alone && <MenuItem onSelect={() => void agentWindow(team, role).catch(fail)}>Open in its own window</MenuItem>}
        <MenuDivider />
        <MenuItem onSelect={() => void run(() => agentRestart(team, role), `${role} is restarting.`)}>
          <span className="more-item"><span>Restart <code>{role}</code></span><small>Stops the current task, then resumes with its memory</small></span>
        </MenuItem>
        <MenuItem onSelect={() => setAsking("stop")}>
          <span className="more-item"><span>Stop <code>{role}</code>…</span><small>Its copy and changes stay, ready to review</small></span>
        </MenuItem>
        <MenuItem onSelect={() => setAsking("remove")}>
          <span className="more-item"><span>Remove <code>{role}</code> from the team…</span><small>Its copy and changes stay</small></span>
        </MenuItem>
      </MenuButton>
      {asking === "stop" && (
        <Sheet title={<>Stop <code>{role}</code>?</>} onClose={() => setAsking(null)}
          actions={<><Key disabled={busy} onClick={() => void run(() => agentStop(team, role), `${role} stopped.`, true)}>Stop <code>{role}</code></Key>
            <Key kind="primary" onClick={() => setAsking(null)}>Keep it running</Key></>}>
          <p>Its copy and changes stay, ready to review.{question ? " Its question to you closes." : ""} The other agents keep working.</p>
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
