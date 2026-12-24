import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { SetupStatus, SigninOutcome } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
const printed = vi.hoisted(() => ({ say: (_t: string) => {} }));
vi.mock("./Terminal", () => ({
  default: ({ session, address, typing, onText }: { session: string; address: string; typing?: boolean; onText?: (t: string) => void }) => {
    if (onText) printed.say = onText;
    return <div data-testid="terminal">{`${session}:${address}:${typing ? "typing" : "watch"}`}</div>;
  },
}));

import InstallSheet from "./InstallSheet";
import { button, flush } from "./test/helpers";
import setupCss from "./Setup.css?raw";

const COMMANDS = {
  claude: { name: "Claude Code", install: "curl -fsSL https://example.test/from-the-brain.sh | bash", signin: "claude auth login", status: "claude auth status" },
  codex: { name: "Codex", install: "curl -fsSL https://example.test/codex.sh | sh", signin: "codex login", status: "codex login status" },
};
const status = (installed: boolean, signed_in: boolean): SetupStatus => ({
  git: true, agents: { claude: { installed, signed_in }, codex: { installed: false, signed_in: false } },
});
const outcome = (state: SigninOutcome["state"], extra: Partial<SigninOutcome> = {}): SigninOutcome => ({ state, email: null, detail: "", ...extra });
const tick = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });

