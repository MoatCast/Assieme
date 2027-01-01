import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import RoleMoreSheet from "./RoleMoreSheet";
import type { AgentKind, RoleDraft } from "./bridge";

const menus = { installed: { claude: true, codex: true }, models: null, tools: {}, listKey: (r: RoleDraft) => r.agent,
  onInstall: vi.fn(), suggested: () => [], onDefaults: vi.fn() };

async function more(agent: AgentKind, container: boolean) {
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  const role = { name: "builder", agent, container, checkout: "branch", job: "", brief: "", parent: null } as RoleDraft;
  const view = render(<RoleMoreSheet role={role} roles={[role]} ownJob={false} musician="violin" project="/Users/me/shop" onEdit={vi.fn()} onBrief={vi.fn()} onInstructions={vi.fn()} onClose={vi.fn()} {...menus} />);
  await act(async () => {});
  return view;
}

test("its job is named once it is no longer the role's own", () => {
  const role = { name: "builder", agent: "claude", checkout: "branch", job: "Writes the release notes", brief: "", parent: null } as RoleDraft;
  const sheet = (r: RoleDraft, ownJob: boolean) => <RoleMoreSheet role={r} roles={[r]} ownJob={ownJob} musician="violin" project="/Users/me/shop" onEdit={vi.fn()} onBrief={vi.fn()} onInstructions={vi.fn()} onClose={vi.fn()} {...menus} />;
  const job = () => screen.getByText("Its job").parentElement!.querySelector(".under")!.textContent;
  const { rerender } = render(sheet(role, true));
  expect(job()).toBe("Writes the release notes");
  rerender(sheet(role, false));
  expect(job()).toBe("Same as the team’s task");
  rerender(sheet({ ...role, job: " " }, true));
  expect(job()).toBe("Same as the team’s task");
});

test("sharing a sign-in is offered only where it is a file the container can read", async () => {
  for (const agent of ["codex", "gemini", "opencode"] as const) {
    const { unmount } = await more(agent, true);
    expect(screen.getByRole("switch", { name: /^Let it use my/ })).toBeInTheDocument();
    unmount();
  }
  for (const agent of ["claude", "cursor"] as const) {
    const { unmount } = await more(agent, true);
    expect(screen.queryByRole("switch", { name: /^Let it use my/ })).toBeNull();
    unmount();
  }
});

test("Antigravity gets no container switch, except to turn off one it already has", async () => {
  const { unmount } = await more("antigravity", false);
  expect(screen.queryByRole("switch", { name: "Run in a container" })).toBeNull();
  expect(screen.getByText("Antigravity can’t run in a container.")).toBeInTheDocument();
  unmount();
  await more("antigravity", true);
  expect(screen.getByRole("switch", { name: "Run in a container" })).toBeInTheDocument();
});

test("More starts with the coding agent and the tools, and a choice there is saved for this agent", () => {
  const onEdit = vi.fn();
  const role = { name: "reviewer", agent: "claude", checkout: "read-only", job: "", brief: "", parent: null, tools_off: [] } as unknown as RoleDraft;
  const lead = { ...role, name: "builder" };
  render(<RoleMoreSheet role={role} roles={[lead, role]} ownJob={false} musician="violin" project="/Users/me/shop" onEdit={onEdit} onBrief={vi.fn()} onInstructions={vi.fn()} onClose={vi.fn()}
    {...menus} tools={{ claude: [{ id: "s:github", type: "server", name: "github", description: "", locked: false, why: "" }] }} />);
  expect([...document.querySelectorAll("dt")].map((d) => d.textContent).slice(0, 3)).toEqual(["Coding agent", "Tools", "Reports to"]);
  fireEvent.click(screen.getByRole("button", { name: "Coding agent for reviewer: Claude Code" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Codex/ }));
  expect(onEdit).toHaveBeenLastCalledWith({ agent: "codex" });
  fireEvent.click(screen.getByRole("button", { name: /^Tools for reviewer/ }));
  fireEvent.click(screen.getByRole("menuitemcheckbox", { name: /^github/ }));
  expect(onEdit).toHaveBeenLastCalledWith({ tools_off: ["s:github"], tools_new: true });
});

test("without Docker Desktop, More offers only where to get it", async () => {
  b.containerStatus.mockResolvedValue({ tool: null, running: false, image_ready: false });
  const role = { name: "builder", agent: "codex", container: true, checkout: "branch", job: "", brief: "", parent: null } as RoleDraft;
  render(<RoleMoreSheet role={role} roles={[role]} ownJob={false} musician="violin" project="/Users/me/shop" onEdit={vi.fn()} onBrief={vi.fn()} onInstructions={vi.fn()} onClose={vi.fn()} {...menus} />);
  await act(async () => {});
  screen.getByText("Needs Docker Desktop, about 1.5 GB.");
  screen.getByRole("button", { name: "Install…" });
  expect(screen.queryByText(/can start after Docker Desktop/)).toBeNull();
});

test("each row of the panel says its own part: the job under the name, the container, and Remove beside Done", async () => {
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  const role = { name: "reviewer", agent: "codex", container: true, checkout: "read-only", job: "reads the change", brief: "", parent: null } as RoleDraft;
  const onBrief = vi.fn(), onRemove = vi.fn();
  render(<RoleMoreSheet role={role} roles={[role]} ownJob={false} musician="violin" project="/Users/me/shop" onEdit={vi.fn()} onBrief={onBrief} onInstructions={vi.fn()} onClose={vi.fn()} onRemove={onRemove} {...menus} />);
  await act(async () => {});
  screen.getByText("Reads the change."); // only the job, without the coding agent's name
  expect(document.querySelector(".more-rows")!.textContent).toContain("reviewer sees only its copy of shop.");
  screen.getByText("When on, the container gets your sign-in, read only.");
  expect(screen.queryByText("Files it owns")).toBeNull();
  expect(screen.queryByText(/Needs Docker Desktop/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Change what reviewer works on" }));
  expect(onBrief).toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "Remove from team" }).parentElement!.parentElement).toContainElement(screen.getByRole("button", { name: "Done" }));
});
