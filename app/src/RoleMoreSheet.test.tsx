import { act, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import RoleMoreSheet from "./RoleMoreSheet";
import type { AgentKind, RoleDraft } from "./bridge";

async function more(agent: AgentKind, container: boolean) {
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  const role = { name: "builder", agent, container, checkout: "branch", job: "", brief: "", parent: null } as RoleDraft;
  const view = render(<RoleMoreSheet role={role} roles={[role]} musician="violin" project="/Users/me/shop" onEdit={vi.fn()} onBrief={vi.fn()} onClose={vi.fn()} />);
  await act(async () => {});
  return view;
}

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
