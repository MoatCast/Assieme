import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const b = vi.hoisted(() => ({ pickFolder: vi.fn(), pickNewFolder: vi.fn(), folderCreate: vi.fn() }));
vi.mock("./bridge", async (orig) => ({ ...(await orig<typeof import("./bridge")>()), ...b }));
const rm = vi.hoisted(() => ({ remoteRepos: vi.fn() }));
vi.mock("./remote", async (orig) => ({ ...(await orig<typeof import("./remote")>()), ...rm }));
import ProjectStep from "./ProjectStep";

beforeEach(() => { vi.clearAllMocks(); rm.remoteRepos.mockResolvedValue([]); });
afterEach(cleanup);
const flush = () => act(async () => {});

function show(extra: Partial<Parameters<typeof ProjectStep>[0]> = {}) {
  const calls = { onMachine: vi.fn(), onUse: vi.fn(), onScript: vi.fn(), onBringOver: vi.fn(), onError: vi.fn() };
  render(<ProjectStep machines={[]} machine={null} project="/Users/me/shop" recent={["/Users/me/shop", "/Users/me/docs"]} {...calls} {...extra} />);
  return calls;
}
const menu = () => fireEvent.click(screen.getByRole("button", { name: /Project: shop/ }));

test("the project chip lists recent projects, and one is used", () => {
  const c = show();
  expect(screen.queryByRole("button", { name: /Machine/ })).toBeNull(); // no remote machine, no machine chip
  menu();
  fireEvent.click(screen.getByRole("menuitemradio", { name: /docs/ }));
  expect(c.onUse).toHaveBeenCalledWith("/Users/me/docs");
});

test("Choose a folder… and New folder… use the folder; a refusal is reported", async () => {
  b.pickFolder.mockResolvedValue("/Users/me/new");
  b.pickNewFolder.mockResolvedValue("/Users/me/made");
  b.folderCreate.mockRejectedValueOnce(new Error("That folder can’t be made."));
  const c = show();
  menu();
  fireEvent.click(screen.getByRole("menuitem", { name: "Choose a folder…" }));
  await flush();
  expect(c.onUse).toHaveBeenCalledWith("/Users/me/new");
  menu();
  fireEvent.click(screen.getByRole("menuitem", { name: "New folder…" }));
  await flush();
  expect(c.onError).toHaveBeenLastCalledWith("That folder can’t be made.");
});

test("bring-over and a launch script are in the menu", () => {
  const c = show();
  menu();
  fireEvent.click(screen.getByRole("menuitem", { name: /Bring your team over/ }));
  expect(c.onBringOver).toHaveBeenCalled();
  menu();
  fireEvent.click(screen.getByRole("menuitem", { name: "Choose a launch script…" }));
  expect(c.onScript).toHaveBeenCalled();
});

test("with a remote machine set up the machine chip shows; on it the project is typed and bring-over is gone", async () => {
  const c = show({ machines: ["gpu-box"], machine: "gpu-box", project: "" });
  await flush();
  screen.getByRole("button", { name: "Machine: gpu-box" });
  expect(screen.queryByRole("button", { name: /Project/ })).toBeNull();
  const path = screen.getByLabelText("Project folder");
  fireEvent.change(path, { target: { value: "~/shop" } });
  fireEvent.keyDown(path, { key: "Enter" });
  expect(c.onUse).toHaveBeenCalledWith("~/shop");
});
