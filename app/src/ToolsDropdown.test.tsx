import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { ToolChoice, ToolItem } from "./bridge";

import ToolsDropdown, { toolsTip } from "./ToolsDropdown";

const item = (id: string, locked = false, why = "", description = ""): ToolItem => {
  const [type, name] = [id.slice(0, id.indexOf(":")), id.slice(id.indexOf(":") + 1)];
  return { id, type: type as ToolItem["type"], name, description, locked, why };
};
const WHY = 'Claude Code can turn skills off only all together, with "All skills".';
const ITEMS: ToolItem[] = [
  item("server:context7", false, "", "Docs for a library"), item("server:local-db"), item("server:browser-mcp"), item("server:paper"),
  item("plugin:planban@planban"), item("plugin:superpowers@x"), item("plugin:runpod@runpod"),
  item("skill:*"), item("skill:pdf", true, WHY), item("skill:docx", true, WHY),
];
const SUGGESTED = ["server:browser-mcp", "plugin:runpod@runpod"];
const VALUE: ToolChoice = { tools_off: SUGGESTED, tools_new: true };

const open = (over: Partial<Parameters<typeof ToolsDropdown>[0]> = {}) => {
  const onChange = vi.fn();
  render(<ToolsDropdown items={ITEMS} value={VALUE} suggested={SUGGESTED} roleKind="reviewer" onChange={onChange} {...over} />);
  fireEvent.click(screen.getByRole("button"));
  return onChange;
};
const tool = (name: string | RegExp) => screen.getByRole("menuitemcheckbox", { name });
const tools = () => screen.getAllByRole("menuitemcheckbox").slice(0, -1).map((t) => t.querySelector(".label")!.textContent);
const press = (name: string) => fireEvent.click(screen.getByRole("menuitem", { name }));
const search = (value: string) => fireEvent.change(screen.getByRole("textbox", { name: "Search tools" }), { target: { value } });

test("one row for each tool under its heading, and each switch applies at once", () => {
  const onChange = open();
  screen.getByRole("button", { name: "Tools 6 tools" });
  expect(screen.getByRole("textbox", { name: "Search tools" })).toHaveFocus();
  screen.getByText("6 of 8 on");
  expect([...document.querySelectorAll(".ui-menu-heading")].map((h) => h.textContent)).toEqual(["Servers", "Plugins", "Skills"]); // no Extensions here
  expect(tools()).toEqual(["context7", "local-db", "browser-mcp", "paper", "planban", "superpowers", "runpod", "All 2 skills"]);
  expect(tool("browser-mcp")).not.toBeChecked();
  fireEvent.click(tool("browser-mcp"));
  expect(onChange).toHaveBeenLastCalledWith({ tools_off: ["plugin:runpod@runpod"], tools_new: true });
  fireEvent.click(tool(/^context7/));
  expect(onChange).toHaveBeenLastCalledWith({ tools_off: [...SUGGESTED, "server:context7"], tools_new: true });
  fireEvent.click(tool("Turn on tools I install later"));
  expect(onChange).toHaveBeenLastCalledWith({ tools_off: SUGGESTED, tools_new: false });
  screen.getByText("Fewer tools cost less. Assieme’s own team tools are always on.");
});

test("search filters, the count stays the whole total", () => {
  open();
  search("pa");
  expect(tools()).toEqual(["paper"]);
  screen.getByText("6 of 8 on");
  search("pdf"); // one of the skills behind the single switch
  expect(tools()).toEqual(["All 2 skills"]);
  search("library"); // in what the tool says it does
  expect(tools()).toEqual(["context7"]);
  search(" x9 ");
  expect(tools()).toEqual([]);
  screen.getByText("0 of 8 match “x9”.");
});

test("All on and All off work on the rows shown, and skip locked ones", () => {
  const onChange = open();
  press("All on");
  expect(onChange).toHaveBeenLastCalledWith({ tools_off: [], tools_new: true });
  search("pa");
  press("All off");
  expect(onChange).toHaveBeenLastCalledWith({ tools_off: [...SUGGESTED, "server:paper"], tools_new: true });
  search("");
  press("All off");
  expect(new Set(onChange.mock.lastCall![0].tools_off)).toEqual(new Set(ITEMS.filter((i) => !i.locked).map((i) => i.id)));
  expect(screen.getByRole("menu")).toBeTruthy();
});

