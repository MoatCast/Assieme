import { useEffect, useRef, useState } from "react";
import type { ToolState } from "./setupScene";
import {
  installAgent, installProgress, installStop, installTools, openLink, setupCommands, setupStatus, signinAgent, signinOutcome, terminalState,
  type AgentKind, type InstallProgress, type SetupCommands, type SetupStatus, type SigninOutcome,
} from "./bridge";
import { kindName } from "./kinds";
import { installAgentOn, setupStatusOn, signinAgentOn } from "./remote";
import { USABLE } from "./SetupPage";
import Terminal from "./Terminal";
import { CheckRow, Key, Sheet, Spinner, TextAction } from "./ui";
import { errorText } from "./format";
import { usePoll } from "./usePoll";

type Step = "confirm" | "tools" | "installing" | "failed" | "signin";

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
    body: "This downloads Grok Build’s installer from x.ai and runs it. It works with a SpaceXSI or Cursor account, with limits on the free plan. If you have the older Cursor CLI, it stays available as cursor-agent, and the agent command opens Grok Build instead.",
    guide: "https://docs.grok.com/build/overview",
    guideName: "Grok Build’s install guide",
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

const STANDS: Record<SigninOutcome["state"], ToolState> = { waiting: "signing-in", signed_in: "ready", cancelled: "cancelled", timed_out: "timed-out", no_plan: "not-in-plan", failed: "failed" };
const SILENT_MS = 4000;

/** Installing an agent, then signing in to it, in a terminal the person can see. It sits in InstallSheet, which draws
 *  the sheet (Paper 2b "Setting up this Mac": one sheet for every step). status: a poll that tells when Apple's tools
 *  are there and when the sign-in worked. */
