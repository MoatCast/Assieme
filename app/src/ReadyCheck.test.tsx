import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { SetupStatus } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("./InstallSheet", () => ({
  default: ({ agent, start, confirmed, onChoose, onClose }: { agent: string; start: string; confirmed?: boolean; onChoose?: () => void; onClose: () => void }) => (
    <div role="dialog" aria-label="install sheet">
      {`sheet ${agent} at ${start}${confirmed ? " confirmed" : ""}`}
      <button type="button" onClick={onChoose}>choose another</button><button type="button" onClick={onClose}>close sheet</button>
    </div>
  ),
}));

import ReadyCheck, { readyCheck } from "./ReadyCheck";
import { button, flush } from "./test/helpers";

const NOT = { installed: false, signed_in: false };
const st = (git: boolean, agents: SetupStatus["agents"]): SetupStatus => ({ git, agents });
const row = (id: string) => screen.getByTestId(`ready-${id}`);
/** What pointing at this element says. */
const tipOf = (el: Element) => document.getElementById(el.getAttribute("aria-describedby")!)!.textContent;
const what = (id: string) => row(id).querySelector<HTMLElement>(".ready-what")!;
const title = (name: string) => screen.getByRole("heading", { name });

beforeEach(() => {
  Object.values(b).forEach((f) => f.mockReset());
  b.projectsList.mockResolvedValue({ projects: [
    { path: "/Users/me/checkout-service", name: "checkout-service", git: true, last_used: null },
    { path: "/Users/me/docs-site", name: "docs-site", git: true, last_used: null },
    { path: "/Users/me/ml-pipeline", name: "ml-pipeline", git: true, last_used: null },
    { path: "/Users/me/notes", name: "notes", git: false, last_used: null },
  ] });
  b.teamPresets.mockResolvedValue({ recent: [] });
  b.installTools.mockResolvedValue({ ok: true });
  b.setupCommands.mockResolvedValue({ claude: { name: "Claude Code", install: "curl -fsSL https://claude.ai/install.sh | bash", signin: "", status: "" } });
});

const show = async (status: SetupStatus, props: Partial<Parameters<typeof ReadyCheck>[0]> = {}) => {
  b.setupStatus.mockResolvedValue(status);
  const p = { onContinue: vi.fn(), onBack: vi.fn(), onCancel: vi.fn(), ...props };
  render(<ReadyCheck {...p} />);
  await flush();
  return p;
};

test("everything ready: one line for tools, agents and projects, and Continue", async () => {
  const p = await show(st(true, { claude: { installed: true, signed_in: true }, codex: { installed: true, signed_in: false } }));
  title("This Mac is ready");
  expect(screen.getAllByRole("listitem")).toHaveLength(4);
  expect(tipOf(what("tools"))).toBe("Installed");
  act(() => what("claude").focus());
  expect(screen.getByRole("tooltip")).toHaveTextContent("Installed and signed in");
  expect(screen.queryByText(/Required/)).toBeNull();
  const optional = within(row("codex")).getByText("Optional");
  expect(optional).toHaveAttribute("tabindex", "0");
  expect(tipOf(optional)).toBe("Claude Code is enough to start");
  within(row("projects")).getByText("3 projects");
  expect(tipOf(what("projects"))).toBe("checkout-service, docs-site and ml-pipeline");
  fireEvent.click(button("Continue"));
  expect(p.onContinue).toHaveBeenCalledTimes(1);
});

test("more than three projects name three and count the rest", async () => {
  b.projectsList.mockResolvedValue({ projects: ["a", "b", "c", "d", "e"].map((n) => ({ path: `/x/${n}`, name: n, git: true, last_used: null })) });
  await show(st(true, { claude: { installed: true, signed_in: true } }));
  within(row("projects")).getByText("5 projects");
  expect(tipOf(what("projects"))).toBe("a, b, c and 2 more");
});

test("the page says where it is: 2 of 4, and Back and Cancel are its own", async () => {
  const p = await show(st(true, { claude: { installed: true, signed_in: true } }));
  screen.getByText("2 of 4 · This Mac");
  fireEvent.click(button("‹ Back"));
  fireEvent.click(button("Cancel"));
  expect(p.onBack).toHaveBeenCalled();
  expect(p.onCancel).toHaveBeenCalled();
});

test("Escape is Cancel", async () => {
  const p = await show(st(true, { claude: { installed: true, signed_in: true } }));
  fireEvent.keyDown(button("Continue"), { key: "Escape" });
  expect(p.onCancel).toHaveBeenCalledTimes(1);
});

test("focus starts on the ivory key", async () => {
  await show(st(true, { claude: { installed: true, signed_in: true } }));
  expect(button("Continue")).toHaveFocus();
});

