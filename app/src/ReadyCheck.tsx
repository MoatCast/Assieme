import { useEffect, useState } from "react";
import { installTools, projectsList, setupStatus, teamPresets, type AgentKind, type SetupStatus } from "./bridge";
import ChooseAgent from "./ChooseAgent";
import InstallSheet from "./InstallSheet";
import { AGENT_KINDS, kindName } from "./kinds";
import SetupPage from "./SetupPage";
import { CheckRow, Key } from "./ui";
import { useSetupStatus } from "./useSetupStatus";
import type { StageProps } from "./StageSlot";
import type { ToolState } from "./setupScene";
import { motionOn } from "./motion";
import { andList, errorText } from "./format";

type Sheet = { kind: "choose"; initial: AgentKind } | { kind: "flow"; agent: AgentKind; start: "install" | "signin"; confirmed?: boolean } | null;

/** Ready check: Apple's developer tools, coding agents, projects. Settings › General runs it too. */
export type ReadyRow = { id: "tools" | "agents" | "projects"; state: "ok" | "bad" | "warn"; text: string; detail: string;
  /** agents: the kind to Sign in to, when one is installed but not signed in. */
  signin?: AgentKind | null };
export async function readyCheck(): Promise<{ rows: ReadyRow[] }> {
  const [st, presets] = await Promise.all([setupStatus(), teamPresets().catch(() => null)]);
  const kinds = Object.entries(st.agents) as [AgentKind, { installed: boolean; signed_in: boolean }][];
  const ready = kinds.filter(([, a]) => a.installed && a.signed_in).map(([k]) => kindName(k));
  const signin = kinds.find(([, a]) => a.installed && !a.signed_in)?.[0] ?? null;
  const projects = presets?.recent ?? [];
  return { rows: [
    st.git ? { id: "tools", state: "ok", text: "Apple’s developer tools installed", detail: "" }
      : { id: "tools", state: "bad", text: "Apple’s developer tools", detail: "Required" },
    ready.length ? { id: "agents", state: "ok", text: `${ready.join(", ")} ready`, detail: "", signin }
      : { id: "agents", state: signin ? "warn" : "bad", text: signin ? `Sign in to ${kindName(signin)}` : "A coding agent",
          detail: "Required", signin },
    projects.length ? { id: "projects", state: "ok", text: `${projects.length} project${projects.length > 1 ? "s" : ""}`, detail: "" }
      : { id: "projects", state: "warn", text: "A project", detail: "Chosen with the task" },
  ] };
}

/** What the setup stage should draw for this status. */
export function stageTools(status: SetupStatus | null): StageProps["tools"] {
  const out: StageProps["tools"] = {};
  for (const [k, a] of Object.entries(status?.agents ?? {}) as [AgentKind, { installed: boolean; signed_in: boolean }][])
    out[k] = !a.installed ? "missing" : a.signed_in ? "signed_in" : "signin";
  return out;
}

const CHECK_MS = 300;
/** How many rows have their answer: the marks come one after another, so the list reads as a check. All at once without motion. */
function useChecked(ready: boolean, first: boolean) {
  const [n, setN] = useState(() => (first && motionOn() ? 0 : Infinity));
  useEffect(() => {
    if (!ready || n > 12) return;
    const t = setTimeout(() => setN(n + 1), CHECK_MS);
    return () => clearTimeout(t);
  }, [ready, n]);
  return n;
}

/** Paper 2 "Ready check": Apple's developer tools, coding agents and git projects, one two-line row each. A gap never
 *  blocks, except that a team needs a coding agent: with none installed Continue stays off until one is. */
