import { AGENT_KINDS, kindName } from "./kinds";
import { useEffect, useState } from "react";
import InstallSheet from "./InstallSheet";
import {
  remoteHosts, remoteJob, remoteSetup, remoteTerminal, remoteTest,
  type Host, type Machine, type SetupJob, type TestResult,
} from "./remote";
import type { AgentKind } from "./bridge";
import useModal from "./useModal";
import { PLAIN_TEXT, CheckRow, Key, TextAction } from "./ui";
import "./Remote.css";
import "./ConnectMachine.css";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
/** `gpu-box` for `dev@gpu-box.tail1.ts.net:2222`: what the core names a machine. IP addresses stay whole, as in the core. */
export function shortName(target: string) {
  const host = target.replace(/^.*@/, "").replace(/:\d+$/, "");
  return /^[\d.]+$/.test(host) || host.includes(":") ? host : host.split(".")[0] || target;
}

export function Tick() {
  return (
    <svg className="rm-icon" width="20" height="20" viewBox="0 0 20 20" aria-hidden="true">
      <circle cx="10" cy="10" r="10" fill="var(--color-working)" />
      <path d="M6 10.2l2.6 2.6L14 7.4" fill="none" stroke="var(--color-ground)" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

/** Claude Code and Codex there, with the one action the first missing one needs. */
export function AgentChecks({ agents, onInstall }: {
  agents: Record<AgentKind, { installed: boolean; signed_in: boolean }>;
  onInstall: (agent: AgentKind, start: "install" | "signin") => void;
}) {
  // Claude Code and Codex always, as in Paper; any other kind once it is installed there.
  const kinds = AGENT_KINDS.map((k) => k.id).filter((k) => k === "claude" || k === "codex" || agents[k]?.installed);
  const todo = (["claude", "codex"] as AgentKind[]).find((k) => !agents[k]?.installed || !agents[k]?.signed_in);
  return (
    <>
      {kinds.map((k) => {
        const a = agents[k] ?? { installed: false, signed_in: false };
        const ok = a.installed && a.signed_in;
        return (
          <span key={k} className="rm-check">
            {ok ? <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"><path d="M2.5 6.2l2.3 2.3L9.5 3.8" fill="none" stroke="var(--color-working)" strokeWidth="1.6" strokeLinecap="round" /></svg>
              : <i className="rm-dot" />}
            {kindName(k)} {ok ? "signed in" : a.installed ? "not signed in" : "not installed"}
          </span>
        );
      })}
      <span className="rm-grow" />
      {todo && (
        <button type="button" className="rm-act" onClick={() => onInstall(todo, agents[todo]?.installed ? "signin" : "install")}>
          {agents[todo]?.installed ? `Sign in to ${kindName(todo)}` : `Install ${kindName(todo)}`}
        </button>
      )}
    </>
  );
}

/** Connect a machine: pick a host (SSH config, Tailscale or typed), test it, Assieme sets itself up there.
 *  From Paper "Main window: connect a machine (sheet)" and "action results (states)". `setUp` starts setting that target up. */
export default function ConnectMachine({ onClose, onUse, setUp, pollMs = 1000 }: {
  onClose: () => void;
  onUse: (machine: string) => void;
  setUp?: string;
  pollMs?: number;
}) {
  const [hosts, setHosts] = useState<{ ssh: Host[]; tailscale: Host[]; machines: Machine[] } | null>(null);
  const [open, setOpen] = useState<"ssh" | "tailscale" | null>("ssh");
  const [picked, setPicked] = useState("");
  const [typed, setTyped] = useState("");
  const [port, setPort] = useState("22");
  const [result, setResult] = useState<TestResult | null>(null);
  const [job, setJob] = useState<SetupJob | null>(null);
  const [installed, setInstalled] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [installing, setInstalling] = useState<{ agent: AgentKind; start: "install" | "signin" } | null>(null);

  const chosen = typed.trim() ? (port.trim() && port.trim() !== "22" ? `${typed.trim()}:${port.trim()}` : typed.trim()) : picked;
  const target = job?.target ?? result?.target ?? chosen;
  const name = job?.machine ?? result?.name ?? shortName(target);

  const test = async (t: string) => {
    setBusy(true);
    setError("");
    try {
      setResult(await remoteTest(t));
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  };
  const setup = async (t: string) => {
    setError("");
    try {
      setJob((await remoteSetup(t)).job);
    } catch (e) {
      setError(message(e));
    }
  };
  const terminal = () => remoteTerminal(result?.name && result.result === "needs_login" && hosts?.machines.some((m) => m.name === result.name)
    ? { machine: result.name } : { target }).catch((e) => setError(message(e)));

  useEffect(() => {
    remoteHosts().then(setHosts, (e) => setError(message(e)));
    if (setUp) void setup(setUp);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // Assieme isn't there yet: the next step is the install, as the sheet's footer says.
  const r = result?.result;
  useEffect(() => {
    if (!job && !error && (r === "not_set_up" || r === "connected")) void setup(result!.target);
  }, [r]); // eslint-disable-line react-hooks/exhaustive-deps

  // Set-up runs in the brain: ask how far it is until it is done, then test again for the agents there.
  useEffect(() => {
    if (!job || job.done) return;
    const timer = setTimeout(async () => {
      const next = (await remoteJob(job.target).catch(() => ({ job }))).job ?? job;
      setJob(next);
      if (next.done && !next.error) {
        setJob(null);
        setInstalled(true);
        await test(next.target);
      }
    }, pollMs);
    return () => clearTimeout(timer);
  }, [job]); // eslint-disable-line react-hooks/exhaustive-deps

  const { ref, onKeyDown } = useModal(() => onClose(), [result?.result, job?.done]);
  // A host already added is connected, and is not offered again; one not set up or not reached still can be.
  const there = new Map(hosts?.machines.map((m) => [m.target, !m.set_up ? "Not set up yet" : m.state === "connected" ? "Already connected" : "Can’t reach"]));

  const sheet = (body: React.ReactNode, note: string, actions: React.ReactNode) => (
    <div className="ui-scrim">
      <div className="ui-sheet cm-sheet" role="dialog" aria-modal="true" aria-label="Connect a machine" tabIndex={-1} ref={ref} onKeyDown={onKeyDown}>
        <div className="cm-head">
          <h2 className="ui-sheet-title">Connect a machine</h2>
          <p>Agents run there and keep going while this Mac sleeps. Assieme connects over SSH and opens no port to the internet.</p>
        </div>
        {body}
        {error && <p className="cm-line bad" role="status">{error}</p>}
        <div className="cm-foot sheet-actions">
          <span className="cm-note">{note}</span>
          {actions}
        </div>
      </div>
      {installing && result?.name && (
        <InstallSheet agent={installing.agent} start={installing.start} status={null} machine={result.name}
          onClose={() => { setInstalling(null); void test(result.target); }} />
      )}
    </div>
  );
  const close = <TextAction onClick={onClose}>Close</TextAction>;
  const code = <code>{name}</code>;
  const connected = <CheckRow state="done">Connected to {code} over SSH</CheckRow>;
  const again = (
    <div className="cm-row-actions">
      <Key size="sm" disabled={busy} onClick={() => test(result?.target ?? target)}>Try again</Key>
      <TextAction onClick={terminal}>Show the SSH output</TextAction>
    </div>
  );

  // Installing, or an install that failed.
  const installFailed = !!job?.done && !!job.error;
  const installRunning = (!!job && !installFailed) || (!job && !error && (r === "not_set_up" || r === "connected"));
  if (installFailed || installRunning || (error && (r === "not_set_up" || r === "connected"))) {
    const why = (job?.error ?? "").replace(/^Couldn.t install Assieme on [^:]+: /, "");
    return sheet(
      installRunning ? (
        <div className="cm-checks" aria-live="polite">
          {connected}
          <CheckRow state="running">Installing Assieme’s service on {code}…</CheckRow>
          <CheckRow state="pending">Checking for Claude Code and Codex</CheckRow>
        </div>
      ) : (
        <div className="cm-checks">
          <p className="cm-line bad">Couldn’t install Assieme on {name}</p>
          {why && <p className="cm-detail">{why}</p>}
          <div className="cm-row-actions"><Key size="sm" onClick={() => setup(job?.target ?? target)}>Try again</Key></div>
        </div>
      ),
      installRunning ? "You can close this window. Setting up keeps going." : "",
      close,
    );
  }

  // Dialling, or the agents there being checked after an install.
  if (busy) {
    return sheet(
      <div className="cm-checks" aria-live="polite">
        {installed ? (
          <>
            {connected}
            <CheckRow state="done">Installed Assieme’s service on {code}</CheckRow>
            <CheckRow state="running">Checking for Claude Code and Codex…</CheckRow>
          </>
        ) : <CheckRow state="running">Connecting to {code}…</CheckRow>}
      </div>,
      "",
      close,
    );
  }

  if (result) {
    if (r === "ready") {
      const ag = result.agents;
      const usable = !ag || Object.values(ag).some((a) => a?.installed && a?.signed_in);
      const first = (["claude", "codex"] as AgentKind[]).find((k) => ag?.[k]?.installed) ?? "claude";
      return sheet(
        <div className="cm-checks">
          {usable ? (
            <p className="cm-line ok">✓ {code} is connected and appears in the This Mac menu. <TextAction onClick={() => onUse(name)}>Start a team there</TextAction></p>
          ) : (
            <p className="cm-line bad">No supported coding agent was found on {code}. <TextAction onClick={() => setInstalling({ agent: first, start: ag?.[first]?.installed ? "signin" : "install" })}>Set up a coding agent</TextAction></p>
          )}
          {result.outdated && <p className="cm-line">Assieme there is older than this one. <TextAction onClick={() => setup(result.target)}>Update it</TextAction></p>}
        </div>,
        "",
        close,
      );
    }
    const cases: Record<string, string> = {
      // The service says only that a person must log in (a password or a code); Paper's wording when ssh named the key.
      needs_login: /publickey/i.test(result.why ?? "") ? `${name} refused your SSH key (${result.why}).`
        : `${name} asks for a password. Assieme logs in with your SSH keys and agent, and never types a password. Log in once in Terminal to set up a key there, then test again.`,
      new_host_key: `This Mac hasn’t connected to ${name} before. SSH wants you to check ${name}’s fingerprint once. Accept it in Terminal, then try again. Assieme never accepts a host key for you.`,
      host_key_changed: `${name} isn’t the machine it was. Its host key changed. That happens after a reinstall, or if another machine is pretending to be ${name}. Check with whoever runs ${name} before you trust it again.`,
    };
    return sheet(
      <div className="cm-checks">
        {cases[r!] ? (
          <>
            <p className="cm-line bad">{cases[r!]}</p>
            {r === "host_key_changed" ? <div className="cm-row-actions"><TextAction onClick={terminal}>Show the SSH output</TextAction></div> : again}
          </>
        ) : (
          <>
            <p className="cm-line bad">{code} couldn’t be reached. <TextAction onClick={() => setResult(null)}>Check the address and try again</TextAction></p>
            {result.why && <p className="cm-detail">{result.why}</p>}
          </>
        )}
      </div>,
      "",
      close,
    );
  }

  const row = (h: Host) => {
    const state = there.get(h.target);
    const done = state === "Already connected";
    const on = !typed && picked === h.target;
    return done ? (
      <div key={h.target} className="cm-host off">
        <i className="cm-radio hidden" />
        <code>{h.name ?? h.target}</code>
        <span>{state}</span>
      </div>
    ) : (
      <button key={h.target} type="button" role="radio" aria-checked={on} className={`cm-host${on ? " on" : ""}`}
        onClick={() => { setTyped(""); setPicked(h.target); }}>
        <i className="cm-radio" />
        <code>{h.name ?? h.target}</code>
        <span>{state ?? (h.from === "tailscale" && !h.online ? "Offline" : h.address)}</span>
      </button>
    );
  };
  const group = (id: "ssh" | "tailscale", title: string, sub: string | null, count: string, list: Host[]) => (
    <>
      <button type="button" className="cm-group" aria-expanded={open === id} disabled={!list.length} onClick={() => setOpen(open === id ? null : id)}>
        <span><b>{title}</b>{sub && <small>{sub}</small>}</span>
        <span className="cm-count">{count}</span>
      </button>
      {open === id && list.length > 0 && <div className="cm-hosts" role="radiogroup" aria-label={title}>{list.map(row)}</div>}
    </>
  );
  const ssh = hosts?.ssh ?? [];
  const tail = hosts?.tailscale ?? [];
  return sheet(
    <div className="cm-ways">
      {group("ssh", "From your SSH config", null, hosts ? `${ssh.length} found` : "…", ssh)}
      {group("tailscale", "Tailscale", "Machines on your private network, by name", hosts ? `${tail.filter((h) => h.online).length} online` : "…", tail)}
      <div className="cm-hand">
        <b>Enter a host by hand</b>
        <div className="cm-fields">
          <input {...PLAIN_TEXT} className="cm-input" aria-label="Host" value={typed} placeholder="user@address, or a Tailscale name" onChange={(e) => setTyped(e.target.value)} />
          <input className="cm-input port" aria-label="Port" value={port} inputMode="numeric" onChange={(e) => setPort(e.target.value)} />
        </div>
        <span className="cm-keys">Uses your SSH keys</span>
      </div>
    </div>,
    "Next: Assieme installs its background service there and checks for Claude Code and Codex.",
    <>
      <TextAction onClick={onClose}>Cancel</TextAction>
      <Key kind="primary" disabled={!chosen} onClick={() => test(chosen)}>Test connection</Key>
    </>,
  );
}
