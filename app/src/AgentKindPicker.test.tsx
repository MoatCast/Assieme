import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("./Terminal", () => ({ default: () => <div /> }));

import AgentKindPicker, { type AgentChoice } from "./AgentKindPicker";
import type { ModelOptions } from "./bridge";
import { MenuItem } from "./ui";
import boardCss from "./Board.css?raw";
import { flush } from "./test/helpers";

const CLAUDE: AgentChoice = { agent: "claude", model: null, effort: null };
const status = (connected: boolean) => ({ git: true, agents: { antigravity: { installed: true, signed_in: true, connected } } });

beforeEach(() => vi.clearAllMocks());

test("Antigravity before it is connected opens Connect, and is picked only once it is", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { antigravity: { installed: true, signed_in: true, connected: false, connect_command: "/opt/agy plugin install /state/agy-plugin" } } });
  const onChange = vi.fn();
  render(<AgentKindPicker value={CLAUDE} models={null} installed={{ claude: true, antigravity: true }} onChange={onChange} onInstall={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: /Agent: Claude Code/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Antigravity/ }));
  await flush();
  screen.getByRole("dialog", { name: "Connect Assieme to Antigravity" });
  screen.getByText("/opt/agy plugin install /state/agy-plugin"); // as the service runs it
  expect(onChange).not.toHaveBeenCalled();
});

