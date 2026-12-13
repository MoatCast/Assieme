import { useEffect, useRef, useState } from "react";
import {
  installAgent, installStop, openLink, setupCommands, setupStatus, signinAgent, signinOutcome, terminalState,
  type AgentKind, type SetupCommands, type SetupStatus, type SigninOutcome,
} from "./bridge";
import { kindName } from "./kinds";
import { installAgentOn, setupStatusOn, signinAgentOn } from "./remote";
import Terminal from "./Terminal";
import { CheckRow, Key, Spinner, TextAction } from "./ui";
import { SheetHead } from "./SetupSheet";
import { errorText } from "./format";
import { usePoll } from "./usePoll";

type Step = "confirm" | "installing" | "failed" | "signin";

// Words and links for the confirmation, from Paper "v2 — Install agent: confirm" and the spec (section 3).
export const CONFIRM: Record<AgentKind, { body: string; guide: string; guideName: string }> = {
  claude: {
    body: "This downloads Anthropic’s installer from claude.ai and runs it. Claude Code goes in your home folder. You’ll need a paid Claude plan (Pro or above).",
    guide: "https://docs.claude.com/en/docs/claude-code/setup",
    guideName: "Anthropic’s install guide",
  },
  codex: {
    body: "This downloads OpenAI’s installer from chatgpt.com and runs it. Codex works with ChatGPT, with limits on the free plan.",
    guide: "https://developers.openai.com/codex/cli",
    guideName: "OpenAI’s install guide",
  },
  gemini: {
    body: "This installs Google’s Gemini CLI with npm, which comes with Node.js. Since June 2026 it needs a paid Gemini API key or a company Code Assist licence: a personal Google account can’t sign in to it.",
    guide: "https://github.com/google-gemini/gemini-cli",
    guideName: "Google’s install guide",
  },
  opencode: {
    body: "This installs OpenCode with npm, which comes with Node.js. It works with the model providers you sign in to.",
    guide: "https://opencode.ai/docs",
    guideName: "OpenCode’s install guide",
  },
  antigravity: {
    body: "This downloads Google’s installer from antigravity.google and runs it. Antigravity works with a Google account, including the free plan.",
    guide: "https://antigravity.google/product/antigravity-cli",
    guideName: "Google’s install guide",
  },
  cursor: {
    body: "This downloads Cursor’s installer from cursor.com and runs it. Cursor’s agent needs a Cursor account.",
    guide: "https://cursor.com/docs/cli/overview",
    guideName: "Cursor’s install guide",
  },
};

// Escape sequences: colours, cursor moves, titles and links. What's left is the text the person sees.
const ESCAPES = /\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[()][0-9A-B]|\x1b[=>78]/g;

/** The last sign-in link and one-time code a sign-in terminal printed, to repeat as plain text outside it.
 *  A link the agent wrapped is joined: its line is as wide as the widest line and the next line is one run of link text.
 *  shortcut: a lone word right after a link that fills the widest line is joined too; upgrade if an agent prints that. */
