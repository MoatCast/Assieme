import { useEffect, useRef, useState } from "react";
import { installTools, setupStatus, teamPresets, type AgentKind, type SetupStatus } from "./bridge";
import ChooseAgent from "./ChooseAgent";
import InstallSheet from "./InstallSheet";
import { AGENT_KINDS, kindName } from "./kinds";
import SetupPage from "./SetupPage";
import { Key } from "./ui";
import { useSetupStatus } from "./useSetupStatus";
import type { StageProps } from "./StageSlot";
import { andList, errorText } from "./format";

const folder = (p: string) => p.replace(/\/+$/, "").split("/").pop() || p;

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
export function stageTools(status: SetupStatus | null, busy?: AgentKind | null): StageProps["tools"] {
  const out: StageProps["tools"] = {};
  for (const [k, a] of Object.entries(status?.agents ?? {}) as [AgentKind, { installed: boolean; signed_in: boolean }][])
    out[k] = busy === k ? "installing" : !a.installed ? "missing" : a.signed_in ? "signed_in" : "signin";
  return out;
}

/** Paper 2 "Ready check": one checklist of Apple's developer tools, coding agents and projects. A gap never blocks:
 *  Continue is always there, and Assieme checks again before the team starts. */
export default function ReadyCheck({ onContinue, onBack, onCancel, active = true }: { onContinue: () => void; onBack: () => void; onCancel?: () => void; active?: boolean }) {
  const { status, error } = useSetupStatus(active);
  const [projects, setProjects] = useState<string[] | null>(null);
  const [sheet, setSheet] = useState<Sheet>(null);
  const [asked, setAsked] = useState(false); // Apple's installer was opened
  const [toolsError, setToolsError] = useState("");
  const offered = useRef(false);
  useEffect(() => { teamPresets().then((p) => setProjects(p.recent ?? []), () => setProjects([])); }, []);

  const agents = status?.agents ?? {};
  const installed = (k: AgentKind) => !!agents[k]?.installed;
  const ready = (k: AgentKind) => installed(k) && !!agents[k]?.signed_in;
  const readyNames = AGENT_KINDS.filter((a) => ready(a.id)).map((a) => a.name);
  // Claude Code always has a row; the others appear once they are installed.
  const rows = AGENT_KINDS.filter((a) => a.id === "claude" || installed(a.id));

  // With no coding agent on this Mac the choice opens by itself, once (Paper 2a); Not now leaves it closed.
  useEffect(() => {
    if (status && !offered.current && !AGENT_KINDS.some((a) => status.agents[a.id]?.installed)) {
      offered.current = true;
      setSheet({ kind: "choose", initial: "claude" });
    }
  }, [status]);

  const openTools = () => {
    setToolsError("");
    setAsked(true);
    installTools().catch((e) => setToolsError(errorText(e)));
  };
  const git = status?.git;
  const row = (key: string, ok: boolean | null, name: React.ReactNode, what: React.ReactNode, act?: React.ReactNode) => (
    <div role="listitem" className={`ready-row${ok ? " ok" : ""}`} key={key} data-testid={`ready-${key}`}>
      <div className="mark" aria-hidden="true">{ok ? "✓" : "○"}</div>
      <div className="text"><div className="name">{name}</div><div className="what">{what}</div></div>
      <div className="act">{act}</div>
    </div>
  );
  const required = (s: string) => <>{"  "}<small>{s}</small></>;

  return (
    <>
      <SetupPage stage={{ step: "ready", git: !!git, tools: stageTools(status, sheet?.kind === "flow" ? sheet.agent : null) }} onBack={onBack} onCancel={onCancel}
        position="2 of 3 · This Mac" bodyClass="setup-body" inert={!!sheet}
        footer={<div className="keys" style={{ marginLeft: "auto" }}><Key kind="primary" onClick={onContinue}>Continue</Key></div>}>
        <div className="setup-head">
          <h1 className="setup-title">What Assieme found on this Mac</h1>
          <p className="setup-lede">A team needs Apple’s developer tools, one coding agent and a project. You can continue now. Assieme checks any missing item again before the team starts. You can also run Ready check in Settings › General.</p>
        </div>
        {error && !status ? (
          <p className="ready-error" role="alert">Couldn’t check this Mac: {error}</p>
        ) : !status ? (
          <p className="setup-lede" role="status">Checking this Mac…</p>
        ) : (
          <div className="ready-list" role="list">
            {row("tools", !!git, <>Apple’s developer tools{required("Required")}</>,
              git ? "Installed" : asked ? "Waiting for Apple’s installer. Finish in its window; this updates by itself." : "Not installed",
              !git && <Key size="sm" onClick={openTools}>{asked ? "Open again" : "Install"}</Key>)}
            {rows.map((a) => {
              const isClaude = a.id === "claude";
              const other = readyNames.filter((n) => n !== a.name)[0];
              const what = !installed(a.id) ? "Not installed"
                : ready(a.id) ? "Installed and signed in"
                : isClaude ? "Installed, sign-in needed"
                : `Installed, not signed in.${other ? ` Optional: ${other} is enough to start.` : ""}`;
              return row(a.id, ready(a.id), <>{a.name}{isClaude && required("Required (one coding agent)")}</>, what,
                !installed(a.id) ? <Key size="sm" onClick={() => setSheet({ kind: "choose", initial: a.id })}>Install</Key>
                  : !ready(a.id) && <Key size="sm" onClick={() => setSheet({ kind: "flow", agent: a.id, start: "signin" })}>Sign in</Key>);
            })}
            {row("projects", !!projects?.length,
              projects?.length ? `${projects.length} project${projects.length > 1 ? "s" : ""} with saved versions` : "A project",
              projects?.length ? `${andList(projects.slice(0, 3).map(folder))}, from your recent work` : "Chosen with the task")}
          </div>
        )}
        {toolsError && <p className="ready-error" role="alert">{toolsError}</p>}
      </SetupPage>
      {sheet?.kind === "choose" && (
        <ChooseAgent initial={sheet.initial} onClose={() => setSheet(null)}
          onInstall={(agent) => setSheet({ kind: "flow", agent, start: "install", confirmed: true })} />
      )}
      {sheet?.kind === "flow" && (
        <InstallSheet key={`${sheet.agent}-${sheet.start}`} agent={sheet.agent} start={sheet.start} confirmed={sheet.confirmed} status={status}
          onClose={() => setSheet(null)} onChoose={() => setSheet({ kind: "choose", initial: sheet.agent === "claude" ? "codex" : "claude" })} />
      )}
    </>
  );
}
