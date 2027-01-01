import { useEffect, useState } from "react";
import { containerBuild, containerOpen, containerStatus, openLink, terminalState, type AgentKind, type ContainerState, type RoleDraft } from "./bridge";
import { errorText } from "./format";
import { Spinner, TextAction } from "./ui";
import { usePoll } from "./usePoll";
import "./Sheets.css";

/** Containers for agents that run sealed off: where to get Docker, whether it is here, and the line that says so. */
export const GET_DOCKER = "https://docs.docker.com/desktop/setup/install/mac-install/";
export const toolName = (t: ContainerState["tool"]) => (t === "container" ? "Apple’s container tool" : "Docker");

/** Whether Docker Desktop (or Apple's container tool) is on this Mac, for agents that run in a container. */
export function useContainer(on: boolean, agent: RoleDraft["agent"]) {
  const [state, setState] = useState<ContainerState | null>(null);
  useEffect(() => {
    if (!on) return setState(null);
    let gone = false;
    Promise.resolve(containerStatus(agent)).then((s) => { if (!gone) setState(s ?? null); }, () => {});
    return () => { gone = true; };
  }, [on, agent]);
  return state;
}

/** The build terminal of each coding agent's container while it runs: the build goes on when its line closes. */
const builds = new Map<AgentKind, string>();

/** The one line under Add agent's container switch while it is on, Paper "Add agent": what the container still needs, or
 *  what it keeps the agent to, with the way to go on. onReady: whether an agent can start in one now. */
export function ContainerLine({ agent, many = false, onReady, pollMs = 3000 }: { agent: AgentKind; many?: boolean; onReady?: (ready: boolean) => void; pollMs?: number }) {
  const [state, setState] = useState<ContainerState | null>(null);
  const [build, setBuild] = useState(() => builds.get(agent) ?? null); // the build terminal while it runs
  const [error, setError] = useState("");
  const [pollError, setPollError] = useState(""); // of the last check: gone once one succeeds
  const ready = !!state?.running && state.image_ready;
  useEffect(() => { onReady?.(ready); }, [ready]); // eslint-disable-line react-hooks/exhaustive-deps

  usePoll(async (live) => {
    try {
      // the terminal first: once it has finished, a container that isn't there was not built
      const finished = !!build && (await terminalState(build)) === "finished";
      const s = await containerStatus(agent);
      if (!live()) return;
      setState(s);
      if (build && (s.image_ready || finished)) {
        if (!s.image_ready) setError("The build didn’t finish. Its terminal shows why; try again.");
        builds.delete(agent);
        setBuild(null);
      }
      setPollError("");
    } catch (e) {
      if (live()) setPollError(errorText(e));
    }
  }, pollMs, [agent, build]);

  const act = async (f: () => Promise<unknown>) => {
    setError("");
    try { await f(); } catch (e) { setError(errorText(e)); }
  };

  const startBuild = async () => {
    const { address } = await containerBuild(agent);
    builds.set(agent, address);
    setBuild(address);
  };

  if (!state) return null;
  const tool = toolName(state.tool);
  const key = (label: string, onClick: () => void) => <TextAction size="sm" align="end" onClick={onClick}>{label}</TextAction>;
  const [line, action] = !state.tool ? ["Needs Docker Desktop, about 1.5 GB.", key("Install…", () => void openLink(GET_DOCKER))]
    : !state.running ? [`${tool} isn’t running.`, state.tool === "docker" && key("Open Docker", () => void act(containerOpen))]
    : build ? [<><Spinner label={null} /> Building the container…</>]
    : !state.image_ready ? ["Downloads and builds once, about 1.5 GB.", key("Download and build", () => void act(startBuild))]
    : [many ? "On: they can read only their copies." : "On: it can read only its copy."];
  return (
    <div className="sp-container">
      <div><span>{line}</span>{action}</div>
      {(error || pollError) && <span className="sp-error">{error || pollError}</span>}
    </div>
  );
}
