// "+ New instruction" (Paper "Main window", the "new instruction" frames): names each way to reach the team and when
// to use it. Every item opens a place that exists; nothing is sent from the menu.
import type { Pane, TeamMap } from "./bridge";
import { isGroup, type ListModel, type Row } from "./listModel";
import { MenuButton, MenuDivider, MenuItem } from "./ui";
import "./NewInstruction.css";

/** An agent in the words of the list of agents. */
function state(p: Pane, model: ListModel) {
  const find = (items: ListModel["working"]) => items.flatMap((x): Row[] => (isGroup(x) ? x.rows : [x])).find((r) => r.role === p.role);
  if (find(model.needs)) return "Needs you";
  if (find(model.paused)) return "Paused";
  if (p.state === "exited") return "Stopped";
  const working = find(model.working);
  if (!working) return find(model.done)?.review ? "To review" : "Finished";
  // resting, at a limit or being helped: the Working list says which, and "Working" would not be true
  return working.dot === "working" && working.pose === "working" ? "Working" : working.line;
}

/** No terminal of its own to type in. */
const cannotTell = (p: Pane) => !p.live || p.state === "exited" || p.reachable === false;

export default function NewInstruction({ map, model, onMessage, onNewTask, onOtherApps }: {
  map: TeamMap;
  model: ListModel;
  /** Open `role`'s page with typing in its terminal, or at its question. */
  onMessage: (role: string) => void;
  onNewTask: () => void;
  onOtherApps: () => void;
}) {
  if (map.found && !map.run_by_assieme) return null; // Assieme only watches it
  const off = model.stopped || !!model.failed || model.stale || !map.panes.some((p) => p.live && p.state !== "exited");
  const planner = map.panes.find((p) => p.kind === "planner");
  const needs = (p: Pane) => (state(p, model) === "Needs you" ? "Needs you" : undefined);
  const gone = (p: Pane) => cannotTell(p) && p.state !== "asking";
  return (
    <span className="new-instruction">
      <MenuButton className="ui-key ui-key-secondary ui-key-sm" label="+ New instruction" buttonProps={{ disabled: off }} align="end" width={360}>
        {planner && (
          <MenuItem strong disabled={gone(planner)} needs={needs(planner)} onSelect={() => onMessage(planner.role)}
            detail={planner.state === "asking" ? `${planner.role} is waiting for your answer. This opens its question.`
              : gone(planner) ? "Can’t get messages."
              : `For work that needs several agents. ${planner.role} splits it up and hands it out.`}>
            Ask {planner.role}
          </MenuItem>
        )}
        <MenuItem strong onSelect={onNewTask}
          detail="For new work for one agent. In the notes, you can ask another agent to check it.">Add a Board task…</MenuItem>
        <MenuItem strong detail="For a question, or a change to its current work. It goes straight to the agent’s terminal."
          submenu={map.panes.map((p) => (
            <MenuItem key={p.role} mono disabled={gone(p)} needs={needs(p)} hint={needs(p) ? undefined : state(p, model)}
              detail={p.state === "asking" ? "Opens its question." : gone(p) ? "Can’t get messages." : undefined}
              onSelect={() => onMessage(p.role)}>
              {p.role}
            </MenuItem>
          ))}>
          Message an agent
        </MenuItem>
        <MenuDivider />
        <MenuItem strong onSelect={onOtherApps}
          detail="For running the whole team from a Claude Code or Codex session you already use.">Use Claude Code or Codex…</MenuItem>
      </MenuButton>
    </span>
  );
}
