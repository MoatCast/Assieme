import { useEffect, useState, type ReactNode } from "react";
import { installTools, projectsList, setupStatus, teamPresets, type AgentKind, type SetupStatus } from "./bridge";
import ChooseAgent from "./ChooseAgent";
import InstallSheet from "./InstallSheet";
import { AGENT_KINDS, kindName } from "./kinds";
import SetupPage from "./SetupPage";
import { CheckRow, Key, Tooltip, type Check } from "./ui";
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

type Line = { id: string; state: Check; title: string; /** On pointing at the row. */ tip?: string; /** A second line, while Apple's installer runs. */ detail?: string; act?: ReactNode };

/** Paper 2 "Ready check": Apple's developer tools, coding agents and projects, one line each; the title says what is next.
 *  A gap never blocks, except that a team needs a coding agent: with none installed Continue stays off until one is. */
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
  const choose = () => setSheet({ kind: "choose", initial: "claude" });
  const sign = (a: AgentKind, ivory: boolean) => (
    <Key size="sm" kind={ivory ? "primary" : "secondary"} onClick={() => setSheet({ kind: "flow", agent: a, start: "signin" })}>Sign in</Key>
  );
  const toolsKey = <Key kind="primary" size="sm" onClick={openTools}>{asked ? "Open window again" : "Install"}</Key>;
  const lines: Line[] = !status ? [] : [
    git ? { id: "tools", state: "done", title: "Apple’s developer tools", tip: "Installed" }
      : { id: "tools", state: asked ? "running" : "warn", title: "Apple’s developer tools", act: toolsKey,
          detail: asked ? "Click Install in the macOS window. About 5 minutes." : undefined },
    ...(none ? [{ id: "agent", state: "warn" as const, title: "Coding agent",
      act: <Key kind={git ? "primary" : "secondary"} size="sm" onClick={choose}>Choose…</Key> }] : []),
    ...rows.map((a): Line => {
      if (ready(a.id)) return { id: a.id, state: "done", title: a.name, tip: "Installed and signed in" };
      // Antigravity can't be asked whether it is signed in, so it is no reason to skip another sign-in
      const other = readyNames.filter((n) => n !== a.name && n !== kindName("antigravity"))[0];
      if (!other) return { id: a.id, state: "warn", title: a.name, act: sign(a.id, !!git && signedOut && a === rows[0]) };
      return { id: a.id, state: "pending", title: a.name, act: <>
        <Tooltip text={`${other} is enough to start`}><span className="ready-aside" tabIndex={0}>Optional</span></Tooltip>
        {sign(a.id, false)}
      </> };
    }),
    projects?.length
      ? { id: "projects", state: "done", title: `${projects.length} project${projects.length > 1 ? "s" : ""}`,
          tip: projects.length > 3 ? `${projects.slice(0, 3).join(", ")} and ${projects.length - 3} more` : andList(projects) }
      : { id: "projects", state: "pending", title: "A project", act: <span className="ready-aside">Chosen with the task</span> },
  ];
  const done = !!status && lines.length <= checked; // the title changes once, when every row has its answer
  const title = !done ? "Checking this Mac…" : !git ? "Install Apple’s developer tools" : none ? "Choose a coding agent"
    : signedOut ? `Sign in to ${rows[0].name}` : "This Mac is ready";
  const go = (
    <Key kind={status && git && !none && !signedOut ? "primary" : "secondary"} disabled={none} onClick={onContinue}>Continue</Key>
  );

  return (
    <>
      <SetupPage step="mac" stage={{ step: "ready", tools: stageTools(status), signin: sheet?.kind === "flow" ? { kind: sheet.agent, state: signing } : null }} onBack={onBack} onCancel={onCancel}
        position="2 of 4 · This Mac" bodyClass="setup-body" inert={!!sheet} refocus={status ? (!git ? "tools" : none ? "choose" : signedOut ? "signin" : "continue") + done : "loading"}>
        <h1 className="setup-title" role={done ? undefined : "status"}>{title}</h1>
        {error && !status && <p className="ready-error" role="alert">Couldn’t check this Mac: {error}</p>}
        {status && (
          <div className="ready-list" role="list">
            {lines.map((l, i) => {
              const known = i < checked;
              const what = (
                <div className="ready-what" tabIndex={known && l.tip ? 0 : undefined}>
                  <CheckRow state={known ? l.state : "running"} twoLine={known && !!l.detail} detail={known ? l.detail : undefined}>{l.title}</CheckRow>
                </div>
              );
              return (
                <div role="listitem" className={`ready-row${known && l.detail ? " two" : ""}`} key={l.id} data-testid={`ready-${l.id}`}>
                  {known && l.tip ? <Tooltip text={l.tip}>{what}</Tooltip> : what}
                  <div className="act">{known && l.act}</div>
                </div>
              );
            })}
          </div>
        )}
        {toolsError && <p className="ready-error" role="alert">{toolsError}</p>}
        {none ? <Tooltip text="Choose a coding agent first">{go}</Tooltip> : go}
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
