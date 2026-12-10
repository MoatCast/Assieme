import { useEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { containerBuild, containerOpen, containerStatus, openLink, setupStatus, terminalState, type AgentKind, type ContainerState } from "./bridge";
import ConnectSheet from "./ConnectSheet";
import { AGENT_KINDS, kindName } from "./kinds";
import { Key, MenuButton, MenuDivider, MenuHeading, MenuItem, TextAction } from "./ui";
import "./Sheets.css";
import "./AgentMenu.css";

const GET_DOCKER = "https://docs.docker.com/desktop/setup/install/mac-install/";
const toolName = (t: ContainerState["tool"]) => (t === "container" ? "Apple’s container tool" : "Docker");

export const Box = () => (
  <svg width="13" height="13" viewBox="0 0 14 14" aria-label="In a container" role="img">
    <path d="M7 1.8l4.7 2.6v5.2L7 12.2 2.3 9.6V4.4L7 1.8zM2.5 4.5L7 7l4.5-2.5M7 7v5" fill="none"
      stroke="var(--color-text-mute)" strokeWidth="1.2" strokeLinejoin="round" />
  </svg>
);

/** What the menu says beside each kind (Paper "Add agent: choosing which agent"); Claude Code has none. */
const HINT: Partial<Record<AgentKind, string>> = {
  claude: "", codex: "OpenAI: ChatGPT plan, limited on the free plan", antigravity: "Google: free plan available", gemini: "Google: paid key only",
};

/** Which agent runs it, Paper "Add agent: choosing which agent" and New team's agent pills: installed kinds
 *  first, the others under "Not on this Mac yet" with Install…. New team's pill also holds "Run sealed off".
 *  `label` replaces the button's text ("Claude Code, Opus, High"); `children` are more menu sections below the kinds. */
export default function AgentMenu({ value, installed, look, container, team, label, children, onChange, onInstall }: {
  value: AgentKind;
  installed: Partial<Record<AgentKind, boolean>>;
  look: "pill" | "field";
  /** Only New team's pill offers the container here; Add agent has its own switch. */
  container?: boolean;
  team?: string;
  label?: string;
  children?: ReactNode;
  onChange: (c: { agent?: AgentKind; container?: boolean }) => void;
  onInstall: (k: AgentKind) => void;
}) {
  const here = AGENT_KINDS.filter((k) => installed[k.id]);
  const missing = AGENT_KINDS.filter((k) => !installed[k.id]);
  const [connecting, setConnecting] = useState(false);
  // Antigravity's team tools come from Assieme's plugin: until it's in, picking it asks to connect first.
  const choose = async (agent: AgentKind) => {
    if (agent !== "antigravity" || agent === value) return onChange({ agent });
    const connected = await setupStatus().then((s) => !!s.agents.antigravity?.connected, () => false);
    if (connected) onChange({ agent });
    else setConnecting(true);
  };
  const text = label ?? kindName(value);

  return (
    <>
      <MenuButton className={`sp-pick ${look === "field" ? "sp-field" : "pill"}`} width={look === "field" ? 352 : undefined}
        ariaLabel={`Agent: ${kindName(value)}${container ? ", in a container" : ""}`}
        label={<><span className="name">{text}</span>{look === "pill" && container && <Box />}<span className="caret" aria-hidden="true">▾</span></>}>
        <MenuHeading>Coding agent</MenuHeading>
        {here.map((k) => (
          <MenuItem key={k.id} checked={k.id === value} hint={HINT[k.id] ?? k.maker} onSelect={() => void choose(k.id)}>{k.name}</MenuItem>
        ))}
        {missing.length > 0 && (
          <>
            <MenuDivider />
            <MenuHeading>Not on this Mac yet</MenuHeading>
            {missing.map((k) => (
              <MenuItem key={k.id} hint={<u>Install…</u>} onSelect={() => onInstall(k.id)}>{k.name}</MenuItem>
            ))}
          </>
        )}
        {look === "pill" && (
          <>
            <MenuDivider />
            <button type="button" role="menuitemcheckbox" aria-checked={!!container} tabIndex={-1} className="ui-menu-item sealed"
              onClick={() => onChange({ container: !container })}>
              <span className="check" aria-hidden="true">{container ? "✓" : ""}</span>
              <span className="label">Run sealed off<small>Sees only its copy of {team || "the project"}. Uses Docker.</small></span>
            </button>
          </>
        )}
        {children}
      </MenuButton>
      {connecting && createPortal(
        <ConnectSheet onClose={() => setConnecting(false)}
          onConnected={() => { setConnecting(false); onChange({ agent: "antigravity" }); }} />, document.body)}
    </>
  );
}

/** The state of containers under Add agent's switch, Paper "Add agent" › "Container line states". `action` names what is
 *  unavailable meanwhile. onReady: whether an agent can start in one now. */
export function ContainerLine({ agent, onReady, action, pollMs = 3000 }: { agent: AgentKind; onReady?: (ready: boolean) => void; action?: string; pollMs?: number }) {
  const [state, setState] = useState<ContainerState | null>(null);
  const [build, setBuild] = useState<string | null>(null); // the build terminal while it runs
  const [error, setError] = useState("");
  const ready = !!state?.running && state.image_ready;
  useEffect(() => { onReady?.(ready); }, [ready]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      try {
        const s = await containerStatus(agent);
        if (stopped) return;
        setState(s);
        if (build && (s.image_ready || (await terminalState(build)) === "finished")) {
          if (!s.image_ready) setError("The build didn’t finish. Its terminal shows why; try again.");
          setBuild(null);
        }
      } catch (e) {
        if (!stopped) setError(e instanceof Error ? e.message : String(e));
      }
      if (!stopped) timer = setTimeout(poll, pollMs);
    };
    void poll();
    return () => { stopped = true; clearTimeout(timer); };
  }, [agent, build, pollMs]);

  const act = async (f: () => Promise<unknown>) => {
    setError("");
    try { await f(); } catch (e) { setError(e instanceof Error ? e.message : String(e)); }
  };

  if (!state) return null;
  const tool = toolName(state.tool);
  const unavailable = (why: string) => <span className="status">{action ? `${why}: ${action} is unavailable` : why}</span>;
  return (
    <div className="container-line sp-container">
      {!state.tool ? (
        <>
          <span>Containers need Docker, and it isn’t on this Mac.{" "}
            <TextAction onClick={() => void openLink(GET_DOCKER)}>How to get Docker</TextAction></span>
          {unavailable("Docker missing")}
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
            <Key size="sm" onClick={() => void act(async () => setBuild((await containerBuild(agent)).address))}>Download and build</Key></span>
          {unavailable("Not built yet")}
        </>
      ) : (
        <span>Uses {tool}, already on this Mac. Takes a little longer to start.</span>
      )}
      {error && <span className="sp-error">{error}</span>}
    </div>
  );
}
