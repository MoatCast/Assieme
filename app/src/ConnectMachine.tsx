import { useEffect, useState } from "react";
import { flushSync } from "react-dom";
import InstallSheet from "./InstallSheet";
import {
  remoteForget, remoteHosts, remoteJob, remoteSetup, remoteTerminal,
  type Host, type Machine, type SetupJob, type TestResult,
} from "./remote";
import { remoteInstallProgress, remoteInstallStop, remoteTestKey, remoteTrustHost, type AgentKind, type HostKey } from "./bridge";
import useModal from "./useModal";
import { PLAIN_TEXT, CheckRow, IconButton, Key, StatusMark, TextAction } from "./ui";
import "./Remote.css";
import "./ConnectMachine.css";
import { errorText } from "./format";

/** `gpu-box` for `dev@gpu-box.tail1.ts.net:2222`: what the core names a machine. IP addresses stay whole, as in the core. */
export function shortName(target: string) {
  const host = target.replace(/^ssh:\/\//, "").replace(/^.*@/, "").replace(/:\d+$/, "");
  return /^[\d.]+$/.test(host) || host.includes(":") ? host : host.split(".")[0] || target;
}

/** Paper's words while the install runs. */
export const installNote = (name: React.ReactNode) => <>It goes into <code>~/.local/bin</code> on {name} and needs no administrator password. You can close this; the install keeps going. To see the result, open Connect a machine… again and look under Connected machines.</>;

/** Connect a machine: pick a host (SSH config, Tailscale or typed), test it, Assieme sets itself up there.
 *  From Paper "Main window: connect a machine (sheet)" and "action results (states)". `setUp` starts setting that target up. */
export default function ConnectMachine({ onClose, onUse, setUp, pollMs = 1000 }: {
  onClose: () => void;
  onUse: (machine: string) => void;
  setUp?: string;
  pollMs?: number;
}) {
  const [hosts, setHosts] = useState<{ ssh: Host[]; tailscale: Host[]; machines: Machine[] } | null>(null);
  const [open, setOpen] = useState<"ssh" | "tailscale" | "machines" | null>("ssh");
  const [picked, setPicked] = useState("");
  const [byHand, setByHand] = useState(false);
  const [typed, setTyped] = useState("");
  const [port, setPort] = useState("22");
  const [result, setResult] = useState<(TestResult & { key?: HostKey | null }) | null>(null);
  const [progress, setProgress] = useState<number | null>(null); // the install's percent, when the service counts it
  const [job, setJob] = useState<SetupJob | null>(null);
  const [installed, setInstalled] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [removing, setRemoving] = useState<string | null>(null); // the connected machine Remove asks about
  const [installing, setInstalling] = useState<{ agent: AgentKind; start: "install" | "signin" } | null>(null);

  const hand = typed.trim() && port.trim() && port.trim() !== "22" ? `${typed.trim()}:${port.trim()}` : typed.trim();
  const chosen = byHand ? hand : picked;
  const target = job?.target ?? result?.target ?? chosen;
  const name = job?.machine ?? result?.name ?? shortName(target);

  const test = async (t: string) => {
    setBusy(true);
    setError("");
    try {
      setResult(await remoteTestKey(t));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const setup = async (t: string) => {
    setError("");
    try {
      setJob((await remoteSetup(t)).job);
    } catch (e) {
      setError(errorText(e));
    }
  };
  const terminal = () => remoteTerminal(result?.name && result.result === "needs_login" && hosts?.machines.some((m) => m.name === result.name)
    ? { machine: result.name } : { target }).catch((e) => setError(errorText(e)));

  const look = () => remoteHosts().then((h) => { setHosts(h); if (!h.ssh.length && !h.tailscale.length) setByHand(true); }, (e) => setError(errorText(e)));
  const remove = async (m: string) => {
    setBusy(true);
    setError("");
    try {
      await remoteForget(m);
      setRemoving(null);
      await look();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  useEffect(() => {
    void look();
    if (setUp) void setup(setUp);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // Assieme isn't there yet: the next step is the install, as the sheet's footer says.
  const r = result?.result;
  useEffect(() => {
    if (!job && !error && (r === "not_set_up" || r === "connected")) void setup(result!.target);
  }, [r]); // eslint-disable-line react-hooks/exhaustive-deps

  // Set-up runs in the brain: ask how far it is until it is done, then test again for the agents there.
  const [polls, setPolls] = useState(0);
  useEffect(() => {
    if (!job || job.done) return;
    const timer = setTimeout(async () => {
      const next = (await remoteJob(job.target).catch(() => ({ job }))).job ?? job;
      const p = await remoteInstallProgress(job.target).catch(() => null);
      setProgress(p?.done != null && p.total ? Math.round((p.done / p.total) * 100) : null);
      setJob(next);
      setPolls((n) => n + 1); // the next poll, even when the answer equals the last one
      if (next.done && !next.error) {
        setJob(null);
        setInstalled(true);
        await test(next.target);
      }
    }, pollMs);
    return () => clearTimeout(timer);
  }, [job, polls]); // eslint-disable-line react-hooks/exhaustive-deps

  const { ref, onKeyDown } = useModal(() => onClose(), [result?.result, job?.done, removing]);
  // A host already added is connected, and is not offered again; one not set up or not reached still can be.
  const there = new Map(hosts?.machines.map((m) => [m.target, !m.set_up ? "Not set up yet" : m.state === "connected" ? "Already connected" : "Can’t reach"]));

  const sheet = (body: React.ReactNode, note: React.ReactNode, actions: React.ReactNode,
    title: React.ReactNode = "Connect a machine", spoken = "Connect a machine") => (
    <div className="ui-scrim">
      <div className="ui-sheet cm-sheet" role="dialog" aria-modal="true" aria-label={spoken} tabIndex={-1} ref={ref} onKeyDown={onKeyDown}>
        <div className="cm-head">
          <div className="cm-title"><h2 className="ui-sheet-title">{title}</h2><IconButton icon="close" onClick={onClose} /></div>
          {title === "Connect a machine" && <p>Agents run there and keep going while this Mac sleeps. Assieme connects over SSH and opens no port to the internet.</p>}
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
    if (installRunning) return sheet(
      <div className="cm-checks cm-steps" aria-live="polite">
        <p><StatusMark state="done" />Connected over SSH; the host key matches</p>
        <p><StatusMark state="checking" />Installing Assieme’s background service{progress != null ? ` · ${progress}%` : ""}</p>
        <p className="mute"><StatusMark state="pending" />Check for Claude Code and Codex</p>
        <p className="cm-note">{installNote(name)}</p>
      </div>,
      "",
      <>
        <Key onClick={() => void remoteInstallStop(job?.target ?? target).then(onClose, (e) => setError(errorText(e)))}>Stop and remove the install</Key>
        <Key kind="primary" onClick={onClose}>Close</Key>
      </>,
      <>Connecting {code}</>, `Connecting ${name}`,
    );
    return sheet(
      (
        <div className="cm-checks">
          <p className="cm-line bad">Couldn’t install Assieme on {name}</p>
          {why && <p className="cm-detail">{why}</p>}
          <div className="cm-row-actions"><Key size="sm" onClick={() => setup(job?.target ?? target)}>Try again</Key></div>
        </div>
      ),
      "",
      close,
    );
  }

  if (removing) return sheet(
    <p className="cm-line">This Mac stops showing <code>{removing}</code> and its teams. Its files stay, and agents running there continue. To see them again, connect it again.</p>,
    "",
    <>
      <Key disabled={busy} onClick={() => void remove(removing)}>Remove</Key>
      <Key kind="primary" disabled={busy} onClick={() => { setRemoving(null); setError(""); }}>Keep it</Key>
    </>,
    `Remove ${removing}?`, `Remove ${removing}?`,
  );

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
            <p className="cm-line ok"><StatusMark state="done" />{code} is connected. <TextAction onClick={() => onUse(name)}>Start a team there</TextAction></p>
          ) : (
            <p className="cm-line bad">No supported coding agent was found on {code}. <TextAction onClick={() => setInstalling({ agent: first, start: ag?.[first]?.installed ? "signin" : "install" })}>Set up a coding agent</TextAction></p>
          )}
          {result.outdated && <p className="cm-line">Assieme there is older than this one. <TextAction onClick={() => setup(result.target)}>Update it</TextAction></p>}
        </div>,
        "",
        close,
      );
    }
    if (r === "new_host_key" && result.key) {
      const k = result.key;
      return sheet(
        <div className="cm-checks">
          <p className="cm-line">This is the first connection to {code}{k.address ? ` (${k.address})` : ""}. Check that its host key matches the one the machine shows:</p>
          <div className="cm-box"><span className="cm-box-label">{k.type} key fingerprint</span><code>{k.fingerprint}</code></div>
          <p className="cm-line mute">On {name}, <code>ssh-keygen -lf /etc/ssh/ssh_host_{k.type.toLowerCase()}_key.pub</code> shows it. Assieme saves it in <code>~/.ssh/known_hosts</code> and does not ask again.</p>
        </div>,
        "",
        <>
          <TextAction size="sm" onClick={onClose}>Cancel</TextAction>
          <Key kind="primary" disabled={busy} onClick={() => void remoteTrustHost(result.target, k.fingerprint).then(() => test(result.target), (e) => setError(errorText(e)))}>Trust and connect</Key>
        </>,
        `Trust ${name}?`, `Trust ${name}?`,
      );
    }
    if (r === "host_key_changed") {
      const known = result.known_as ?? name;
      const command = `ssh-keygen -R ${known.includes("[") ? `'${known}'` : known}`; // zsh reads bare brackets as a pattern
      return sheet(
        <div className="cm-checks">
          <p className="cm-line">The key {code} sent is not the one saved in <code>~/.ssh/known_hosts</code>. The machine may have been reinstalled, or another machine may be answering in its place. Assieme did not connect and sent no data.</p>
          <p className="cm-line">If you reinstalled it, remove the old key in Terminal, then connect again:</p>
          <div className="cm-box cm-command"><code>{command}</code><TextAction size="sm" onClick={() => void navigator.clipboard?.writeText(command)}>Copy command</TextAction></div>
        </div>,
        "",
        <Key kind="primary" onClick={onClose}>Close</Key>,
        <><StatusMark state="failed" />{name}’s host key changed</>, `${name}’s host key changed`,
      );
    }
    const cases: Record<string, string> = {
      // The service says only that a person must log in (a password or a code); Paper's wording when ssh named the key.
      needs_login: /publickey/i.test(result.why ?? "") ? `${name} refused your SSH key (${result.why}).`
        : `${name} asks for a password. Assieme logs in with your SSH keys and agent, and never types a password. Log in once in Terminal to set up a key there, then test again.`,
      new_host_key: `This Mac hasn’t connected to ${name} before. SSH wants you to check ${name}’s fingerprint once. Accept it in Terminal, then try again. Assieme never accepts a host key for you.`,
    };
    return sheet(
      <div className="cm-checks">
        {cases[r!] ? (
          <>
            <p className="cm-line bad">{cases[r!]}</p>
            {again}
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
    const on = !byHand && picked === h.target;
    return done ? (
      <div key={h.target} className="cm-host off">
        <i className="cm-radio hidden" />
        <code>{h.name ?? h.target}</code>
        <span>{state}</span>
      </div>
    ) : (
      <button key={h.target} type="button" role="radio" aria-checked={on} className={`cm-host${on ? " on" : ""}`}
        onClick={() => { setByHand(false); setPicked(h.target); }}>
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
  const mine = hosts?.machines ?? []; // also those typed by hand, which no list above shows
  const ssh = hosts?.ssh ?? [];
  const tail = hosts?.tailscale ?? [];
  return sheet(
    <div className="cm-ways">
      {group("ssh", "From your SSH config", null, hosts ? `${ssh.length} found` : "…", ssh)}
      {group("tailscale", "Tailscale", "Machines on your private network, by name", hosts ? `${tail.filter((h) => h.online).length} online` : "…", tail)}
      <div className="cm-hand">
        <button type="button" role="radio" aria-checked={byHand} className={`cm-choice${byHand ? " on" : ""}`}
          onClick={() => { flushSync(() => setByHand(true)); document.getElementById("cm-typed")?.focus(); }}>
          <i className="cm-radio" /><b>Enter a host by hand</b>
        </button>
        <div className="cm-fields">
          <input {...PLAIN_TEXT} id="cm-typed" disabled={!byHand} className="cm-input" aria-label="Host" value={typed} placeholder="user@address, or a Tailscale name" onChange={(e) => setTyped(e.target.value)} />
          <input disabled={!byHand} className="cm-input port" aria-label="Port" value={port} inputMode="numeric" onChange={(e) => setPort(e.target.value)} />
        </div>
        <span className="cm-keys">Uses your SSH keys. The fields open when this choice is on.</span>
      </div>
      {mine.length > 0 && (
        <button type="button" className="cm-group" aria-expanded={open === "machines"} onClick={() => setOpen(open === "machines" ? null : "machines")}>
          <span><b>Connected machines</b></span>
          <span className="cm-count">{mine.length}</span>
        </button>
      )}
      {open === "machines" && mine.length > 0 && (
        <div className="cm-hosts" role="list" aria-label="Connected machines">
          {mine.map((m) => (
            <div key={m.name} role="listitem" className="cm-host off">
              <code>{m.name}</code>
              <span>{there.get(m.target) === "Already connected" ? "Connected" : there.get(m.target)}</span>
              <TextAction size="sm" aria-label={`Check ${m.name}`} onClick={() => { setPicked(m.target); setByHand(false); void test(m.target); }}>Check</TextAction>
              <TextAction size="sm" aria-label={`Remove ${m.name}`} onClick={() => { setError(""); setRemoving(m.name); }}>Remove</TextAction>
            </div>
          ))}
        </div>
      )}
    </div>,
    chosen ? <>Installs Assieme’s background service on <code>{shortName(chosen)}</code>, then checks for Claude Code and Codex.</>
      : "Next: Assieme installs its background service there and checks for Claude Code and Codex.",
    <>
      <TextAction onClick={onClose}>Cancel</TextAction>
      <Key kind="primary" disabled={!chosen} onClick={() => test(chosen)}>Install and connect</Key>
    </>,
  );
}
