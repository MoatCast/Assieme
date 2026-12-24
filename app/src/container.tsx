import { useEffect, useState } from "react";
import { containerBuild, containerOpen, containerStatus, openLink, terminalState, type AgentKind, type ContainerState, type RoleDraft } from "./bridge";
import { errorText } from "./format";
import { Key, TextAction } from "./ui";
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

/** The state of containers under Add agent's switch, Paper "Add agent" › "Container line states". `action` names what is
 *  unavailable meanwhile. onReady: whether an agent can start in one now. onTurnOff: "Turn off the container" beside
 *  "Install Docker Desktop…", the way out when Docker is missing. */
export function ContainerLine({ agent, onReady, onTurnOff, action, pollMs = 3000 }: { agent: AgentKind; onReady?: (ready: boolean) => void; onTurnOff?: () => void; action?: string; pollMs?: number }) {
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
  const unavailable = (why: string, until = "") => <span className="status">{action ? `${why}: ${action} is unavailable${until}` : why}</span>;
  return (
    <div className="sp-container">
      {!state.tool ? (
        <>
          <span>Containers need Docker Desktop, and it isn’t installed on this Mac.{" "}
            {onTurnOff && <><TextAction onClick={onTurnOff}>Turn off the container</TextAction> · </>}
            <TextAction onClick={() => void openLink(GET_DOCKER)}>Install Docker Desktop…</TextAction></span>
          {unavailable("Docker missing", " until Docker is installed or the container is turned off.")}
        </>
      ) : !state.running ? (
        <>
          <span className="actions"><span>{tool} is on this Mac but not running.</span>
            {state.tool === "docker" && <Key size="sm" onClick={() => void act(containerOpen)}>Open Docker</Key>}</span>
          {unavailable(`${tool} not running`)}
        </>
      ) : build ? (
        <>
          <span>Building the container…{action ? ` ${action} is available when this finishes.` : ""}</span>
          <span className="status">{action ? `Building: ${action} is unavailable` : "Building"}</span>
        </>
      ) : !state.image_ready ? (
        <>
          <span className="actions"><span>Uses {tool}. The first time, it downloads and builds the container, about 1.5 GB.</span>
            <Key size="sm" onClick={() => void act(startBuild)}>Download and build</Key></span>
          {unavailable("Not built yet")}
        </>
      ) : (
        <span>Uses {tool}, already on this Mac. Takes a little longer to start.</span>
      )}
      {(error || pollError) && <span className="sp-error">{error || pollError}</span>}
    </div>
  );
}
