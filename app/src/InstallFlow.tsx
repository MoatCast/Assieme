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
import { CheckRow, Key, Sheet, TextAction } from "./ui";
import { errorText } from "./format";
import { usePoll } from "./usePoll";

type Step = "tools" | "installing" | "failed" | "signin";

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
export default function InstallFlow({ agent, start, status, onDone, onSkip, pollMs = 2000, machine, onChoose, onStage }: {
  agent: AgentKind;
  start: "install" | "signin";
  status: SetupStatus | null;
  onDone: () => void;
  onSkip: () => void;
  pollMs?: number;
  /** Another machine (step 15): it installs there, in a terminal on that machine. */
  machine?: string;
  /** "Choose another coding agent", offered when an install or a sign-in stopped. */
  onChoose: () => void;
  /** How it stands, for the player on the stage behind the sheet. */
  onStage?: (state: ToolState) => void;
}) {
  const install = machine ? (a: AgentKind) => installAgentOn(a, machine) : installAgent;
  const signin = machine ? (a: AgentKind) => signinAgentOn(a, machine) : signinAgent;
  const statusNow = machine ? () => setupStatusOn(machine) : setupStatus;
  const [there, setThere] = useState<SetupStatus | null>(null); // a machine's own sign-in check: nobody else polls it
  const [step, setStep] = useState<Step>(start === "signin" ? "signin" : "installing");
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

  useEffect(() => { void setupCommands().then(setCommands, () => {}); }, []); // only for the agent's name, which `kindName` has too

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
    if (!began.current) {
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
  const copyLink = () => void navigator.clipboard?.writeText(url!).then(() => setCopied(true), () => {});
  const link = (label: string, onClick: () => void, disabled?: boolean) => <TextAction size="sm" align="start" disabled={disabled} onClick={onClick}>{label}</TextAction>;
  const copy = url && link(copied ? "Copied" : "Copy link", copyLink);
  const stopped = () => void stopThen(onSkip);
  const another = <TextAction key="another" align="start" className="setup-left" onClick={() => void stopThen(onChoose)}>Choose another coding agent</TextAction>;

  // The sheet holds one frame for every step. While a step runs it has no × and Escape does nothing: the footer's
  // Stop action ends it. Once a step stops, × and Escape close it.
  const o = outcome;
  const running = step === "tools" || step === "installing" || (step === "signin" && (!o || o.state === "waiting"));
  const phase = `${step}:${o?.state ?? ""}`;
  useEffect(() => { onStage?.(step === "failed" ? "failed" : step !== "signin" ? "installing" : o ? STANDS[o.state] : "signing-in"); }, [phase]); // eslint-disable-line react-hooks/exhaustive-deps
  const dialog = useRef<HTMLDivElement>(null);
  // Focus goes to the safe key of each step: the footer's last action.
  useEffect(() => {
    const root = dialog.current?.closest<HTMLElement>('[role="dialog"]');
    const keys = root?.querySelectorAll<HTMLElement>(`.sheet-actions button${USABLE}`);
    keys?.[keys.length - 1]?.focus();
  }, [phase]); // eslint-disable-line react-hooks/exhaustive-deps

  // The current step's mark, what is under it and the footer; the other two steps only have their mark.
  let warn = false, detail: string, links: React.ReactNode = null, bar: React.ReactNode = null;
  let offersDetails = false; // "Hide details" also shows whenever the terminal is open, so it can be closed again
  let foot: React.ReactNode;
  const key = (label: string, onClick: () => void) => <>{another}<Key kind="primary" disabled={busy} onClick={onClick}>{label}</Key></>;
  const signIn = (label: string) => key(label, () => void begin("signin"));
  const stop = (label: string, onClick: () => void) => <TextAction align="end" data-escape onClick={onClick}>{label}</TextAction>;
  if (step === "tools") {
    warn = !!error;
    detail = error || "Click Install in the macOS window. About 5 minutes.";
    links = link("Open window again", () => void openTools());
    foot = <TextAction align="end" onClick={onSkip}>Stop setup</TextAction>;
  } else if (step === "installing") {
    const bytes = !error && progress?.done != null && progress.total ? progress : null;
    detail = error || (bytes ? `${mb(bytes.done!)} of ${mb(bytes.total!)} MB${bytes.eta_s != null ? `, ${left(bytes.eta_s)}` : ""}` : "About a minute");
    bar = bytes && (
      <div className="setup-bar-track" role="progressbar" aria-label={`Downloading ${name}`} aria-valuemin={0} aria-valuemax={bytes.total!} aria-valuenow={bytes.done!}>
        <i style={{ width: `${Math.min(100, (bytes.done! / bytes.total!) * 100)}%` }} />
      </div>
    );
    foot = stop("Stop installing", stopped);
  } else if (step === "failed") {
    warn = true;
    const unreachable = /resolve host|could not connect|network|offline|timed out/i.test(lastLine);
    detail = unreachable ? `Couldn’t reach ${HOST[agent] ?? "the internet"}. Check your internet connection.`
      : error && !lastLine ? error : `The installer stopped before ${name} was installed.`;
    offersDetails = true;
    foot = key("Try again", () => void begin("install"));
  } else if (o?.state === "cancelled" || o?.state === "timed_out") {
    warn = true;
    detail = o.state === "cancelled" ? "Sign-in was cancelled." : "No sign-in after 5 minutes.";
    foot = signIn("Sign in");
  } else if (o?.state === "no_plan") {
    warn = true;
    detail = agent === "claude" ? `${o.email ?? "This account"} has no paid Claude plan.`
      : `${o.email ? `${o.email}’s plan` : "This account’s plan"} doesn’t include ${name}.`;
    links = PLANS[agent] && link(`See ${PLAN_OF[agent]} plans`, () => openLink(PLANS[agent]!));
    foot = signIn("Use another account");
  } else if (o?.state === "failed") {
    warn = true;
    detail = o.detail || "The sign-in didn’t finish.";
    offersDetails = true;
    foot = signIn("Sign in");
  } else {
    // On another machine the sign-in can't open a window here (bug 85).
    warn = !!error;
    detail = error || (!machine ? "Finish in your browser."
      : url ? "Copy the link into your browser. If the page shows a code, paste it under Show details." : "The link shows here in a moment.");
    offersDetails = true; // the page can show a code to paste in the terminal
    links = <>{!machine && link("Open page again", () => void begin("signin"), busy)}{copy}</>;
    foot = stop("Cancel sign-in", stopped);
  }
  const current = step === "tools" ? 0 : step === "signin" ? 2 : 1;
  const hasTools = (status ?? there)?.git;
  const steps = [machine ? null : "Apple’s developer tools", `Install ${name}`, "Sign in"];
  return (
    <Sheet size={details ? "md" : "sm"} title={`Setting up ${machine ?? "this Mac"}`} close={running ? null : true} onClose={running ? () => {} : stopped} actions={foot}>
      <div ref={dialog} className="setup-steps">
        {steps.map((label, i) => label && (i !== current ? (
          <CheckRow key={i} state={i < current && (i > 0 || hasTools) ? "done" : "pending"}>{label}</CheckRow>
        ) : (
          <div key={i} className="setup-step">
            <CheckRow state={warn ? "warn" : "running"}>{label}</CheckRow>
            <div className="under">
              <div role="status"><p>{detail}</p>{bar}</div>
              <div className="links">
                {links}
                {terminal && (offersDetails || details) && (
                  <TextAction size="sm" align="start" aria-expanded={details} onClick={() => setDetails((d) => !d)}>{details ? "Hide details" : "Show details"}</TextAction>
                )}
              </div>
            </div>
          </div>
        )))}
        {terminal}
      </div>
    </Sheet>
  );
}

const mb = (bytes: number) => Math.round(bytes / 1e6);
const left = (s: number) => {
  const [n, unit] = s < 60 ? [Math.max(1, Math.round(s)), "second"] : [Math.round(s / 60), "minute"];
  return `about ${n} ${unit}${n === 1 ? "" : "s"} left`;
};
const HOST: Partial<Record<AgentKind, string>> = { claude: "claude.ai", codex: "chatgpt.com", antigravity: "antigravity.google", cursor: "x.ai" };
const PLANS: Partial<Record<AgentKind, string>> = { claude: "https://claude.com/pricing", codex: "https://chatgpt.com/pricing" };
const PLAN_OF: Partial<Record<AgentKind, string>> = { claude: "Claude", codex: "ChatGPT" };
