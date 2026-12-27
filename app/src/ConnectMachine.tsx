import { useEffect, useState } from "react";
import { flushSync } from "react-dom";
import InstallSheet from "./InstallSheet";
import {
  remoteForget, remoteHosts, remoteJob, remoteSetup, remoteTerminal,
  type Host, type Machine, type SetupJob, type TestResult,
} from "./remote";
import { remoteInstallProgress, remoteInstallStop, remoteTestKey, remoteTrustHost, type AgentKind, type HostKey } from "./bridge";
import useModal from "./useModal";
import { PLAIN_TEXT, CheckRow, IconButton, Key, Radio, Sheet, StatusMark, TextAction } from "./ui";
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
 *  From Paper "Connect a machine: the form and what follows" and "action results (states)". */
export default function ConnectMachine({ onClose, onUse, pollMs = 1000 }: {
  onClose: () => void;
  onUse: (machine: string) => void;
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

  // The form, and dialling from it.
  const sheet = (body: React.ReactNode, note: React.ReactNode, actions: React.ReactNode) => (
    <div className="ui-scrim">
      <div className="ui-sheet cm-sheet" role="dialog" aria-modal="true" aria-label="Connect a machine" tabIndex={-1} ref={ref} onKeyDown={onKeyDown}>
        <div className="cm-head">
          <div className="cm-title"><h2 className="ui-sheet-title">Connect a machine</h2><IconButton icon="close" onClick={onClose} /></div>
          <p>Agents run there and keep going while this Mac sleeps. Assieme connects over SSH and opens no port to the internet.</p>
        </div>
        {body}
        {error && <p className="cm-line bad" role="status">{error}</p>}
        <div className="cm-foot sheet-actions">
          <span className="cm-note">{note}</span>
          {actions}
        </div>
      </div>
    </div>
  );
  // What came of it, each in a sheet of its own. `id` gives each its own focus on its primary key.
  const ends = (id: string, title: React.ReactNode, body: React.ReactNode, actions: React.ReactNode, escape = onClose) => (
    <>
      <Sheet key={id} title={title} onClose={escape} actions={actions}>
        {body}
        {error && <p className="cm-line bad" role="status">{error}</p>}
      </Sheet>
      {installing && result?.name && (
        <InstallSheet agent={installing.agent} start={installing.start} status={null} machine={result.name}
          onClose={() => { setInstalling(null); void test(result.target); }} />
      )}
    </>
  );
  const marked = (state: "done" | "failed", title: React.ReactNode) => (
    <span className="cm-result"><StatusMark state={state} /><span>{title}</span></span>
  );
  const close = <Key onClick={onClose}>Close</Key>;
  const code = <code>{name}</code>;
  const connected = <CheckRow state="done">Connected to {code} over SSH</CheckRow>;

  // Installing, or an install that failed.
  const installFailed = !!job?.done && !!job.error;
  const installRunning = (!!job && !installFailed) || (!job && !error && (r === "not_set_up" || r === "connected"));
  if (installFailed || installRunning || (error && (r === "not_set_up" || r === "connected"))) {
    const why = (job?.error ?? "").replace(/^Couldn.t install Assieme on [^:]+: /, "");
    if (installRunning) return ends("installing", <>Connecting {code}</>,
      <div className="cm-checks cm-steps" aria-live="polite">
        <p><StatusMark state="done" />Connected over SSH; the host key matches</p>
        <p><StatusMark state="checking" />Installing Assieme’s background service{progress != null ? ` · ${progress}%` : ""}</p>
        <p className="mute"><StatusMark state="pending" />Check for Claude Code and Codex</p>
        <p className="cm-note">{installNote(code)}</p>
      </div>,
      <>
        <Key onClick={() => void remoteInstallStop(job?.target ?? target).then(onClose, (e) => setError(errorText(e)))}>Stop and remove the install</Key>
        <Key kind="primary" onClick={onClose}>Close</Key>
      </>,
    );
    return ends("install-failed", marked("failed", <>Couldn’t install Assieme on {code}</>),
      why && <p className="cm-detail">{why}</p>,
      <>{close}<Key kind="primary" onClick={() => setup(job?.target ?? target)}>Try again</Key></>,
    );
  }

  if (removing) {
    const keep = () => { setRemoving(null); setError(""); };
    return ends("remove", <>Remove <code>{removing}</code>?</>,
      <p>This Mac stops showing <code>{removing}</code> and its teams. Its files stay, and agents running there continue. To see them again, connect it again.</p>,
      <>
        <Key disabled={busy} onClick={() => void remove(removing)}>Remove</Key>
        <Key kind="primary" disabled={busy} onClick={keep}>Keep it</Key>
      </>,
      keep,
    );
  }

  // Dialling, or the agents there being checked after an install.
  if (busy) {
    const checks = (
      <div className="cm-checks" aria-live="polite">
        {installed ? (
          <>
            {connected}
            <CheckRow state="done">Installed Assieme’s service on {code}</CheckRow>
            <CheckRow state="running">Checking for Claude Code and Codex…</CheckRow>
          </>
        ) : <CheckRow state="running">Connecting to {code}…</CheckRow>}
      </div>
    );
    return result || installed ? ends("busy", <>Connecting {code}</>, checks, close) : sheet(checks, "", <TextAction onClick={onClose}>Close</TextAction>);
  }

  if (result) {
    if (r === "ready") {
      const ag = result.agents;
      const usable = !ag || Object.values(ag).some((a) => a?.installed && a?.signed_in);
      const first = (["claude", "codex"] as AgentKind[]).find((k) => ag?.[k]?.installed) ?? "claude";
      const older = result.outdated && <p className="cm-line">Assieme there is older than this one.</p>;
      const update = () => setup(result.target);
      if (!usable) return ends("no-agent", marked("failed", <>No coding agent on {code}</>),
        <><p>Assieme is installed there. A team needs Claude Code or Codex on the same machine.</p>{older}</>,
        <>
          {result.outdated && <TextAction onClick={update}>Update it</TextAction>}
          {close}
          <Key kind="primary" onClick={() => setInstalling({ agent: first, start: ag?.[first]?.installed ? "signin" : "install" })}>Set up a coding agent</Key>
        </>,
      );
      return ends("ready", marked("done", <>{code} is connected</>),
        <><p>It now appears with your other machines.</p>{older}</>,
        result.outdated ? (
          <>
            <TextAction onClick={() => onUse(name)}>Start a team there</TextAction>
            {close}
            <Key kind="primary" onClick={update}>Update it</Key>
          </>
        ) : <>{close}<Key kind="primary" onClick={() => onUse(name)}>Start a team there</Key></>,
      );
    }
    if (r === "new_host_key" && result.key) {
      const k = result.key;
      return ends("trust", <>Trust {code}?</>,
        <div className="cm-checks">
          <p className="cm-line">This is the first connection to {code}{k.address ? ` (${k.address})` : ""}. Check that its host key matches the one the machine shows:</p>
          <div className="cm-box"><span className="cm-box-label">{k.type} key fingerprint</span><code>{k.fingerprint}</code></div>
          <p className="cm-line mute">On {code}, <code>ssh-keygen -lf /etc/ssh/ssh_host_{k.type.toLowerCase()}_key.pub</code> shows it. Assieme saves it in <code>~/.ssh/known_hosts</code> and does not ask again.</p>
        </div>,
        <>
          <TextAction size="sm" onClick={onClose}>Cancel</TextAction>
          <Key kind="primary" disabled={busy} onClick={() => void remoteTrustHost(result.target, k.fingerprint).then(() => test(result.target), (e) => setError(errorText(e)))}>Trust and connect</Key>
        </>,
      );
    }
    if (r === "host_key_changed") {
      const known = result.known_as ?? name;
      const command = `ssh-keygen -R ${known.includes("[") ? `'${known}'` : known}`; // zsh reads bare brackets as a pattern
      return ends("key-changed", marked("failed", <>{code}’s host key changed</>),
        <div className="cm-checks">
          <p className="cm-line">The key {code} sent is not the one saved in <code>~/.ssh/known_hosts</code>. The machine may have been reinstalled, or another machine may be answering in its place. Assieme did not connect and sent no data.</p>
          <p className="cm-line">If you reinstalled it, remove the old key in Terminal, then connect again:</p>
          <div className="cm-box cm-command"><code>{command}</code><TextAction size="sm" onClick={() => void navigator.clipboard?.writeText(command)}>Copy command</TextAction></div>
        </div>,
        <Key kind="primary" onClick={onClose}>Close</Key>,
      );
    }
    // `why` is what ssh said. Its list names every way in the server offers: the key is the cause only when no password or code is one.
    const person = r === "needs_login" || r === "new_host_key";
    // only ssh's own words, which it starts with its name (the other reasons are Assieme's): shown as text, with one full stop
    const said = result.why?.startsWith("ssh: ") ? result.why.slice(5).trim().replace(/\.+$/, "") : "";
    if (!person) return ends("unreachable", marked("failed", <>{code} couldn’t be reached</>),
      <>
        <p>There was no answer from {result.target.replace(/^ssh:\/\//, "").replace(/^.*@/, "").replace(/:\d+$/, "")}. Check the address, then try again.</p>
        {said && <p className="cm-line mute cm-why">SSH’s reason: {said}.</p>}
      </>,
      <>{close}<Key kind="primary" onClick={() => setResult(null)}>Check the address</Key></>,
    );
    const [title, words] = r === "new_host_key"
      ? [<>This Mac hasn’t connected to {code} before</>,
        <>SSH wants you to check {code}’s fingerprint once. Accept it in Terminal, then try again. Assieme never accepts a host key for you.</>]
      : /publickey/i.test(result.why ?? "") && !/password|keyboard-interactive/i.test(result.why!)
        ? [<>{code} refused your SSH key</>, <>SSH answered: {result.why!.replace(/\.$/, "")}.</>]
        : [<>{code} asks for a password</>,
          <>Assieme logs in with your SSH keys and agent, and never types a password. Log in once in Terminal to set up a key there, then test again.</>];
    return ends("login", marked("failed", title), <p>{words}</p>,
      <>
        <TextAction onClick={terminal}>Show the SSH output</TextAction>
        {close}
        <Key kind="primary" disabled={busy} onClick={() => test(result.target)}>Try again</Key>
      </>,
    );
  }

  const row = (h: Host) => {
    const state = there.get(h.target);
    const done = state === "Already connected";
    const on = !byHand && picked === h.target;
    return done ? (
      <div key={h.target} className="cm-host off">
        <i className="cm-spacer" />
        <code>{h.name ?? h.target}</code>
        <span className="state">{state}</span>
      </div>
    ) : (
      <div key={h.target} className={`cm-host${on ? " on" : ""}`}>
        <Radio name="cm-host" checked={on} onChange={() => { setByHand(false); setPicked(h.target); }}>
          <code>{h.name ?? h.target}</code>
          <span className="state">{state ?? (h.from === "tailscale" && !h.online ? "Offline" : h.address)}</span>
        </Radio>
      </div>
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
        <div className="cm-choice">
          <Radio name="cm-host" checked={byHand} onChange={() => { flushSync(() => setByHand(true)); document.getElementById("cm-typed")?.focus(); }}>
            <b>Enter a host by hand</b>
          </Radio>
        </div>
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
              <span className="state">{there.get(m.target) === "Already connected" ? "Connected" : there.get(m.target)}</span>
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
