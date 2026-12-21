import { useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { setupStatus, type AgentKind } from "./bridge";
import ConnectSheet from "./ConnectSheet";
import { AGENT_KINDS, kindName } from "./kinds";
import { MenuButton, MenuDivider, MenuHeading, MenuItem, StatusMark } from "./ui";
import "./Sheets.css";
import "./AgentKindPicker.css";


export const Box = () => (
  <svg width="13" height="13" viewBox="0 0 14 14" aria-label="In a container" role="img">
    <path d="M7 1.8l4.7 2.6v5.2L7 12.2 2.3 9.6V4.4L7 1.8zM2.5 4.5L7 7l4.5-2.5M7 7v5" fill="none"
      stroke="var(--color-text-mute)" strokeWidth="1.2" strokeLinejoin="round" />
  </svg>
);

/** What the menu says under each kind (Paper "Add agent: choosing which agent"); the others say who makes them. */
const DETAIL: Partial<Record<AgentKind, string>> = {
  codex: "OpenAI: ChatGPT plan, limited on the free plan", antigravity: "Google: free plan available", gemini: "Google: paid key only",
};

/** Which agent runs it, Paper "Add agent: choosing which agent" and New team's agent pills: installed kinds
 *  first, the others under "Not on this Mac yet" with Install…. New team's pill also holds "Run sealed off".
 *  `label` replaces the button's text ("Claude Code, Opus, High"); `children` are more menu sections between the installed kinds and "Not on this Mac yet". */
export default function AgentKindPicker({ value, installed, look, container, team, label, children, onChange, onInstall }: {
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
  const [connecting, setConnecting] = useState<{ command?: string } | null>(null);
  // Antigravity's team tools come from Assieme's plugin: until it's in, picking it asks to connect first.
  const choose = async (agent: AgentKind) => {
    if (agent !== "antigravity" || agent === value) return onChange({ agent });
    const agy = await setupStatus().then((s) => s.agents.antigravity, () => undefined);
    if (agy?.connected) onChange({ agent });
    else setConnecting({ command: agy?.connect_command });
  };
  const text = label ?? kindName(value);

  const caret = (
    <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5" strokeLinecap="round"
      strokeLinejoin="round" aria-hidden="true"><path d="M3 4.5 6 7.5l3-3" /></svg>
  );
  return (
    <>
      <span className={look === "field" ? "ui-dropdown inline" : undefined}>
      <MenuButton className={look === "field" ? "ui-dropdown-field" : "sp-pick pill"} width={look === "field" ? 360 : undefined}
        ariaLabel={`Agent: ${kindName(value)}${container ? ", in a container" : ""}`}
        label={<><span className={look === "field" ? "value" : "name"}>{text}</span>{look === "pill" && container && <Box />}{caret}</>}>
        <MenuHeading>Coding agent</MenuHeading>
        {here.map((k) => (
          <MenuItem key={k.id} checked={k.id === value} detail={DETAIL[k.id] ?? k.maker} onSelect={() => void choose(k.id)}>{k.name}</MenuItem>
        ))}
        {children}
        {missing.length > 0 && (
          <>
            <MenuHeading>Not on this Mac yet</MenuHeading>
            {missing.map((k) => (
              <MenuItem key={k.id} hint="Install…" onSelect={() => onInstall(k.id)}>{k.name}</MenuItem>
            ))}
          </>
        )}
        {look === "pill" && (
          <>
            <MenuDivider />
            <button type="button" role="menuitemcheckbox" aria-checked={!!container} tabIndex={-1} className="ui-menu-item sealed"
              onClick={() => onChange({ container: !container })}>
              <span className="check" aria-hidden="true">{container && <StatusMark state="done" />}</span>
              <span className="label">Run sealed off<small>Sees only its copy of {team || "the project"}. Uses Docker.</small></span>
            </button>
          </>
        )}
      </MenuButton>
      </span>
      {connecting && createPortal(
        <ConnectSheet command={connecting.command} onClose={() => setConnecting(null)}
          onConnected={() => { setConnecting(null); onChange({ agent: "antigravity" }); }} />, document.body)}
    </>
  );
}
