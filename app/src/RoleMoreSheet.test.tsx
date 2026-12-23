import { act, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import RoleMoreSheet from "./RoleMoreSheet";
import type { AgentKind, RoleDraft } from "./bridge";

async function more(agent: AgentKind, container: boolean) {
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  const role = { name: "builder", agent, container, checkout: "branch", job: "", brief: "", parent: null } as RoleDraft;
  const view = render(<RoleMoreSheet role={role} roles={[role]} ownJob={false} musician="violin" project="/Users/me/shop" onEdit={vi.fn()} onBrief={vi.fn()} onClose={vi.fn()} />);
  await act(async () => {});
  return view;
}

test("its job is named once it is no longer the role's own", () => {
  const role = { name: "builder", agent: "claude", checkout: "branch", job: "Writes the release notes", brief: "", parent: null } as RoleDraft;
  const sheet = (r: RoleDraft, ownJob: boolean) => <RoleMoreSheet role={r} roles={[r]} ownJob={ownJob} musician="violin" project="/Users/me/shop" onEdit={vi.fn()} onBrief={vi.fn()} onClose={vi.fn()} />;
  const job = () => screen.getByText("Its job").nextElementSibling!.firstElementChild!.textContent;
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