test("Antigravity already connected is picked straight away", async () => {
  b.setupStatus.mockResolvedValue(status(true));
  const onChange = vi.fn();
  render(<AgentKindPicker value={CLAUDE} models={null} installed={{ claude: true, antigravity: true }} onChange={onChange} onInstall={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: /Agent: Claude Code/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Antigravity/ }));
  await flush();
  expect(onChange).toHaveBeenCalledWith({ agent: "antigravity", model: null, effort: null });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("opened on a setup page, Connect keeps that page's colours", async () => {
  b.setupStatus.mockResolvedValue(status(false));
  render(<div className="evening"><div data-colours="team">
    <AgentKindPicker value={CLAUDE} models={null} installed={{ claude: true, antigravity: true }} onChange={() => {}} onInstall={() => {}} />
  </div></div>);
  fireEvent.click(screen.getByRole("button", { name: /Agent: Claude Code/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Antigravity/ }));
  await flush();
  expect(screen.getByRole("dialog").closest(".evening")).toHaveAttribute("data-colours", "team");
});

test("the Coding agent chip keeps its caret beside the label, whatever other sheets style", async () => { // bug 7
  const style = document.createElement("style");
  style.textContent = boardCss; // it stacks its fields in a column
  document.head.append(style);
  render(<AgentKindPicker value={CLAUDE} models={null} installed={{ claude: true }} onChange={() => {}} onInstall={() => {}} />);
  const btn = screen.getByRole("button", { name: /Agent: Claude Code/ });
  expect(getComputedStyle(btn).flexDirection).not.toBe("column");
  style.remove();
});

const ALL = ["low", "medium", "high", "xhigh", "max"];
const MODELS = {
  claude: { models: [{ id: "opus", label: "Opus", efforts: ALL }, { id: "sonnet", label: "Sonnet", efforts: ["low", "high"] }, { id: "haiku", label: "Haiku", efforts: [] }], efforts: ALL },
  codex: { models: [{ id: "gpt-5.6-codex", label: "GPT-5.6 Codex", efforts: ["high"], about: "For long tasks" }], efforts: ["high"] },
} as unknown as ModelOptions;
const show = (value: Partial<AgentChoice> = {}, more: Partial<Parameters<typeof AgentKindPicker>[0]> = {}) => {
  const onChange = vi.fn(), onInstall = vi.fn();
  render(<AgentKindPicker value={{ ...CLAUDE, ...value }} installed={{ claude: true, codex: true }} models={MODELS} onChange={onChange} onInstall={onInstall} {...more} />);
  fireEvent.click(screen.getByRole("button", { name: /^Agent: / }));
  return { onChange, onInstall };
};
const press = (name: string | RegExp, role = "menuitemradio") => fireEvent.click(screen.getByRole(role, { name }));

test("another coding agent starts with its own model and effort, and the menu stays open", () => {
  const { onChange } = show({ model: "opus", effort: "high" });
  expect(screen.getByRole("button", { name: "Agent: Claude Code" })).toHaveTextContent("Claude Code, Opus, High");
  press(/^Claude Code/); // the one it has: its settings stay
  expect(onChange).not.toHaveBeenCalled();
  press(/^Codex/);
  expect(onChange).toHaveBeenCalledExactlyOnceWith({ agent: "codex", model: null, effort: null });
  expect(screen.getByRole("menu")).toBeTruthy();
});

test("a model keeps the effort it offers, and sets another one to Default", () => {
  const { onChange } = show({ model: "opus", effort: "high" });
  press("Sonnet");
  expect(onChange).toHaveBeenLastCalledWith({ agent: "claude", model: "sonnet", effort: "high" });
  press("Haiku");
  expect(onChange).toHaveBeenLastCalledWith({ agent: "claude", model: "haiku", effort: null });
  press("Default");
  expect(onChange).toHaveBeenLastCalledWith({ agent: "claude", model: null, effort: "high" });
});

test("a step sets the thinking effort and keeps the menu open; the chosen one again sets Default", () => {
  const { onChange } = show({ effort: "low" });
  press("High");
  expect(onChange).toHaveBeenLastCalledWith({ agent: "claude", model: null, effort: "high" });
  press("Low");
  expect(onChange).toHaveBeenLastCalledWith({ agent: "claude", model: null, effort: null });
  expect(screen.getByRole("menu")).toBeTruthy();
});

test("a model without thinking efforts shows no row for them", () => {
  show({ model: "haiku" });
  expect(screen.queryByRole("group", { name: "Thinking effort" })).toBeNull();
});

test("Opus and Sonnet say when to use them", () => {
  show();
  act(() => screen.getByRole("menuitemradio", { name: "Opus" }).focus());
  expect(screen.getByRole("tooltip")).toHaveTextContent("Uses more of your plan");
  act(() => screen.getByRole("menuitemradio", { name: "Sonnet" }).focus());
  expect(screen.getByRole("tooltip")).toHaveTextContent("A good default for reviews");
});

test("long model names are a list beside the menu, each with what it is for", () => {
  const { onChange } = show({ agent: "codex" });
  const row = screen.getByRole("menuitem", { name: /^Model/ });
  expect(row).toHaveTextContent("Codex chooses");
  fireEvent.click(row);
  press(/^GPT-5.6 Codex For long tasks/);
  expect(onChange).toHaveBeenCalledExactlyOnceWith({ agent: "codex", model: "gpt-5.6-codex", effort: null });
  expect(screen.getAllByRole("menu").length).toBeGreaterThan(0);
});

test("a kind that is not on this Mac says who makes it, and offers Install…", () => {
  const { onInstall, onChange } = show();
  press(/^Grok Build SpaceX, formerly Cursor.*Install…$/, "menuitem");
  expect(onInstall).toHaveBeenCalledExactlyOnceWith("cursor");
  expect(onChange).not.toHaveBeenCalled();
});

test("`label`, `field` and `more`: New team's own words, name and last row", () => {
  render(<AgentKindPicker value={CLAUDE} installed={{ claude: true }} models={null} label="Claude Code, 3 models" field={{ name: "Coding agent for builder", className: "wide" }}
    more={<MenuItem>Use for every agent</MenuItem>} onChange={() => {}} onInstall={() => {}} />);
  const button = screen.getByRole("button", { name: "Coding agent for builder: Claude Code, 3 models" });
  expect(button.closest(".ui-dropdown")).toHaveClass("wide");
  fireEvent.click(button);
  expect(screen.getAllByRole("menuitem").slice(-1)[0]).toHaveTextContent("Use for every agent");
});
