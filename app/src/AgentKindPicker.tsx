import { useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { setupStatus, type AgentKind } from "./bridge";
import ConnectSheet from "./ConnectSheet";
import { AGENT_KINDS, kindName } from "./kinds";
import { MenuButton, MenuHeading, MenuItem } from "./ui";
import "./Sheets.css";

/** What the menu says under each kind (Paper "Add agent: choosing which agent"); the others say who makes them. */
const DETAIL: Partial<Record<AgentKind, string>> = {
  codex: "OpenAI: ChatGPT plan, limited on the free plan", antigravity: "Google: free plan available", gemini: "Google: paid key only",
};

/** Which agent runs it, Paper "Add agent: choosing which agent": installed kinds first, the others under "Not on this Mac
 *  yet" with Install….
 *  `label` replaces the button's text ("Claude Code, Opus, High"); `children` are more menu sections between the installed kinds and "Not on this Mac yet". */
export default function AgentKindPicker({ value, installed, label, children, onChange, onInstall }: {
  value: AgentKind;
  installed: Partial<Record<AgentKind, boolean>>;
  label?: string;
  children?: ReactNode;
  onChange: (k: AgentKind) => void;
  onInstall: (k: AgentKind) => void;
}) {
  const here = AGENT_KINDS.filter((k) => installed[k.id]);
  const missing = AGENT_KINDS.filter((k) => !installed[k.id]);
  const [connecting, setConnecting] = useState<{ command?: string } | null>(null);
  // Antigravity's team tools come from Assieme's plugin: until it's in, picking it asks to connect first.
  const choose = async (agent: AgentKind) => {
    if (agent !== "antigravity" || agent === value) return onChange(agent);
    const agy = await setupStatus().then((s) => s.agents.antigravity, () => undefined);
    if (agy?.connected) onChange(agent);
    else setConnecting({ command: agy?.connect_command });
  };
  const text = label ?? kindName(value);

  const caret = (
    <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5" strokeLinecap="round"
      strokeLinejoin="round" aria-hidden="true"><path d="M3 4.5 6 7.5l3-3" /></svg>
  );
  return (
    <>
      <span className="ui-dropdown inline">
      <MenuButton className="ui-dropdown-field" width={360}
        ariaLabel={`Agent: ${kindName(value)}`}
        label={<><span className="value">{text}</span>{caret}</>}>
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
      </MenuButton>
      </span>
      {connecting && createPortal(
        <ConnectSheet command={connecting.command} onClose={() => setConnecting(null)}
          onConnected={() => { setConnecting(null); onChange("antigravity"); }} />, document.body)}
    </>
  );
}
