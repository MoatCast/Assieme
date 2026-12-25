import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { ToolChoice, ToolItem } from "./bridge";
import ToolPicker, { ToolsMenu, toolSummary } from "./ToolPicker";

const item = (id: string, locked = false, why = ""): ToolItem => {
  const [type, name] = [id.slice(0, id.indexOf(":")), id.slice(id.indexOf(":") + 1)];
  return { id, type: type as ToolItem["type"], name, description: "", locked, why };
};
const ITEMS: ToolItem[] = [
  item("server:context7"), item("server:local-db"), item("server:browser-mcp"), item("server:paper"),
  item("plugin:planban@planban"), item("plugin:superpowers@x"), item("plugin:runpod@runpod"),
  item("skill:*"), item("skill:pdf", true, 'Claude Code can turn skills off only all together, with "All skills".'),
];
const SUGGESTED = ["server:browser-mcp", "plugin:runpod@runpod"];
const VALUE: ToolChoice = { tools_off: SUGGESTED, tools_new: true };


function open(over: Partial<Parameters<typeof ToolPicker>[0]> = {}) {
  const onDone = vi.fn();
  const onClose = vi.fn();
  render(<ToolPicker items={ITEMS} value={VALUE} suggested={SUGGESTED} roleName="reviewer" roleKind="reviewer"
    kindName="Claude Code" onDone={onDone} onClose={onClose} {...over} />);
  return { onDone, onClose };
}
const chip = (name: string) => screen.getByRole("checkbox", { name });

test("chips grouped by type, Assieme's always on, locked skills as one line", () => {
  open();
  for (const h of ["MCP servers", "Plugins", "Skills"]) expect(screen.getByText(h)).toBeTruthy();
  expect(screen.getByText("Assieme’s team tools: always on")).toBeInTheDocument();
  expect(screen.getByText('Claude Code can turn skills off only all together, with "All skills".')).toBeInTheDocument();
  expect(screen.queryByRole("checkbox", { name: "pdf" })).toBeNull();
  expect(screen.getByText("6 of 8")).toBeInTheDocument();
  expect(screen.getByText("Suggested for a reviewer: browser and deploy tools are off.")).toBeInTheDocument();
});

test("toggling changes the count and the suggestion note", () => {
  open();
  fireEvent.click(chip("browser-mcp"));
  expect(chip("browser-mcp").getAttribute("aria-checked")).toBe("true");
  expect(screen.getByText("7 of 8")).toBeInTheDocument();
  expect(screen.getByText("You changed this from the reviewer suggestion.")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Use suggestion"));
  expect(screen.getByText("6 of 8")).toBeInTheDocument();
});

test("search filters, the count stays the whole total", () => {
  open();
  fireEvent.change(screen.getByPlaceholderText("Search skills and servers"), { target: { value: "pa" } });
  expect(screen.queryByRole("checkbox", { name: "context7" })).toBeNull();
  expect(chip("paper")).toBeTruthy();
  expect(screen.getByText("6 of 8")).toBeInTheDocument();
  expect(screen.getByText("1 of 8 match “pa”.")).toBeInTheDocument();
});

test("Select all and Clear work on what is shown and skip locked", () => {
  const { onDone } = open();
  fireEvent.click(screen.getByText("Clear"));
  expect(screen.getByText("0 of 8")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Select all"));
  expect(screen.getByText("8 of 8")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Done"));
  expect(onDone).toHaveBeenCalledWith({ tools_off: [], tools_new: true });
});

test("a locked chip shows its sentence and can't be toggled", () => {
  const cursor = [item("server:proj-db", true, "Grok Build reads its servers from the project folder, so every Grok Build agent working there gets the same ones.")];
  open({ items: cursor, suggested: [], value: { tools_off: [], tools_new: true }, kindName: "Grok Build" });
  const locked = screen.getByText("proj-db").closest("[aria-disabled]");
  expect(locked?.getAttribute("aria-disabled")).toBe("true");
  expect(screen.getByText(/Grok Build reads its servers from the project folder/)).toBeInTheDocument();
  expect(screen.getByText("0 of 0")).toBeInTheDocument();
});

test("the new-ones switch and Done send the choice; Cancel and Escape send nothing", () => {
  const { onDone, onClose } = open();
  fireEvent.click(screen.getByRole("switch", { name: "Add newly installed ones" }));
  fireEvent.click(screen.getByText("Done"));
  expect(onDone).toHaveBeenCalledWith({ tools_off: SUGGESTED, tools_new: false });
  cleanup();
  const second = open();
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(second.onClose).toHaveBeenCalled();
  expect(second.onDone).not.toHaveBeenCalled();
  expect(onClose).not.toHaveBeenCalled();
});

test("120 items render and search finds the last one", () => {  // Review Focus 4
  const many = Array.from({ length: 120 }, (_, i) => item(`skill:skill-${i}`));
  open({ items: many, suggested: [], value: { tools_off: [], tools_new: true }, kindName: "Codex" });
  expect(screen.getByText("120 of 120")).toBeInTheDocument();
  fireEvent.change(screen.getByPlaceholderText("Search skills and servers"), { target: { value: "skill-119" } });
  expect(within(screen.getByRole("dialog")).getByRole("checkbox", { name: "skill-119" })).toBeInTheDocument();
});

test("a plugin shows its own name, without the marketplace after @", () => {
  open();
  expect(chip("planban")).toBeTruthy();
  expect(screen.queryByText("planban@planban")).toBeNull();
});

test("toolSummary", () => {
  expect(toolSummary(ITEMS, VALUE)).toBe("6 of 8");
  expect(toolSummary(ITEMS, { tools_off: [], tools_new: true })).toBe("8 of 8");
  expect(toolSummary([], { tools_off: [], tools_new: true })).toBe("");
});

test("the tools menu counts the skills behind Claude Code's one switch", () => {
  const items = [item("skill:*"), item("skill:pdf", true), item("skill:docx", true)];
  const menu = (off: string[]) => <ToolsMenu items={items} role={{ name: "builder", tools_off: off, tools_new: true }} onChange={() => {}} onChoose={() => {}} />;
  const { rerender } = render(menu([]));
  expect(screen.getByText("Skills: all 2")).toBeInTheDocument();
  screen.getByText("Plugins and skills");
  expect(screen.getByText("Turn on tools I install later").parentElement!.textContent).toBe("Turn on tools I install laterFor builder on this team");
  expect(screen.getByText(/^Claude Code turns skills on or off together\./)).toBeInTheDocument();
  rerender(menu(["skill:*"]));
  expect(screen.getByText("Skills: off")).toBeInTheDocument();
});
