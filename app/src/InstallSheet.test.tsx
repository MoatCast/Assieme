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
const chooser = () => screen.queryByRole("heading", { name: "Choose a coding agent" });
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

const open = async (start: "install" | "signin" = "install", st: SetupStatus | null = status(false, false), onClose = vi.fn()) => {
  render(<InstallSheet agent="claude" start={start} status={st} onClose={onClose} pollMs={1000} />);
  await flush();
  return onClose;
};

test("Install shows the command from the brain, not a copy, and nothing runs until it is pressed", async () => {
  await open();
  expect(chooser()).not.toBeNull();
  expect(screen.queryByText(COMMANDS.claude.install)).toBeNull();
  fireEvent.click(button("Show command"));
  expect(screen.getByText(COMMANDS.claude.install)).toBeInTheDocument();
  expect(b.installAgent).not.toHaveBeenCalled();
});

test("× at the choice starts nothing", async () => {
  const close = await open();
  fireEvent.click(button("Close"));
  await flush();
  expect(close).toHaveBeenCalled();
  expect(b.installAgent).not.toHaveBeenCalled();
  expect(b.signinAgent).not.toHaveBeenCalled();
});

test("Install starts the installer out of sight, and Stop installing stops it", async () => {
  const style = document.createElement("style");
  style.textContent = setupCss; // the terminal is hidden by its stylesheet, not by its class name alone
  document.head.append(style);
  const close = await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  expect(b.installAgent).toHaveBeenCalledWith("claude");
  screen.getByRole("heading", { name: "Setting up this Mac" });
  screen.getByText("About a minute");
  expect(screen.getByTestId("terminal").textContent).toBe("assieme:t7:typing");
  expect(document.querySelector(".setup-terminal")).not.toBeVisible();
  expect(screen.queryByRole("button", { name: "Show details" })).toBeNull();
  fireEvent.click(button("Stop installing"));
  await flush();
  expect(b.installStop).toHaveBeenCalledWith("t7");
  expect(close).toHaveBeenCalled();
  style.remove();
});

test("a failed Install call shows why and can be retried", async () => {
  b.installAgent.mockRejectedValueOnce(new Error("no runtime"));
  await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  screen.getByText(/no runtime/);
  expect(screen.queryByTestId("terminal")).toBeNull();
  expect(screen.queryByRole("button", { name: "Show details" })).toBeNull();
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
  screen.getByText("Finish in your browser.");
  expect(screen.getByTestId("terminal").textContent).toBe("assieme:t8:typing");
});

test("the setup commands not answering doesn't replace what to do next", async () => {
  b.setupCommands.mockRejectedValue(new Error("brain is away"));
  await open("signin", status(true, false));
  screen.getByText("Finish in your browser.");
  expect(screen.queryByText(/brain is away/)).toBeNull();
});

test("a terminal that ends is not enough: the agent must be found", async () => {
  await open();
  await finishInstall(); // status still says not installed
  expect(b.signinAgent).not.toHaveBeenCalled();
});

