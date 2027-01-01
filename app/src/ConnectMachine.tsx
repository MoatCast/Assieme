import { useEffect, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import InstallSheet from "./InstallSheet";
import {
  remoteForget, remoteHosts, remoteJob, remoteSetup, remoteTerminal,
  type Host, type Machine, type SetupJob, type TestResult,
} from "./remote";
import { remoteInstallProgress, remoteInstallStop, remoteTestKey, remoteTrustHost, type AgentKind, type HostKey } from "./bridge";
import { MoreMenu } from "./AgentPanelMenu";
import { PLAIN_TEXT, CheckRow, Key, MenuItem, Sheet, StatusMark, TextAction, TextField, Tooltip } from "./ui";
import "./Remote.css";
import "./ConnectMachine.css";
import { errorText } from "./format";

/** `gpu-box` for `dev@gpu-box.tail1.ts.net:2222`: what the core names a machine. IP addresses stay whole, as in the core. */
export function shortName(target: string) {
  const host = target.replace(/^ssh:\/\//, "").replace(/^.*@/, "").replace(/:\d+$/, "");
  return /^[\d.]+$/.test(host) || host.includes(":") ? host : host.split(".")[0] || target;
}

const hostOf = (target: string) => target.replace(/^ssh:\/\//, "").replace(/^.*@/, "").replace(/:\d+$/, "");

/** Why a machine didn't answer: a timeout in the person's words, anything else as SSH (or Assieme) said it. */
function noAnswer(target: string, why = "") {
  const out = /^ssh: connect to host (\S+) port (\d+): .*timed out/i.exec(why);
  if (out) return `No answer from ${out[1]}, port ${out[2]}: the operation timed out.`;
  return why || `There was no answer from ${hostOf(target)}. Check the address, then try again.`;
}

/** A radio that covers its row, so pointing anywhere on it, or its keyboard focus, shows the row's tip. */
function Choice({ id, checked, onChange, tip, children }: { id: string; checked: boolean; onChange: () => void; tip?: string; children: ReactNode }) {
  const input = <input type="radio" name="cm-host" id={id} checked={checked} onChange={onChange} />;
  return (
    <div className="ui-radio cm-choice">
      {tip ? <Tooltip text={tip}>{input}</Tooltip> : input}
      <label htmlFor={id}>{children}</label>
    </div>
  );
}

/** A command or a fingerprint to compare, in the terminal's look. */
const Box = ({ command, copy }: { command: string; copy?: boolean }) => (
  <div className="cm-box">
    <code>{command}</code>
    {copy && <TextAction size="sm" onClick={() => void navigator.clipboard?.writeText(command)}>Copy</TextAction>}
  </div>
);

/** Connect a machine: pick a host (SSH config, Tailscale or typed), test it, Assieme sets itself up there.
 *  From Paper "Connect a machine: the form and what follows". */
export default function ConnectMachine({ onClose, onUse, pollMs = 1000 }: {
  onClose: () => void;
  onUse: (machine: string) => void;
  pollMs?: number;
}) {
  const [hosts, setHosts] = useState<{ ssh: Host[]; tailscale: Host[]; machines: Machine[] } | null>(null);
  const [tailOpen, setTailOpen] = useState(false);
  const [back, setBack] = useState(false); // "Check the address": the form again, with its choice focused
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

  // runs after the new sheet has taken its focus, as a parent's effects run after its children's
  useEffect(() => {
    if (!back || result) return;
    document.getElementById(byHand ? "cm-typed" : `cm-${picked}`)?.focus();
    setBack(false);
  }, [back, result]); // eslint-disable-line react-hooks/exhaustive-deps
  // A host already added is connected, and is not offered again; one not set up or not reached still can be.
  const there = new Map(hosts?.machines.map((m) => [m.target, !m.set_up ? "Not set up yet" : m.state === "connected" ? "Connected" : "Can’t reach"]));

  // Each step is a sheet of its own: `id` gives it its own focus on its primary key.
  const ends = (id: string, title: ReactNode, body: ReactNode, actions: ReactNode, escape = onClose) => (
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
  const marked = (state: "done" | "failed", title: ReactNode) => (
    <span className="cm-result"><StatusMark state={state} /><span>{title}</span></span>
  );
  const close = <Key onClick={onClose}>Close</Key>;
  const code = <code className="cm-name">{name}</code>;

  // Installing, or an install that failed.
  const installFailed = !!job?.done && !!job.error;
  const installRunning = (!!job && !installFailed) || (!job && !error && (r === "not_set_up" || r === "connected"));
  if (installFailed || installRunning || (error && (r === "not_set_up" || r === "connected"))) {
    const why = (job?.error ?? "").replace(/^Couldn.t install Assieme on [^:]+: /, "");
    if (installRunning) return ends("installing", <>Connecting {code}</>,
      <div className="cm-checks" aria-live="polite">
        <CheckRow state="done">Connected, and the key matches</CheckRow>
        <CheckRow state="running">
          <Tooltip text="Installing: in ~/.local/bin, no administrator password"><span tabIndex={0}>Installing{progress != null ? `, ${progress}%` : ""}</span></Tooltip>
        </CheckRow>
        <CheckRow state="pending">Check for Claude Code and Codex</CheckRow>
        <p>It keeps going when you close this.</p>
      </div>,
      <>
        <TextAction align="start" className="cm-left" onClick={() => void remoteInstallStop(job?.target ?? target).then(onClose, (e) => setError(errorText(e)))}>Stop and remove</TextAction>
        <Tooltip text="Close: open Connect a machine again to see the result"><Key kind="primary" onClick={onClose}>Close</Key></Tooltip>
      </>,
    );
    return ends("install-failed", marked("failed", <>Couldn’t install Assieme on {code}</>),
      why && <p className="cm-detail">{why}</p>,
      <>{close}<Key kind="primary" onClick={() => setup(job?.target ?? target)}>Try again</Key></>,
    );
  }

  if (removing) {
    const keep = () => { setRemoving(null); setError(""); };
    return ends("remove", <>Remove <code className="cm-name">{removing}</code>?</>,
      <p>This Mac stops showing <code>{removing}</code> and its teams. Its files stay, and agents running there continue. To see them again, connect it again.</p>,
      <>
        <Key disabled={busy} onClick={() => void remove(removing)}>Remove</Key>
        <Key kind="primary" disabled={busy} onClick={keep}>Keep it</Key>
      </>,
      keep,
    );
  }

  // Dialling, or the agents there being checked after an install.
  if (busy) return ends("busy", <>Connecting {code}</>,
    <div className="cm-checks" aria-live="polite">
      {installed ? (
        <>
          <CheckRow state="done">Connected to {code} over SSH</CheckRow>
          <CheckRow state="done">Installed Assieme’s service on {code}</CheckRow>
          <CheckRow state="running">Checking for Claude Code and Codex…</CheckRow>
        </>
      ) : <CheckRow state="running">Connecting to {code}…</CheckRow>}
    </div>,
    close,
  );

  if (result) {
    if (r === "ready") {
      const ag = result.agents;
      const usable = !ag || Object.values(ag).some((a) => a?.installed && a?.signed_in);
      const first = (["claude", "codex"] as AgentKind[]).find((k) => ag?.[k]?.installed) ?? "claude";
      const older = result.outdated && <p>Assieme there is older than this one.</p>;
      const update = () => setup(result.target);
      if (!usable) return ends("no-agent", marked("failed", <>No coding agent on {code}</>),
        <><p>A team there needs Claude Code or Codex.</p>{older}</>,
        <>
          {result.outdated && <TextAction onClick={update}>Update it</TextAction>}
          {close}
          <Key kind="primary" onClick={() => setInstalling({ agent: first, start: ag?.[first]?.installed ? "signin" : "install" })}>Set up a coding agent</Key>
        </>,
      );
      return ends("ready", marked("done", <>{code} is connected</>), older,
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
        <div className="cm-body">
          <p>Check that {k.address ?? code} shows this same {k.type} key:</p>
          <Box command={k.fingerprint} />
          <p>To see it there, run:</p>
          <Box command={`ssh-keygen -lf /etc/ssh/ssh_host_${k.type.toLowerCase()}_key.pub`} copy />
        </div>,
        <>
          <TextAction size="sm" onClick={onClose}>Cancel</TextAction>
          <Tooltip text="Trust and connect: saved in ~/.ssh/known_hosts, asked once">
            <Key kind="primary" disabled={busy} onClick={() => void remoteTrustHost(result.target, k.fingerprint).then(() => test(result.target), (e) => setError(errorText(e)))}>Trust and connect</Key>
          </Tooltip>
        </>,
      );
    }
    if (r === "host_key_changed") {
      const known = result.known_as ?? name;
      return ends("key-changed", marked("failed", <>{code}’s host key changed</>),
        <div className="cm-body">
          <p>Another machine may be answering in its place. Assieme did not connect and sent no data.</p>
          <p>If you reinstalled it, run this in Terminal, then connect again:</p>
          {/* zsh reads bare brackets as a pattern */}
          <Box command={`ssh-keygen -R ${known.includes("[") ? `'${known}'` : known}`} copy />
        </div>,
        <Key kind="primary" onClick={onClose}>Close</Key>,
      );
    }
    // `why` is what ssh said. Its list names every way in the server offers: the key is the cause only when no password or code is one.
    if (r !== "needs_login" && r !== "new_host_key") return ends("unreachable", marked("failed", <>{code} couldn’t be reached</>),
      <p className="cm-why">{noAnswer(result.target, result.why)}</p>,
      <>{close}<Key kind="primary" onClick={() => { setResult(null); setBack(true); }}>Check the address</Key></>,
    );
    const [title, words] = r === "new_host_key"
      ? [<>This Mac hasn’t connected to {code} before</>,
        <>SSH wants you to check {code}’s fingerprint once. Accept it in Terminal, then try again. Assieme never accepts a host key for you.</>]
      : /publickey/i.test(result.why ?? "") && !/password|keyboard-interactive/i.test(result.why!)
        ? [<>{code} refused your SSH key</>, <>{result.why!.replace(/\.$/, "")}.</>]
        : [<>{code} asks for a password</>,
          <>Assieme logs in with your SSH keys and agent, and never types a password. Log in once in Terminal to set up a key there, then test again.</>];
    return ends("login", marked("failed", title), <p className="cm-why">{words}</p>,
      <>
        <TextAction align="start" className="cm-left" onClick={terminal}>Show the SSH output</TextAction>
        {close}
        <Key kind="primary" disabled={busy} onClick={() => test(result.target)}>Try again</Key>
      </>,
    );
  }

  const machines = hosts?.machines ?? [];
  const ssh = hosts?.ssh ?? [];
  const typedBefore = machines.filter((m) => !ssh.some((h) => h.target === m.target));
  // a host that is set up, or also in the SSH config, already has its row above
  const tail = (hosts?.tailscale ?? []).filter((h) => !machines.some((m) => m.target === h.target) && !ssh.some((s) => s.target === h.target));
  const row = (target: string, label: string, address: string, tip?: string) => {
    const state = there.get(target);
    const m = machines.find((x) => x.target === target);
    const on = !byHand && picked === target;
    const words = <><code>{label}</code><span className="state">{state ?? address}</span></>;
    return (
      <div key={target} className={`cm-row${state === "Connected" ? " off" : ""}`}>
        {state === "Connected" ? (
          <div className="cm-choice">
            <span className="cm-words">{tip ? <Tooltip text={tip}><code tabIndex={0}>{label}</code></Tooltip> : <code>{label}</code>}<span className="state">{state}</span></span>
          </div>
        ) : (
          <Choice id={`cm-${target}`} checked={on} onChange={() => { setByHand(false); setPicked(target); }} tip={tip}>{words}</Choice>
        )}
        {m && (
          <MoreMenu label={`Actions for ${m.name}`}>
            <MenuItem onSelect={() => { setPicked(m.target); setByHand(false); void test(m.target); }}>Check the connection</MenuItem>
            <MenuItem onSelect={() => { setError(""); setRemoving(m.name); }}>Remove…</MenuItem>
          </MoreMenu>
        )}
      </div>
    );
  };
  return (
    <Sheet key="form" title="Connect a machine" onClose={onClose} close
      actions={
        <Tooltip text={chosen ? "Install: opens no port, then checks for Claude Code and Codex" : "Choose a machine first"}>
          <Key kind="primary" disabled={!chosen} onClick={() => test(chosen)}>Install and connect</Key>
        </Tooltip>
      }>
      <p>Agents there keep going while this Mac sleeps. Assieme installs its background service over SSH.</p>
      <div className="cm-list" role="radiogroup" aria-label="Machine">
        {ssh.map((h) => row(h.target, h.name ?? h.target, h.address, `${h.name ?? h.target}: from your SSH config`))}
        {typedBefore.map((m) => row(m.target, m.name, m.target === m.name ? "" : m.target))}
        {tail.length > 0 && (
          <div className="cm-group">
            <Tooltip text="On Tailscale: your private network, by name">
              <button type="button" aria-expanded={tailOpen} onClick={() => setTailOpen(!tailOpen)}>
                <span>On Tailscale</span>
                <span className="state">{tail.filter((h) => h.online).length} online</span>
                <svg className="chevron" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M9 18l6-6-6-6" /></svg>
              </button>
            </Tooltip>
            {tailOpen && tail.map((h) => row(h.target, h.name ?? h.target, h.online ? h.address : "Offline"))}
          </div>
        )}
        <div className="cm-row">
          <Choice id="cm-another" checked={byHand} onChange={() => { flushSync(() => setByHand(true)); document.getElementById("cm-typed")?.focus(); }}
            tip="Another machine: Tailscale names work too. Uses your SSH keys">
            <span>Another machine</span>
          </Choice>
        </div>
      </div>
      {byHand && (
        <div className="cm-fields">
          <TextField mono id="cm-typed" aria-label="Address" placeholder="user@address" value={typed} onChange={setTyped} />
          <Tooltip text="22: the SSH port">
            <input {...PLAIN_TEXT} className="ui-text-field-input mono cm-port" aria-label="Port" value={port} inputMode="numeric" onChange={(e) => setPort(e.target.value)} />
          </Tooltip>
        </div>
      )}
      {error && <p className="cm-line bad" role="status">{error}</p>}
    </Sheet>
  );
}