export default function InstallFlow({ agent, start, status, onDone, onSkip, pollMs = 2000, machine, confirmed = false, onChoose, onStage }: {
  agent: AgentKind;
  start: "install" | "signin";
  status: SetupStatus | null;
  onDone: () => void;
  onSkip: () => void;
  pollMs?: number;
  /** Another machine (step 15): it installs there, in a terminal on that machine. */
  machine?: string;
  /** The person already agreed to the install (Setup 2a): it begins at once and the sheet starts at "Installing". */
  confirmed?: boolean;
  /** "Choose another coding agent", offered when an install or a sign-in stopped. */
  onChoose?: () => void;
  /** How it stands, for the player on the stage behind the sheet. */
  onStage?: (state: ToolState) => void;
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

  // Apple's developer tools come first when this Mac lacks them: macOS shows its own window and the status says when it is done.
  const needsTools = !machine && status?.git === false;
  const openTools = async () => {
    setError("");
    try {
      await installTools();
    } catch (e) {
      setError(errorText(e));
    }
  };
  const begin = async (kind: "install" | "signin", skipTools = false) => {
    setError("");
    if (kind === "install" && needsTools && !skipTools) {
      setStep("tools");
      await openTools();
      return;
    }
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
      setProgress(null);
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

  const gitNow = status?.git === true;
  useEffect(() => { if (step === "tools" && gitNow) void begin("install", true); }, [step, gitNow]); // eslint-disable-line react-hooks/exhaustive-deps

  // The installer's download, when it prints amounts (npm doesn't): asked every pollMs, one question at a time.
  const [progress, setProgress] = useState<InstallProgress | null>(null);
  usePoll(async (live) => {
    const p = await installProgress(address!).catch(() => null); // an older service has no amounts: the step shows none
    if (live()) setProgress(p);
  }, pollMs, [address], step === "installing" && !!address && !machine);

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
    <TextAction size="sm" onClick={() => setDetails((d) => !d)} aria-expanded={details}>{details ? "Hide details" : "Show details"}</TextAction>
  );
  const stopped = () => void stopThen(onSkip);
  const notNow = <TextAction key="not-now" align="end" data-escape onClick={stopped}>Not now</TextAction>;
  const another = onChoose && <TextAction key="another" onClick={() => void stopThen(onChoose)}>Choose another coding agent</TextAction>;

  // The sheet holds one frame for every step. While a step runs it has no × and Escape does nothing: the footer's
  // Stop key ends it. Once a step stops, × and Escape do what Not now does.
  const o = outcome;
  const running = step === "tools" || step === "installing" || (step === "signin" && (!o || o.state === "waiting"));
  const phase = `${step}:${o?.state ?? ""}`;
  useEffect(() => { onStage?.(step === "failed" ? "failed" : step !== "signin" ? "installing" : o ? STANDS[o.state] : "signing-in"); }, [phase]); // eslint-disable-line react-hooks/exhaustive-deps
  const dialog = useRef<HTMLDivElement>(null);
  // Focus goes to the safe key of each step: the footer's last action.
  useEffect(() => {
    const root = dialog.current?.closest<HTMLElement>('[role="dialog"]');
    if (step === "confirm") return void root?.querySelector<HTMLElement>(`.sheet-actions .ui-key-primary${USABLE}`)?.focus(); // Install, once its command has loaded
    const keys = root?.querySelectorAll<HTMLElement>(`.sheet-actions button${USABLE}`);
    keys?.[keys.length - 1]?.focus();
  }, [phase, !!commands]); // eslint-disable-line react-hooks/exhaustive-deps

  if (step === "confirm") {
    const c = CONFIRM[agent];
    return (
      <Sheet size="md" title={`Install ${name}?`} close onClose={onSkip}
        actions={<>{notNow}<Key kind="primary" disabled={busy || !commands} onClick={() => void begin("install")}>Install {name}</Key></>}>
        <div ref={dialog} className="setup-sheet-content">
          <p>{c.body}</p>
          <div className="setup-card">
            <div className="command">
              <small>The exact command, if you want to check it</small>
              <pre>{commands?.[agent]?.install}</pre>
            </div>
            <p><TextAction size="sm" onClick={() => openLink(c.guide)}>{c.guideName}</TextAction>. Prefer another way? Install it yourself and Assieme will find it.</p>
          </div>
          {error && <p className="ready-error" role="alert">{error}</p>}
        </div>
      </Sheet>
    );
  }

  const failedInstall = step === "failed";
  const here = machine ?? "this Mac";
  const gitNowKnown = (status ?? there)?.git;
  const intro = step === "tools" ? `A team needs Apple’s developer tools for git. Then Assieme installs ${name} and you sign in.`
    : failedInstall ? `${name} didn’t install. Assieme stopped before signing in.`
    : step === "installing" ? `${name} goes in your home folder. Every agent on ${here} can use it once you sign in.`
    : `Sign in once and every agent on ${here} can use ${name}.`;
  const signinWord = o?.state === "cancelled" ? "Cancelled" : o?.state === "timed_out" ? "Timed out" : o?.state === "no_plan" ? `Plan doesn’t include ${name}`
    : o?.state === "failed" ? "Failed" : "";
  const list = (
    <div className="setup-sheet-list">
      {!machine && gitNowKnown !== undefined && (
        <CheckRow state={gitNowKnown ? "done" : step === "tools" ? "running" : "pending"}>
          {gitNowKnown ? "Apple’s developer tools installed" : step === "tools" ? "Installing Apple’s developer tools" : "Apple’s developer tools"}
        </CheckRow>
      )}
      <CheckRow state={step === "signin" ? "done" : failedInstall ? "failed" : step === "installing" ? "running" : "pending"}
        detail={failedInstall ? "Failed" : undefined}>{step === "signin" ? `${name} installed` : `Installing ${name}`}</CheckRow>
      <CheckRow state={step === "signin" ? (signinWord ? "failed" : "running") : "pending"}
        detail={signinWord || undefined}>Signing in to {name}</CheckRow>
    </div>
  );

  let cardName = name, right = "Installed", body: React.ReactNode, state: React.ReactNode = null, key: React.ReactNode = null, links: React.ReactNode = showDetails;
  let foot: React.ReactNode = <>{another}{notNow}</>;
  if (step === "tools") {
    cardName = "Apple’s developer tools";
    right = "Installing";
    body = "macOS shows its own window to install them. Choose Install there; it takes about 5 minutes and this sheet updates by itself. If you closed that window, open it again. Stop setup closes this sheet; the macOS window keeps installing.";
    links = null;
    state = error ? <span className="say bad" role="status">{error}</span> : <CheckRow state="running">Waiting for macOS to finish</CheckRow>;
    key = <Key size="sm" onClick={() => void openTools()}>Open the macOS window again</Key>;
    foot = <TextAction align="end" onClick={onSkip}>Stop setup</TextAction>;
  } else if (step === "installing") {
    right = "Installing";
    body = `Assieme is running ${INSTALLER[agent] ?? "the installer"}. It usually takes about a minute; this sheet updates by itself.`;
    const bytes = progress?.done != null && progress.total ? progress : null;
    state = error ? <span className="say bad" role="status">{error}</span>
      : bytes ? (
        <div className="download" role="status">
          <div>Downloading {name} <span>{`${mb(bytes.done!)} of ${mb(bytes.total!)} MB${bytes.eta_s != null ? `, ${left(bytes.eta_s)}` : ""}`}</span></div>
          <div className="setup-bar-track" role="progressbar" aria-label={`Downloading ${name}`} aria-valuemin={0} aria-valuemax={bytes.total!} aria-valuenow={bytes.done!}>
            <i style={{ width: `${Math.min(100, (bytes.done! / bytes.total!) * 100)}%` }} />
          </div>
        </div>
      ) : <span className="say"><Spinner label={null} />Installing {name}</span>;
    foot = <TextAction align="end" data-escape onClick={stopped}>Stop installing</TextAction>;
  } else if (failedInstall) {
    right = "Not installed";
    const unreachable = /resolve host|could not connect|network|offline|timed out/i.test(lastLine);
    body = error && !lastLine ? error : unreachable ? `The installer couldn’t reach ${HOST[agent] ?? "the internet"}. Check the internet connection, then try again.`
      : `The installer stopped before ${name} was installed. Try again.`;
    links = null;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("install")}>Try again</Key>;
  } else if (o?.state === "cancelled") {
    body = `${name} is installed. Sign in before using it with the team.`;
    state = <span className="say bad">Sign-in was cancelled</span>;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("signin")}>Try again</Key>;
  } else if (o?.state === "timed_out") {
    body = "Open the sign-in page again to continue setup.";
    state = <span className="say bad">No sign-in after 5 min</span>;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("signin")}>Open the sign-in page again</Key>;
    links = url && <TextAction size="sm" onClick={copyLink}>{copied ? "Copied" : "Copy link"}</TextAction>;
  } else if (o?.state === "no_plan") {
    body = `${o.email ? `You signed in as ${o.email}.` : "You signed in."} This account’s plan doesn’t include ${name}.`;
    links = <>{PLANS[agent] && <TextAction size="sm" onClick={() => openLink(PLANS[agent]!)}>See {PLAN_OF[agent]} plans</TextAction>}{showDetails}</>;
    state = <span className="say bad">{name} isn’t available on this plan</span>;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("signin")}>Sign in with another account</Key>;
  } else if (o?.state === "failed") {
    body = o.detail || `The sign-in didn’t finish.`;
    state = <span className="say bad">Sign-in didn’t work</span>;
    key = <Key kind="primary" disabled={busy} onClick={() => void begin("signin")}>Try again</Key>;
  } else {
    const link = <><code>{shortLink}</code> <TextAction size="sm" onClick={copyLink}>{copied ? "Copied" : "Copy link"}</TextAction></>;
    // On another machine the sign-in can't open a window here (bug 85).
    body = machine ? (url ? <>Open the link in your browser. If the page gives you a code, click Show details and paste it in the terminal. The link: {link}</> : `The sign-in runs on ${machine}. Its link shows here in a moment.`)
      : <>A browser window opens{url ? ` on ${new URL(url).host}` : ""}. Finish there; this updates by itself.{url && <> If no window opens, use this link: {link}</>}</>;
    state = error ? <span className="say bad" role="status">{error}</span> : <CheckRow state="running">Waiting for you in the browser</CheckRow>;
    key = <Key size="sm" disabled={busy} onClick={() => void begin("signin")}>Open the sign-in page again</Key>;
    foot = <TextAction align="end" data-escape onClick={stopped}>Cancel sign-in</TextAction>;
  }
  return (
    <Sheet size="md" title={`Setting up ${here}`} close={running ? null : true} onClose={running ? () => {} : stopped} actions={foot}>
      <div ref={dialog} className="setup-sheet-content">
        <p>{intro}</p>
        {list}
        <div className="setup-card">
          <div className="head"><b>{cardName}</b><span>{right}</span></div>
          <p>{body}</p>
          {links && <div className="links">{links}</div>}
          {failedInstall && (
            <div className="command">
              <small>The installer’s last line{showDetails}</small>
              {lastLine && <pre>{lastLine}</pre>}
            </div>
          )}
          {terminal}
          {(state || key) && <div className="state">{state}{key}</div>}
        </div>
      </div>
    </Sheet>
  );
}

const mb = (bytes: number) => Math.round(bytes / 1e6);
const left = (s: number) => (s < 60 ? `about ${Math.max(1, Math.round(s))} s left` : `about ${Math.round(s / 60)} min left`);
/** Who runs each installer, for "Assieme is running Anthropic’s installer from claude.ai." */
const INSTALLER: Partial<Record<AgentKind, string>> = {
  claude: "Anthropic’s installer from claude.ai", codex: "OpenAI’s installer from chatgpt.com",
  antigravity: "Google’s installer from antigravity.google", cursor: "Grok Build’s installer from x.ai",
  gemini: "npm, which installs Google’s Gemini CLI", opencode: "npm, which installs OpenCode",
};
const HOST: Partial<Record<AgentKind, string>> = { claude: "claude.ai", codex: "chatgpt.com", antigravity: "antigravity.google", cursor: "x.ai" };
const PLANS: Partial<Record<AgentKind, string>> = { claude: "https://claude.com/pricing", codex: "https://chatgpt.com/pricing" };
const PLAN_OF: Partial<Record<AgentKind, string>> = { claude: "Claude", codex: "ChatGPT" };