test("Claude Code's one switch for skills counts the skills it covers", () => {
  const onChange = open();
  expect(tool(/^All 2 skills/)).toHaveTextContent("Claude Code turns them on or off together");
  fireEvent.click(tool(/^All 2 skills/));
  expect(onChange).toHaveBeenLastCalledWith({ tools_off: [...SUGGESTED, "skill:*"], tools_new: true });
});

test("a locked tool shows its reason and stays as it is", () => {
  const why = "Grok Build reads its servers from the project folder, so every Grok Build agent working there gets the same ones.";
  const onChange = open({ items: [item("server:proj-db", true, why)], suggested: [], value: { tools_off: [], tools_new: true } });
  const locked = tool(/^proj-db/);
  expect(locked).toBeDisabled();
  expect(locked).toHaveTextContent(why);
  fireEvent.click(locked);
  expect(onChange).not.toHaveBeenCalled();
  expect(screen.queryByText(/^0 of 0/)).toBeNull();
});

test("the suggestion shows only when the choice differs, and “Use it” takes it", () => {
  open();
  expect(screen.queryByText(/^Suggested for/)).toBeNull();
  cleanup();
  const onChange = vi.fn();
  const menu = (value: ToolChoice) => <ToolsDropdown items={ITEMS} value={value} suggested={SUGGESTED} roleKind="reviewer" onChange={onChange} label="5 of 8" />;
  const { rerender } = render(menu({ tools_off: ["server:paper"], tools_new: false }));
  fireEvent.click(screen.getByRole("button", { name: "Tools 5 of 8" }));
  screen.getByText("Suggested for a reviewer: browser-mcp and runpod off");
  act(() => screen.getByRole("menuitem", { name: "Use it" }).focus());
  press("Use it");
  expect(onChange).toHaveBeenCalledExactlyOnceWith({ tools_off: SUGGESTED, tools_new: false });
  rerender(menu({ tools_off: SUGGESTED, tools_new: false }));
  expect(screen.queryByText(/^Suggested for/)).toBeNull();
  expect(screen.getByRole("textbox", { name: "Search tools" })).toHaveFocus(); // not lost with the row
});

test("a role without a suggestion of its own offers none", () => {
  open({ roleKind: "custom", suggested: [] });
  expect(screen.queryByText(/^Suggested for/)).toBeNull();
});

test("what a tool does is its hover text", () => {
  open();
  act(() => tool(/^context7/).focus());
  expect(tool(/^context7/)).toHaveAccessibleDescription("Docs for a library");
});

test("120 tools are all there, and search finds the last one", () => {
  open({ items: Array.from({ length: 120 }, (_, i) => item(`skill:skill-${i}`)), suggested: [], value: { tools_off: [], tools_new: true } });
  screen.getByText("120 of 120 on");
  search("skill-119");
  expect(tools()).toEqual(["skill-119"]);
});

test("the field: one tool, none to choose, and New team’s own name", () => {
  const off = { tools_off: [], tools_new: true };
  const { rerender } = render(<ToolsDropdown items={[item("server:github")]} value={off} suggested={[]} roleKind={null} onChange={() => {}} />);
  screen.getByRole("button", { name: "Tools 1 tool" });
  rerender(<ToolsDropdown items={[]} value={off} suggested={[]} roleKind={null} onChange={() => {}} />);
  expect(screen.getByRole("button", { name: "Tools All tools" })).toBeDisabled();
  rerender(<ToolsDropdown items={ITEMS} value={VALUE} suggested={[]} roleKind={null} onChange={() => {}} field={{ name: "Tools for builder", className: "wide" }} />);
  expect(screen.getByRole("button", { name: "Tools for builder: 6 tools" }).closest(".ui-dropdown")).toHaveClass("wide");
});

test("toolsTip names the first three tools that are on", () => {
  const six = ["server:github", "server:linear", "plugin:code-review@x", "server:a", "server:b", "server:c"].map((id) => item(id));
  const all = { tools_off: [], tools_new: true };
  expect(toolsTip(six.slice(0, 1), all)).toBe("1 tool: github");
  expect(toolsTip(six.slice(0, 3), all)).toBe("3 tools: github, linear and code-review");
  expect(toolsTip(six, all)).toBe("6 tools: github, linear, code-review and 3 more");
  expect(toolsTip(six, { tools_off: six.slice(1).map((i) => i.id), tools_new: true })).toBe("1 tool: github");
  expect(toolsTip(six, { tools_off: six.map((i) => i.id), tools_new: true })).toBe("0 tools");
  expect(toolsTip([], all)).toBe("All tools");
});
