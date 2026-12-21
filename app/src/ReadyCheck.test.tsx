import { fireEvent, render, screen, within } from "@testing-library/react";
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

beforeEach(() => {
  Object.values(b).forEach((f) => f.mockReset());
  b.teamPresets.mockResolvedValue({ recent: ["/Users/me/checkout-service", "/Users/me/docs-site", "/Users/me/ml-pipeline"] });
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

test("everything ready: a checklist of tools, agents and projects, and Continue", async () => {
  const p = await show(st(true, { claude: { installed: true, signed_in: true }, codex: { installed: true, signed_in: false } }));
  screen.getByRole("heading", { name: "What Assieme found on this Mac" });
  expect(screen.getAllByRole("listitem")).toHaveLength(4);
  within(row("tools")).getByText("Installed");
  within(row("claude")).getByText("Installed and signed in");
  within(row("claude")).getByText("Required (one coding agent)");
  within(row("codex")).getByText("Installed, not signed in. Optional: Claude Code is enough to start.");
  within(row("projects")).getByText("3 projects with saved versions");
  within(row("projects")).getByText("checkout-service, docs-site and ml-pipeline, from your recent work");
  fireEvent.click(button("Continue"));
  expect(p.onContinue).toHaveBeenCalledTimes(1);
});

test("Back and Cancel are the page's own", async () => {
  const p = await show(st(true, { claude: { installed: true, signed_in: true } }));
  fireEvent.click(button("‹ Back"));
  fireEvent.click(button("Cancel"));
  expect(p.onBack).toHaveBeenCalled();
  expect(p.onCancel).toHaveBeenCalled();
});

test("Sign in on a row opens the setting-up sheet at sign-in", async () => {
  await show(st(true, { claude: { installed: true, signed_in: true }, codex: { installed: true, signed_in: false } }));
  fireEvent.click(within(row("codex")).getByRole("button", { name: "Sign in" }));
  screen.getByText("sheet codex at signin");
  fireEvent.click(button("close sheet"));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("with no coding agent the choice opens by itself, once, and Not now leaves the checklist usable", async () => {
  const p = await show(st(true, { claude: NOT, codex: NOT }));
  screen.getByRole("heading", { name: "Which coding agent should your team use?" });
  fireEvent.click(button("Not now"));
  expect(screen.queryByRole("dialog")).toBeNull();
  within(row("claude")).getByText("Not installed");
  fireEvent.click(button("Continue")); // gaps never block
  expect(p.onContinue).toHaveBeenCalled();
});

test("choosing Install in the sheet starts the install already confirmed", async () => {
  await show(st(true, { claude: NOT, codex: NOT }));
  fireEvent.click(button("Install Claude Code"));
  screen.getByText("sheet claude at install confirmed");
  fireEvent.click(button("choose another"));
  screen.getByRole("heading", { name: "Which coding agent should your team use?" });
});

test("Apple's developer tools missing: Install opens Apple's installer and says it is waiting", async () => {
  await show(st(false, { claude: { installed: true, signed_in: true } }));
  within(row("tools")).getByText("Not installed");
  fireEvent.click(within(row("tools")).getByRole("button", { name: "Install" }));
  await flush();
  expect(b.installTools).toHaveBeenCalledTimes(1);
  within(row("tools")).getByText("Waiting for Apple’s installer. Finish in its window; this updates by itself.");
});

test("a failed tools install says why", async () => {
  b.installTools.mockRejectedValue(new Error("no installer"));
  await show(st(false, { claude: { installed: true, signed_in: true } }));
  fireEvent.click(within(row("tools")).getByRole("button", { name: "Install" }));
  await flush();
  screen.getByText("no installer");
});

test("no project yet reads as chosen with the task, not as a fault", async () => {
  b.teamPresets.mockResolvedValue({ recent: [] });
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