test("install failed says why, keeps the installer's words under Show details, and offers another agent", async () => {
  const close = await open();
  fireEvent.click(button("Install Claude Code"));
  await flush();
  act(() => printed.say("\x1b[1mcurl: (6) Could not resolve host: claude.ai\x1b[0m\r\n"));
  b.terminalState.mockResolvedValue("finished");
  await tick(1000);
  screen.getByText("Couldn’t reach claude.ai. Check your internet connection.");
  expect(document.querySelector(".setup-terminal")!.className).toContain("off");
  fireEvent.click(button("Show details"));
  expect(document.querySelector(".setup-terminal")!.className).not.toContain("off");
  expect(button("Hide details")).toHaveAttribute("aria-expanded", "true");
  fireEvent.click(button("Try again"));
  await flush();
  expect(b.installAgent).toHaveBeenCalledTimes(2);
  screen.getByText("About a minute");
  b.terminalState.mockResolvedValue("finished");
  await tick(1000);
  screen.getByText("The installer stopped before Claude Code was installed.");
  fireEvent.click(button("Choose another coding agent"));
  await flush();
  expect(chooser()).not.toBeNull();
  expect(screen.getByRole("radio", { name: /^Codex/ })).toBeChecked();
  expect(b.installAgent).toHaveBeenCalledTimes(2); // choosing again installs only on its own press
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

test("Sign in opens the sheet at its third step, with the sign-in link to copy", async () => {
  await open("signin", status(true, false));
  expect(b.signinAgent).toHaveBeenCalledWith("claude");
  expect(chooser()).toBeNull();
  screen.getByText("Apple’s developer tools");
  screen.getByText("Install Claude Code");
  screen.getByText("Finish in your browser.");
  expect(screen.queryByRole("button", { name: "Copy link" })).toBeNull();
  act(() => printed.say("Open https://claude.ai/oauth/authorize?code=true&client_id=1 to sign in\n"));
  button("Copy link");
  fireEvent.click(button("Open page again"));
  await flush();
  expect(b.signinAgent).toHaveBeenCalledTimes(2);
});

test("a sign-in on another machine opens no window here: it gives the link and says where a code goes", async () => {
  b.call.mockImplementation(async (m: string) => (m === "setup.signin_agent" ? { address: "gpu-box:t8" } : status(true, false)));
  render(<InstallSheet agent="claude" start="signin" status={null} machine="gpu-box" onClose={vi.fn()} pollMs={1000} />);
  await flush();
  screen.getByRole("heading", { name: "Setting up gpu-box" });
  screen.getByText("The link shows here in a moment.");
  act(() => printed.say("Open https://claude.ai/oauth/authorize?code=true&client_id=1 to sign in\n"));
  screen.getByText("Copy the link into your browser. If the page shows a code, paste it under Show details.");
  expect(screen.queryByText(/Apple’s developer tools/)).toBeNull(); // the machine may not be a Mac
  button("Copy link");
  button("Show details");
  expect(screen.queryByRole("button", { name: "Open page again" })).toBeNull();
});

test("a failed sign-in start shows why and can be tried again", async () => {
  b.signinAgent.mockRejectedValueOnce(new Error("not installed yet"));
  await open("signin", status(true, false));
  screen.getByText(/not installed yet/);
  fireEvent.click(button("Open page again"));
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

test("a sign-in that stopped offers another coding agent", async () => {
  for (const state of ["cancelled", "timed_out", "failed"] as const) {
    await open("signin", status(true, false));
    b.signinOutcome.mockResolvedValue(outcome(state));
    await tick(1000);
    expect(screen.queryByRole("button", { name: "Not now" })).toBeNull();
    fireEvent.click(button("Choose another coding agent"));
    await flush();
    expect(chooser()).not.toBeNull();
    cleanup();
  }
});

test("sign-in cancelled says so and Try again opens a new terminal", async () => {
  await open("signin", status(true, false));
  b.signinOutcome.mockResolvedValue(outcome("cancelled"));
  await tick(1000);
  screen.getByText("Sign-in was cancelled.");
  b.signinOutcome.mockResolvedValue(outcome("waiting"));
  fireEvent.click(button("Sign in"));
  await flush();
  expect(b.signinAgent).toHaveBeenCalledTimes(2);
  screen.getByText("Finish in your browser.");
});

test("sign-in timed out offers the page again", async () => {
  await open("signin", status(true, false));
  b.signinOutcome.mockResolvedValue(outcome("timed_out"));
  await tick(1000);
  screen.getByText("No sign-in after 5 minutes.");
  button("Sign in");
});

test("a plan without the agent names the account and offers another account or another agent", async () => {
  await open("signin", status(true, false));
  b.signinOutcome.mockResolvedValue(outcome("no_plan", { email: "dana@larkstudio.com" }));
  await tick(1000);
  screen.getByText("dana@larkstudio.com has no paid Claude plan.");
  button("See Claude plans");
  button("Use another account");
  fireEvent.click(button("Choose another coding agent"));
  await flush();
  expect(chooser()).not.toBeNull();
});

test("without an email the plan line still reads whole", async () => {
  await open("signin", status(true, false));
  b.signinOutcome.mockResolvedValue(outcome("no_plan"));
  await tick(1000);
  screen.getByText("This account has no paid Claude plan.");
});

test("another agent's plan line names the agent", async () => {
  b.signinOutcome.mockResolvedValue(outcome("no_plan", { email: "dana@larkstudio.com" }));
  render(<InstallSheet agent="codex" start="signin" status={status(false, false)} onClose={vi.fn()} pollMs={1000} />);
  await flush();
  await tick(1000);
  screen.getByText("dana@larkstudio.com’s plan doesn’t include Codex.");
  button("See ChatGPT plans");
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
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" }); // puts Install's hover text away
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
  button("Hide details");
});

test("with a link shown, or nothing said, Show details stays closed", async () => {
  await open("signin", status(true, false));
  act(() => printed.say("Open https://claude.ai/oauth/authorize?x=1 to sign in\n"));
  await tick(4000);
  expect(document.querySelector(".setup-terminal")!.className).toContain("off");
  fireEvent.click(button("Show details")); // the page can show a code to paste there
  expect(document.querySelector(".setup-terminal")!.className).not.toContain("off");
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
  screen.getByText("38 of 61 MB, about 30 seconds left");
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
  screen.getByText("About a minute");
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
  screen.getByText("Click Install in the macOS window. About 5 minutes.");
  b.installTools.mockRejectedValueOnce(new Error("no window"));
  fireEvent.click(button("Open window again"));
  await flush();
  screen.getByText(/no window/);
  fireEvent.click(button("Open window again"));
  await flush();
  expect(b.installTools).toHaveBeenCalledTimes(3);
  rerender(<InstallSheet agent="claude" start="install" status={status(false, false)} onClose={vi.fn()} pollMs={1000} />);
  await flush();
  expect(b.installAgent).toHaveBeenCalledWith("claude");
});