export function signinHints(printed: string): { url?: string; code?: string } {
  const lines = printed.replace(ESCAPES, "").split(/\r*\n/);
  const width = lines.reduce((w, l) => Math.max(w, l.length), 0);
  const text = lines.reduce((acc, line, i) =>
    lines[i - 1].length === width && /https?:\/\/[^\s"'<>]+$/.test(acc) && /^\s*[^\s"'<>]+\s*$/.test(line)
      ? acc + line.trim()
      : `${acc}\n${line}`);
  const url = text.match(/https?:\/\/[^\s"'<>]+/g)?.pop();
  const code = text.match(/\b[A-Z0-9]{4,}-[A-Z0-9]{4,}\b/g)?.filter((c) => /\d/.test(c)).pop();
  return { url, code };
}

const SILENT_MS = 4000;

export type FlowAction = { label: string; act: () => void; busy: boolean } | null;

/** Installing an agent, then signing in to it, in a terminal the person can see. It sits in InstallSheet, which draws
 *  the sheet's frame; onAction hands it the primary action. status: a poll that tells when the sign-in worked. */
export default function InstallFlow({ agent, start, status, onDone, onSkip, onAction, pollMs = 2000, machine, confirmed = false, onChoose }: {
  agent: AgentKind;
  start: "install" | "signin";
  status: SetupStatus | null;
  onDone: () => void;
  onSkip: () => void;
  onAction: (a: FlowAction) => void;
  pollMs?: number;
  /** Another machine (step 15): it installs there, in a terminal on that machine. */
  machine?: string;
  /** The person already agreed to the install (Setup 2a): it begins at once and the sheet starts at "Installing". */
  confirmed?: boolean;
  /** "Choose another coding agent", offered when an install failed or the plan lacks the agent. */
  onChoose?: () => void;
}) {
  const install = machine ? (a: AgentKind) => installAgentOn(a, machine) : installAgent;
  const signin = machine ? (a: AgentKind) => signinAgentOn(a, machine) : signinAgent;
  const statusNow = machine ? () => setupStatusOn(machine) : setupStatus;
  const [there, setThere] = useState<SetupStatus | null>(null); // a machine's own sign-in check: nobody else polls it
  const [step, setStep] = useState<Step>(start === "signin" ? "signin" : confirmed ? "installing" : "confirm");
  const [address, setAddress] = useState<string | null>(null);
  const [commands, setCommands] = useState<SetupCommands | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [printed, setPrinted] = useState(""); // the terminal's text: the sign-in link and code, the installer's last line
  const [outcome, setOutcome] = useState<SigninOutcome | null>(null); // the agent's own word on a sign-in (sheet only)
  const [details, setDetails] = useState(false); // the terminal stays mounted behind Show details, so its text is kept
  const [copied, setCopied] = useState(false);
  const hints = step === "signin" ? signinHints(printed) : {};
  const name = commands?.[agent]?.name ?? kindName(agent);

  useEffect(() => { void setupCommands().then(setCommands).catch((e) => setError(errorText(e))); }, []);

  const begin = async (kind: "install" | "signin") => {
    setError("");
    setBusy(true);
    if (kind === "signin") {
      setStep("signin");
      setAddress(null);
      setPrinted("");
      setOutcome(null);
    } else {
      setStep("installing");
      setAddress(null);
      setPrinted("");
    }
    try {
      const { address: a } = await (kind === "install" ? install : signin)(agent);
      setAddress(a);
      if (kind === "install") setStep("installing");
    } catch (e) {
      setError(errorText(e));
      if (kind === "install") setStep("failed");
    } finally {
      setBusy(false);
    }
  };
  const began = useRef(false); // React.StrictMode mounts effects twice in development
  useEffect(() => {
    if (!began.current && (start === "signin" || (start === "install" && confirmed))) {
      began.current = true;
      void begin(start);
    }
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // While the installer runs, ask about it every pollMs, one question at a time. A terminal that ends proves nothing
  // (the installer can fail after curl exits 0), so only a fresh status saying the agent is there moves on.
  useEffect(() => {
    if (step !== "installing" || !address) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      try {
        if ((await terminalState(address)) === "finished") {
          const found = (await statusNow()).agents[agent];
          if (stopped) return;
          setError("");
          if (!found?.installed) return setStep("failed");
          if (found.signed_in) return onDone();
          return void begin("signin");
        }
        if (!stopped) setError("");
      } catch (e) {
        if (!stopped) setError(`Couldn’t check the installer: ${errorText(e)}`);
      }
      if (!stopped) timer = setTimeout(poll, pollMs);
    };
    timer = setTimeout(poll, pollMs);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [step, address, agent, pollMs]); // eslint-disable-line react-hooks/exhaustive-deps

  // Stopping always works: if the terminal is already gone there is nothing left to stop.
  const stopThen = async (then: () => void) => {
    try {
      if (address) await installStop(address);
    } catch {
      /* already gone */
    }
    then();
  };

  useEffect(() => {
    if (!machine || step !== "signin") return;
    const timer = setInterval(() => void statusNow().then(setThere, () => {}), pollMs);
    return () => clearInterval(timer);
  }, [machine, step, pollMs]); // eslint-disable-line react-hooks/exhaustive-deps
  const signedIn = !!(status ?? there)?.agents[agent]?.signed_in;

  // In the sheet a sign-in ends by itself: the agent's own status says signed in, cancelled, timed out or no plan.
  const finished = useRef(false);
  usePoll(async (live) => {
    const next = await signinOutcome(agent, address!).catch(() => null); // the next poll asks again; the status poll still catches a sign-in
    if (next && live()) setOutcome(next);
    return next && next.state !== "waiting" ? false : undefined;
  }, pollMs, [address, agent], step === "signin" && !!address && !machine);
  // A command that waits for the keyboard before it opens a browser would leave the sheet waiting for nothing:
  // when the terminal has said something but shows no sign-in link after a few seconds, Show details opens itself.
  const saidRef = useRef("");
  saidRef.current = printed;
  useEffect(() => {
    if (step !== "signin" || !address) return;
    const t = setTimeout(() => {
      const said = saidRef.current.replace(ESCAPES, "").trim();
      if (said && !signinHints(saidRef.current).url) setDetails(true);
    }, SILENT_MS);
    return () => clearTimeout(t);
  }, [step, address]);
  const signedNow = signedIn || outcome?.state === "signed_in";
  useEffect(() => {
    if (step === "signin" && signedNow && !finished.current) {
      finished.current = true;
      void stopThen(onDone);
    }
  }, [step, signedNow]); // eslint-disable-line react-hooks/exhaustive-deps

  const primary: FlowAction = step === "confirm" ? { label: `Install ${name}`, act: () => void begin("install"), busy: busy || !commands }
    : step === "installing" ? { label: "Cancel", act: () => void stopThen(onSkip), busy: false }
    : step === "failed" ? { label: "Try again", act: () => void begin("install"), busy }
    : { label: "Done", act: () => void stopThen(onDone), busy: !signedIn };
  useEffect(() => { onAction(primary); }, [step, busy, !!commands, signedIn, address, name]); // eslint-disable-line react-hooks/exhaustive-deps

  const terminal = address && (
    <div className={details ? "sheet-terminal setup-terminal" : "sheet-terminal setup-terminal off"}>
      <Terminal key={address} session="assieme" address={address} typing
        onText={(t) => setPrinted((p) => (p + t).slice(-8000))} />
    </div>
  );

  const lastLine = printed.replace(ESCAPES, "").split(/\r?\n/).map((l) => l.trim()).filter(Boolean).pop() ?? "";
  const url = hints.url;
  const shortLink = (() => {
    if (!url) return "";
    try {
      const u = new URL(url);
      return `${u.host}${u.pathname.split("/").slice(0, 2).join("/")}/…`;
    } catch {
      return url.slice(0, 24) + "…";
    }
  })();
  const copyLink = () => void navigator.clipboard?.writeText(url!).then(() => setCopied(true), () => {});
  const showDetails = (
    <TextAction onClick={() => setDetails((d) => !d)} aria-expanded={details}>{details ? "Hide details" : "Show details ›"}</TextAction>
  );
  const notNow = <TextAction className="soft" data-escape onClick={() => void stopThen(onSkip)}>Not now</TextAction>;
  const another = onChoose && <TextAction onClick={() => void stopThen(onChoose)}>Choose another coding agent</TextAction>;
  const foot = (extra?: React.ReactNode) => <div className="setup-sheet-foot"><div className="setup-foot-links">{extra}{notNow}</div></div>;

  if (step === "confirm") {
    const c = CONFIRM[agent];
    return (
      <>
        <SheetHead id="install-title" title={`Install ${name}?`} onClose={onSkip} />
        <div className="setup-card">
          <p>{c.body}</p>
          <div className="command">
            <small>The exact command, if you want to check it</small>
            <pre>{commands?.[agent]?.install}</pre>
          </div>
          <p><TextAction onClick={() => openLink(c.guide)}>{c.guideName}</TextAction>. Prefer another way? Install it yourself and Assieme will find it.</p>
        </div>
        {error && <p className="ready-error" role="alert">{error}</p>}
        <div className="setup-sheet-foot">
          <div className="setup-foot-links">{notNow}</div>
          <div className="sheet-actions"><Key kind="primary" disabled={busy || !commands} onClick={() => void begin("install")}>Install {name}</Key></div>
        </div>
      </>
    );
  }

  const failedInstall = step === "failed";
  const o = outcome;
  const gitKnown = (status ?? there)?.git !== undefined;
  const list = (
    <div className="setup-sheet-list">
      {gitKnown && <CheckRow state={(status ?? there)!.git ? "done" : "pending"}>{(status ?? there)!.git ? "Apple’s developer tools installed" : "Apple’s developer tools"}</CheckRow>}
      <CheckRow state={step === "signin" ? "done" : failedInstall ? "failed" : "running"}>{step === "signin" ? `${name} installed` : `Installing ${name}`}</CheckRow>
      <CheckRow state={step === "signin" ? "running" : "pending"}>Signing in to {name}</CheckRow>
    </div>
  );
  const title = failedInstall ? `${name} did not install` : step === "installing" ? `Installing ${name}` : "Setting up this Mac";
  const subtitle = failedInstall ? "Setting up this Mac"
    : step === "installing" ? "This can take a minute. It may look still while it downloads. You can ignore any setup notes: Assieme will find it."
    : `Sign in once and every agent on this Mac can use ${name}, except agents in a container, which sign in once inside it.`;

  let right = "Installed ✓", body: React.ReactNode, state: React.ReactNode, key: React.ReactNode = null, links: React.ReactNode = showDetails;
  if (step === "installing") {
    right = "Installing…";
    body = "Assieme is downloading and installing it. The installer’s own window is behind Show details.";
    state = error ? <span className="say bad" role="status">{error}</span> : <span className="say"><Spinner label={null} />Installing {name}</span>;
  } else if (failedInstall) {
    right = "Not installed";
    const unreachable = /resolve host|could not connect|network|offline|timed out/i.test(lastLine);
    body = error && !lastLine ? error : unreachable ? "The installer couldn’t reach the internet. Check the connection, then try again."
      : `The installer stopped before ${name} was installed. Try again.`;
    state = null;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("install")}>Try again</Key>;
    links = (
      <div className="command">
        <small>The installer’s last line{"   "}{showDetails}</small>
        {lastLine && <pre>{lastLine}</pre>}
      </div>
    );
  } else if (o?.state === "cancelled") {
    body = `${name} is installed. Sign in before using it with the team.`;
    state = <span className="say bad">Sign-in was cancelled</span>;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("signin")}>Try again</Key>;
  } else if (o?.state === "timed_out") {
    body = "Open the sign-in page again to continue setup.";
    state = <span className="say bad">No sign-in after 5 min</span>;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("signin")}>Open the sign-in page again</Key>;
    links = url && <TextAction onClick={copyLink}>{copied ? "Copied" : "Copy link"}</TextAction>;
  } else if (o?.state === "no_plan") {
    body = `${o.email ? `You signed in as ${o.email}.` : "You signed in."} This account’s plan doesn’t include ${name}.`;
    state = <span className="say bad">{name} isn’t available on this plan</span>;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("signin")}>Sign in with another account</Key>;
  } else if (o?.state === "failed") {
    body = o.detail || `The sign-in didn’t finish.`;
    state = <span className="say bad">Sign-in didn’t work</span>;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("signin")}>Try again</Key>;
  } else {
    body = <>A browser window opens{url ? ` on ${new URL(url).host}` : ""}. Finish there; this updates by itself.{url && <> If no window opens, use this link: <code>{shortLink}</code> <TextAction onClick={copyLink}>{copied ? "Copied" : "Copy link"}</TextAction></>}</>;
    state = error ? <span className="say bad" role="status">{error}</span> : <span className="say"><Spinner label={null} />Waiting for you in the browser</span>;
    key = <Key size="sm" disabled={busy} onClick={() => void begin("signin")}>Open the sign-in page again</Key>;
  }
  return (
    <>
      <SheetHead id="install-title" title={title} subtitle={subtitle} onClose={() => void stopThen(onSkip)} />
      {list}
      <div className="setup-card">
        <div className="head"><b>{name}</b><span>{right}</span></div>
        <p>{body}</p>
        {links}
        {terminal}
        {(state || key) && <div className="state">{state}{key && <span className="sheet-actions">{key}</span>}</div>}
      </div>
      {foot(o?.state === "no_plan" || failedInstall ? another : null)}
    </>
  );
}