test("Sign in on a row opens the setting-up sheet at sign-in", async () => {
  await show(st(true, { claude: { installed: true, signed_in: true }, codex: { installed: true, signed_in: false } }));
  fireEvent.click(within(row("codex")).getByRole("button", { name: "Sign in" }));
  screen.getByText("sheet codex at signin");
  fireEvent.click(button("close sheet"));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("with no coding agent: one Coding agent row, Continue off and why, and the choice waits for the person", async () => {
  const p = await show(st(true, { claude: NOT, codex: NOT }));
  expect(screen.queryByRole("dialog")).toBeNull(); // 2a no longer opens by itself
  title("Choose a coding agent");
  within(row("agent")).getByText("Coding agent");
  expect(button("Continue")).toHaveAttribute("aria-disabled", "true");
  expect(tipOf(button("Continue"))).toBe("Choose a coding agent first");
  fireEvent.click(button("Continue"));
  expect(p.onContinue).not.toHaveBeenCalled();
  expect(document.querySelectorAll(".ui-key-primary")).toHaveLength(1);
  expect(button("Choose…")).toHaveFocus();
  fireEvent.click(button("Choose…"));
  screen.getByRole("heading", { name: "Which coding agent should your team use?" });
  fireEvent.click(button("Not now"));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("an installed agent that isn't signed in does not block Continue", async () => {
  const p = await show(st(true, { claude: { installed: true, signed_in: false }, codex: NOT }));
  title("Sign in to Claude Code");
  within(row("claude")).getByText("Needs you:");
  expect(button("Sign in")).toHaveClass("ui-key-primary");
  expect(document.querySelectorAll(".ui-key-primary")).toHaveLength(1);
  expect(button("Sign in")).toHaveFocus();
  expect(button("Continue")).not.toHaveClass("ui-key-primary");
  fireEvent.click(button("Continue"));
  expect(p.onContinue).toHaveBeenCalled();
});

test("two installed agents, both signed out: only the first Sign in is ivory", async () => {
  await show(st(true, { claude: { installed: true, signed_in: false }, codex: { installed: true, signed_in: false } }));
  expect(within(row("claude")).getByRole("button")).toHaveClass("ui-key-primary");
  expect(within(row("codex")).getByRole("button")).not.toHaveClass("ui-key-primary");
});

test("choosing Install in the sheet starts the install already confirmed", async () => {
  await show(st(true, { claude: NOT, codex: NOT }));
  fireEvent.click(button("Choose…"));
  await flush();
  fireEvent.click(button("Install Claude Code"));
  screen.getByText("sheet claude at install confirmed");
  fireEvent.click(button("choose another"));
  screen.getByRole("heading", { name: "Which coding agent should your team use?" });
});

test("Apple's developer tools missing: Install opens Apple's installer and says it is waiting", async () => {
  await show(st(false, { claude: { installed: true, signed_in: true } }));
  title("Install Apple’s developer tools");
  expect(document.querySelectorAll(".ui-key-primary")).toHaveLength(1);
  expect(button("Continue")).not.toHaveAttribute("aria-disabled");
  fireEvent.click(within(row("tools")).getByRole("button", { name: "Install" }));
  await flush();
  expect(b.installTools).toHaveBeenCalledTimes(1);
  within(row("tools")).getByText("Click Install in the macOS window. About 5 minutes.");
  within(row("tools")).getByRole("button", { name: "Open window again" });
});

test("a failed tools install says why", async () => {
  b.installTools.mockRejectedValue(new Error("no installer"));
  await show(st(false, { claude: { installed: true, signed_in: true } }));
  fireEvent.click(within(row("tools")).getByRole("button", { name: "Install" }));
  await flush();
  screen.getByText("no installer");
});

test("no git project yet reads as chosen with the task, not as a fault", async () => {
  b.projectsList.mockResolvedValue({ projects: [] });
  await show(st(true, { claude: { installed: true, signed_in: true } }));
  within(row("projects")).getByText("A project");
  within(row("projects")).getByText("Chosen with the task");
});

test("before the status answers it says it is checking; if it can't be had it says why", async () => {
  b.setupStatus.mockRejectedValue(new Error("brain is away"));
  render(<ReadyCheck onContinue={vi.fn()} onBack={vi.fn()} />);
  screen.getByText("Checking this Mac…");
  await flush();
  screen.getByText("Couldn’t check this Mac: brain is away");
  button("Continue");
});

test("readyCheck reads tools, agents and projects from setup status and recent projects", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { claude: { installed: true, signed_in: false }, codex: NOT } });
  b.teamPresets.mockResolvedValue({ presets: [], recent: [] });
  const { rows } = await readyCheck();
  expect(rows.map((r) => [r.id, r.state])).toEqual([["tools", "ok"], ["agents", "warn"], ["projects", "warn"]]);
  expect(rows[1]).toMatchObject({ text: "Sign in to Claude Code", signin: "claude" });
});

test("after Welcome, with motion on, the rows get their answers one after another and then the title changes", async () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  Element.prototype.animate = vi.fn() as never;
  vi.useFakeTimers();
  try {
    const pass = () => act(async () => { await vi.advanceTimersByTimeAsync(300); });
    await show(st(true, { claude: { installed: true, signed_in: true } }), { first: true });
    within(row("tools")).getByText("In progress:");
    await pass();
    within(row("tools")).getByText("Done:");
    within(row("claude")).getByText("In progress:");
    expect(screen.getByRole("status")).toHaveTextContent("Checking this Mac…");
    await pass();
    await pass();
    title("This Mac is ready");
    expect(tipOf(what("claude"))).toBe("Installed and signed in");
  } finally {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    delete (Element.prototype as Partial<Element>).animate;
  }
});