export default function ReadyCheck({ onContinue, onBack, onCancel, active = true, first = false }: {
  /** It follows Welcome: the rows show their checks one after another. */
  first?: boolean; onContinue: () => void; onBack: () => void; onCancel?: () => void; active?: boolean }) {
  const { status, error } = useSetupStatus(active);
  const [projects, setProjects] = useState<string[] | null>(null);
  const [sheet, setSheet] = useState<Sheet>(null);
  const [signing, setSigning] = useState<ToolState>("signing-in"); // how the open sheet's sign-in stands
  const checked = useChecked(!!status, first);
  const [asked, setAsked] = useState(false); // Apple's installer was opened
  const [toolsError, setToolsError] = useState("");
  useEffect(() => {
    projectsList().then((r) => setProjects(r.projects.filter((p) => p.git).map((p) => p.name)), () => setProjects([]));
  }, []);

  const agents = status?.agents ?? {};
  const installed = (k: AgentKind) => !!agents[k]?.installed;
  const ready = (k: AgentKind) => installed(k) && !!agents[k]?.signed_in;
  const readyNames = AGENT_KINDS.filter((a) => ready(a.id)).map((a) => a.name);
  const rows = AGENT_KINDS.filter((a) => installed(a.id));
  const none = !!status && !rows.length; // no coding agent on this Mac: Continue waits for one
  const signedOut = !!status && !none && !readyNames.length; // Sign in is then the ivory key, and Continue still goes on

  const openTools = () => {
    setToolsError("");
    setAsked(true);
    installTools().catch((e) => setToolsError(errorText(e)));
  };
  const git = status?.git;
  let at = 0;
  const row = (key: string, state: "done" | "warn" | "pending", title: string, detail: string, act?: React.ReactNode) => {
    const known = at++ < checked;
    return (
      <div role="listitem" className="ready-row" key={key} data-testid={`ready-${key}`}>
        <CheckRow state={known ? state : "running"} twoLine detail={known ? detail : "Checking…"}>{title}</CheckRow>
        <div className="act">{known && act}</div>
      </div>
    );
  };
  const choose = () => setSheet({ kind: "choose", initial: "claude" });

  return (
    <>
      <SetupPage step="mac" stage={{ step: "ready", tools: stageTools(status), signin: sheet?.kind === "flow" ? { kind: sheet.agent, state: signing } : null }} onBack={onBack} onCancel={onCancel}
        position="2 of 4 · This Mac" bodyClass="setup-body" inert={!!sheet} refocus={status ? (none ? "choose" : signedOut ? "signin" : "continue") + (at <= checked) : "loading"}>
        <div className="setup-head ready-head">
          <h1 className="setup-title">What Assieme found on this Mac</h1>
          <p className="setup-lede">A team needs Apple’s developer tools, one coding agent and a project.</p>
        </div>
        {error && !status ? (
          <p className="ready-error" role="alert">Couldn’t check this Mac: {error}</p>
        ) : !status ? (
          <p className="setup-lede" role="status">Checking this Mac…</p>
        ) : (
          <div className="ready-list" role="list">
            {row("tools", git ? "done" : "warn", "Apple’s developer tools",
              git ? "Installed" : asked ? "Waiting for Apple’s installer. Finish in its window; this updates by itself." : "Not installed",
              !git && <Key size="sm" onClick={openTools}>{asked ? "Open again" : "Install"}</Key>)}
            {none && row("agent", "warn", "Coding agent", "None installed. A team needs one, such as Claude Code or Codex.",
              <Key kind="primary" size="sm" onClick={choose}>Choose a coding agent…</Key>)}
            {rows.map((a) => {
              // Antigravity can't be asked whether it is signed in, so it is no reason to skip another sign-in
              const other = readyNames.filter((n) => n !== a.name && n !== kindName("antigravity"))[0];
              const detail = ready(a.id) ? "Installed and signed in"
                : other ? `Installed, not signed in. Optional: ${other} is enough to start.`
                : "Installed, sign-in needed";
              return row(a.id, ready(a.id) ? "done" : other ? "pending" : "warn", a.name, detail,
                !ready(a.id) && <Key size="sm" kind={signedOut && a === rows[0] ? "primary" : "secondary"} onClick={() => setSheet({ kind: "flow", agent: a.id, start: "signin" })}>Sign in</Key>);
            })}
            {row("projects", projects?.length ? "done" : "pending",
              projects?.length ? `${projects.length} git project${projects.length > 1 ? "s" : ""}` : "A project",
              projects?.length ? (projects.length > 3 ? `${projects.slice(0, 3).join(", ")} and ${projects.length - 3} more` : andList(projects))
                : "Chosen with the task")}
          </div>
        )}
        {toolsError && <p className="ready-error" role="alert">{toolsError}</p>}
        <div className="ready-go">
          <Key kind={none || signedOut ? "secondary" : "primary"} disabled={none} onClick={onContinue}>Continue</Key>
          {none && <p>Continue needs a coding agent. Choose one above; Assieme installs it only when you say so.</p>}
        </div>
      </SetupPage>
      {sheet?.kind === "choose" && (
        <ChooseAgent initial={sheet.initial} onClose={() => setSheet(null)} signin={(k) => installed(k) && !ready(k)}
          onSignIn={(agent) => setSheet({ kind: "flow", agent, start: "signin" })}
          onInstall={(agent) => setSheet({ kind: "flow", agent, start: "install", confirmed: true })} />
      )}
      {sheet?.kind === "flow" && (
        <InstallSheet key={`${sheet.agent}-${sheet.start}`} agent={sheet.agent} start={sheet.start} confirmed={sheet.confirmed} status={status} onStage={setSigning}
          onClose={() => setSheet(null)} onChoose={() => setSheet({ kind: "choose", initial: sheet.agent === "claude" ? "codex" : "claude" })} />
      )}
    </>
  );
}