beforeEach(() => {
  vi.useFakeTimers();
  Object.values(b).forEach((f) => f.mockReset());
  b.setupCommands.mockResolvedValue(COMMANDS);
  b.installAgent.mockResolvedValue({ address: "t7" });
  b.signinAgent.mockResolvedValue({ address: "t8" });
  b.terminalState.mockResolvedValue("running");
  b.installStop.mockResolvedValue({ ok: true });
  b.setupStatus.mockResolvedValue(status(false, false));
  b.signinOutcome.mockResolvedValue(outcome("waiting"));
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const open = async (start: "install" | "signin" = "install", st: SetupStatus | null = status(false, false), onClose = vi.fn(),
  more: { confirmed?: boolean; onChoose?: () => void } = {}) => {
  render(<InstallSheet agent="claude" start={start} status={st} onClose={onClose} pollMs={1000} {...more} />);
  await flush();
  return onClose;
};

test("Install shows the command from the brain, not a copy", async () => {
  await open();
  screen.getByText("Install Claude Code?");
  screen.getByText(/This downloads Anthropic’s installer from claude\.ai and runs it\. Claude Code goes in your home folder\. You’ll need a paid Claude plan \(Pro or above\)\./);
  screen.getByText("The exact command, if you want to check it");
  expect(screen.getByText(COMMANDS.claude.install)).toBeInTheDocument();
  screen.getByText(/Prefer another way\? Install it yourself and Assieme will find it\./);
  fireEvent.click(button("Anthropic’s install guide"));
  expect(b.openLink).toHaveBeenCalledWith(expect.stringContaining("https://"));
});

test("Not now starts nothing", async () => {
  const close = await open();
  fireEvent.click(button("Not now"));
  await flush();
  expect(close).toHaveBeenCalled();
  expect(b.installAgent).not.toHaveBeenCalled();
  expect(b.signinAgent).not.toHaveBeenCalled();
});

test("Install starts the installer behind Show details, and Not now stops it", async () => {
  const style = document.createElement("style");
  style.textContent = setupCss; // the terminal is hidden by its stylesheet, not by its class name alone
  document.head.append(style);
  const close = await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  expect(b.installAgent).toHaveBeenCalledWith("claude");
  screen.getByRole("heading", { name: "Setting up this Mac" });
  screen.getByText("Assieme is running Anthropic’s installer from claude.ai. It usually takes about a minute; this sheet updates by itself.");
  expect(screen.getByTestId("terminal").textContent).toBe("assieme:t7:typing");
  expect(document.querySelector(".setup-terminal")).not.toBeVisible();
  fireEvent.click(button("Show details"));
  expect(document.querySelector(".setup-terminal")).toBeVisible();
  fireEvent.click(button("Stop installing"));
  await flush();
  expect(b.installStop).toHaveBeenCalledWith("t7");
  expect(close).toHaveBeenCalled();
  style.remove();
});

test("already agreed to in Choose a coding agent, the install begins at once", async () => {
  await open("install", status(false, false), vi.fn(), { confirmed: true });
  expect(b.installAgent).toHaveBeenCalledTimes(1);
  screen.getByRole("heading", { name: "Setting up this Mac" });
  screen.getByText("Installing Claude Code", { selector: ".say" });
  expect(screen.queryByText("The exact command, if you want to check it")).toBeNull();
});

test("a failed Install call shows why and can be retried", async () => {
  b.installAgent.mockRejectedValueOnce(new Error("no runtime"));
  await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  screen.getByText("Claude Code didn’t install. Assieme stopped before signing in.");
  screen.getByText("Not installed");
  screen.getByText(/no runtime/);
  expect(screen.queryByTestId("terminal")).toBeNull();
  fireEvent.click(button("Try again"));
  await flush();
  expect(screen.getByTestId("terminal")).toBeInTheDocument();
});

const finishInstall = async () => {
  fireEvent.click(button("Install Claude Code"));
  await flush();
  b.terminalState.mockResolvedValue("finished");
  await tick(1000);
};

test("install moves to sign-in when the agent is found", async () => {
  await open();
  b.setupStatus.mockResolvedValue(status(true, false));
  await finishInstall();
  expect(b.signinAgent).toHaveBeenCalledWith("claude");
  screen.getByRole("heading", { name: "Setting up this Mac" });
  screen.getByText("Sign in once and every agent on this Mac can use Claude Code.");
  screen.getByText("Waiting for you in the browser");
  expect(screen.getByTestId("terminal").textContent).toBe("assieme:t8:typing");
});

test("a terminal that ends is not enough: the agent must be found", async () => {
  await open();
  await finishInstall(); // status still says not installed
  expect(b.signinAgent).not.toHaveBeenCalled();
});

test("install failed names the agent, shows the installer's last line, and offers another agent", async () => {
  const choose = vi.fn();
  const close = await open("install", status(false, false), vi.fn(), { onChoose: choose });
  fireEvent.click(button("Install Claude Code"));
  await flush();
  act(() => printed.say("\x1b[1mcurl: (6) Could not resolve host: claude.ai\x1b[0m\r\n"));
  b.terminalState.mockResolvedValue("finished");
  await tick(1000);
  screen.getByText("Claude Code didn’t install. Assieme stopped before signing in.");
  screen.getByText("The installer couldn’t reach claude.ai. Check the internet connection, then try again.");
  screen.getByText("curl: (6) Could not resolve host: claude.ai");
  fireEvent.click(button("Try again"));
  await flush();
  expect(b.installAgent).toHaveBeenCalledTimes(2);
  screen.getByText("Installing Claude Code", { selector: ".say" });
  b.terminalState.mockResolvedValue("finished");
  await tick(1000);
  fireEvent.click(button("Choose another coding agent"));
  await flush();
  expect(choose).toHaveBeenCalledTimes(1);
  expect(close).not.toHaveBeenCalled();
});

test("signed in already skips the sign-in step", async () => {
  const close = await open();
  b.setupStatus.mockResolvedValue(status(true, true));
  await finishInstall();
  expect(b.signinAgent).not.toHaveBeenCalled();
  expect(close).toHaveBeenCalled();
});

test("the terminal is only asked while it runs, one question at a time", async () => {
  await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  b.terminalState.mockReturnValue(new Promise(() => {}));
  await tick(10000);
  expect(b.terminalState).toHaveBeenCalledTimes(1);
});

test("a terminal that can't be checked says so", async () => {
  await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  b.terminalState.mockRejectedValue(new Error("gone quiet"));
  await tick(1000);
  screen.getByText(/gone quiet/);
});

test("Sign in opens the sheet at sign-in, with the link repeated as plain text", async () => {
  await open("signin", status(true, false));
  expect(b.signinAgent).toHaveBeenCalledWith("claude");
  expect(screen.queryByText("Install Claude Code?")).toBeNull();
  screen.getByText("Claude Code installed");
  screen.getByText("Signing in to Claude Code");
  act(() => printed.say("Open https://claude.ai/oauth/authorize?code=true&client_id=1 to sign in\n"));
  screen.getByText(/A browser window opens on claude\.ai\. Finish there; this updates by itself\./);
  screen.getByText("claude.ai/oauth/…");
  expect(button("Copy link")).toBeTruthy();
});

test("a sign-in on another machine opens no window here: it gives the link and says where a code goes", async () => {
  b.call.mockImplementation(async (m: string) => (m === "setup.signin_agent" ? { address: "gpu-box:t8" } : status(true, false)));
  render(<InstallSheet agent="claude" start="signin" status={null} machine="gpu-box" onClose={vi.fn()} pollMs={1000} />);
  await flush();
  screen.getByRole("heading", { name: "Setting up gpu-box" });
  screen.getByText("Sign in once and every agent on gpu-box can use Claude Code.");
  screen.getByText("The sign-in runs on gpu-box. Its link shows here in a moment.");
  act(() => printed.say("Open https://claude.ai/oauth/authorize?code=true&client_id=1 to sign in\n"));
  screen.getByText(/^Open the link in your browser\. If the page gives you a code, click Show details and paste it in the terminal\. The link:/);
  expect(screen.queryByText(/Apple’s developer tools/)).toBeNull(); // the machine may not be a Mac
  expect(button("Copy link")).toBeTruthy();
  expect(screen.queryByText(/browser window opens/)).toBeNull();
});

test("a failed sign-in start shows why and can be tried again", async () => {
  b.signinAgent.mockRejectedValueOnce(new Error("not installed yet"));
  await open("signin", status(true, false));
  screen.getByText(/not installed yet/);
  fireEvent.click(button("Open the sign-in page again"));
  await flush();
  expect(screen.getByTestId("terminal")).toBeInTheDocument();
});

test("a sign-in that works closes the sheet and stops its terminal", async () => {
  const close = await open("signin", status(true, false));
  b.signinOutcome.mockResolvedValue(outcome("signed_in", { email: "dana@larkstudio.com" }));
  await tick(1000);
  expect(b.installStop).toHaveBeenCalledWith("t8");
  expect(close).toHaveBeenCalledTimes(1);
});

test("the status poll also ends a sign-in, for a machine or an older service", async () => {
  const close = vi.fn();
  const { rerender } = render(<InstallSheet agent="claude" start="signin" status={status(true, false)} onClose={close} pollMs={1000} />);
  await flush();
  expect(close).not.toHaveBeenCalled();
  rerender(<InstallSheet agent="claude" start="signin" status={status(true, true)} onClose={close} pollMs={1000} />);
  await flush();
  expect(close).toHaveBeenCalledTimes(1);
});

test("a sign-in that stopped offers another coding agent and Not now", async () => {
  for (const state of ["cancelled", "timed_out", "failed"] as const) {
    const choose = vi.fn();
    await open("signin", status(true, false), vi.fn(), { onChoose: choose });
    b.signinOutcome.mockResolvedValue(outcome(state));
    await tick(1000);
    button("Not now");
    fireEvent.click(button("Choose another coding agent"));
    await flush();
    expect(choose).toHaveBeenCalledTimes(1);
    cleanup();
  }
});

test("sign-in cancelled says so and Try again opens a new terminal", async () => {
  await open("signin", status(true, false));
  b.signinOutcome.mockResolvedValue(outcome("cancelled"));
  await tick(1000);
  screen.getByText("Claude Code is installed. Sign in before using it with the team.");
  screen.getByText("Sign-in was cancelled");
  b.signinOutcome.mockResolvedValue(outcome("waiting"));
  fireEvent.click(button("Try again"));
  await flush();
  expect(b.signinAgent).toHaveBeenCalledTimes(2);
  screen.getByText("Waiting for you in the browser");
});

test("sign-in timed out offers the page again", async () => {
  await open("signin", status(true, false));
  b.signinOutcome.mockResolvedValue(outcome("timed_out"));
  await tick(1000);
  screen.getByText("Open the sign-in page again to continue setup.");
  screen.getByText("No sign-in after 5 min");
  expect(button("Open the sign-in page again")).toBeTruthy();
});

test("a plan without the agent names the account and offers another account or another agent", async () => {
  const choose = vi.fn();
  await open("signin", status(true, false), vi.fn(), { onChoose: choose });
  b.signinOutcome.mockResolvedValue(outcome("no_plan", { email: "dana@larkstudio.com" }));
  await tick(1000);
  screen.getByText("You signed in as dana@larkstudio.com. This account’s plan doesn’t include Claude Code.");
  screen.getByText("Claude Code isn’t available on this plan");
  button("Sign in with another account");
  fireEvent.click(button("Choose another coding agent"));
  await flush();
  expect(choose).toHaveBeenCalledTimes(1);
});

test("without an email the plan line still reads whole", async () => {
  await open("signin", status(true, false));
  b.signinOutcome.mockResolvedValue(outcome("no_plan"));
  await tick(1000);
  screen.getByText("You signed in. This account’s plan doesn’t include Claude Code.");
});

test("the outcome is asked only while waiting, one question at a time", async () => {
  await open("signin", status(true, false));
  b.signinOutcome.mockReturnValue(new Promise(() => {}));
  await tick(10000);
  expect(b.signinOutcome.mock.calls.length).toBeLessThan(3);
  expect(b.signinOutcome).toHaveBeenCalledWith("claude", "t8");
});

test("closing always works, even if the terminal can't be stopped", async () => {
  b.installStop.mockRejectedValue(new Error("already gone"));
  const close = await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  fireEvent.click(button("Stop installing"));
  await flush();
  expect(close).toHaveBeenCalledTimes(1);
});

test("signing in starts one terminal even when React mounts twice", async () => {
  render(<StrictMode><InstallSheet agent="claude" start="signin" status={status(true, false)} onClose={vi.fn()} pollMs={1000} /></StrictMode>);
  await flush();
  expect(b.signinAgent).toHaveBeenCalledTimes(1);
});

test("it is a modal dialog, with focus on the primary action at the confirmation and on Stop installing while it runs", async () => {
  await open();
  expect(screen.getByRole("dialog").getAttribute("aria-modal")).toBe("true");
  expect(document.activeElement).toBe(button("Install Claude Code"));
  fireEvent.click(button("Install Claude Code"));
  await flush();
  expect(document.activeElement).toBe(button("Stop installing"));
});

test("Escape and × close the confirmation, but do nothing while a step runs", async () => {
  const close = await open();
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  await flush();
  expect(close).toHaveBeenCalledTimes(1);
  expect(b.installAgent).not.toHaveBeenCalled();
  cleanup();
  const close2 = await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  expect(screen.queryByRole("button", { name: "Close" })).toBeNull();
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  await flush();
  expect(close2).not.toHaveBeenCalled();
  expect(b.installStop).not.toHaveBeenCalled();
  fireEvent.click(button("Stop installing"));
  await flush();
  expect(b.installStop).toHaveBeenCalledWith("t7");
  expect(close2).toHaveBeenCalledTimes(1);
});

test("once a sign-in stops, × and Escape work again", async () => {
  const close = await open("signin", status(true, false));
  b.signinOutcome.mockResolvedValue(outcome("cancelled"));
  await tick(1000);
  fireEvent.click(button("Close"));
  await flush();
  expect(close).toHaveBeenCalledTimes(1);
});

test("Tab stays inside the sheet", async () => {
  await open();
  const first = button("Close");
  const last = button("Install Claude Code");
  last.focus();
  fireEvent.keyDown(last, { key: "Tab" });
  expect(document.activeElement).toBe(first);
  fireEvent.keyDown(first, { key: "Tab", shiftKey: true });
  expect(document.activeElement).toBe(last);
});

test("focus goes back to the opener when the sheet closes", async () => {
  const opener = document.createElement("button");
  document.body.append(opener);
  opener.focus();
  await open();
  expect(document.activeElement).not.toBe(opener);
  cleanup();
  expect(document.activeElement).toBe(opener);
  opener.remove();
});

test("a sign-in terminal that talks but shows no link opens Show details by itself", async () => {
  await open("signin", status(true, false));
  const box = () => document.querySelector(".setup-terminal")!;
  expect(box().className).toContain("off");
  act(() => printed.say("Select login method:\n 1. Claude account\n"));
  await tick(4000);
  expect(box().className).not.toContain("off");
});

test("with a link shown, or nothing said, Show details stays closed", async () => {
  await open("signin", status(true, false));
  act(() => printed.say("Open https://claude.ai/oauth/authorize?x=1 to sign in\n"));
  await tick(4000);
  expect(document.querySelector(".setup-terminal")!.className).toContain("off");
  cleanup();
  await open("signin", status(true, false));
  await tick(4000);
  expect(document.querySelector(".setup-terminal")!.className).toContain("off");
});

test("install progress with amounts shows megabytes, time left and a progress bar", async () => {
  b.installProgress.mockResolvedValue({ done: 38e6, total: 61e6, eta_s: 30 });
  await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  await tick(1000);
  screen.getByText("Downloading Claude Code");
  screen.getByText("38 of 61 MB, about 30 s left");
  const bar = screen.getByRole("progressbar", { name: "Downloading Claude Code" });
  expect(bar.getAttribute("aria-valuenow")).toBe("38000000");
  expect(bar.getAttribute("aria-valuemax")).toBe("61000000");
  expect(b.installProgress).toHaveBeenCalledWith("t7");
});

test("install progress without amounts (npm prints none) shows the step without a percentage", async () => {
  b.installProgress.mockResolvedValue({ done: null, total: null, eta_s: null });
  await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  await tick(1000);
  screen.getByText("Installing Claude Code", { selector: ".say" });
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(screen.queryByText(/ of .* MB/)).toBeNull();
});

test("without Apple’s developer tools the sheet opens macOS’s installer first, then installs the agent", async () => {
  b.installTools.mockResolvedValue(undefined);
  const noGit = { ...status(false, false), git: false };
  const { rerender } = render(<InstallSheet agent="claude" start="install" status={noGit} onClose={vi.fn()} pollMs={1000} />);
  await flush();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  expect(b.installTools).toHaveBeenCalledTimes(1);
  expect(b.installAgent).not.toHaveBeenCalled();
  screen.getByText("Waiting for macOS to finish");
  fireEvent.click(button("Open the macOS window again"));
  await flush();
  expect(b.installTools).toHaveBeenCalledTimes(2);
  rerender(<InstallSheet agent="claude" start="install" status={status(false, false)} onClose={vi.fn()} pollMs={1000} />);
  await flush();
  expect(b.installAgent).toHaveBeenCalledWith("claude");
});
