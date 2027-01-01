import { expect, test } from "vitest";
import type { ToolChoice, ToolItem } from "./bridge";
import { toolSummary } from "./ToolPicker";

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

test("toolSummary", () => {
  expect(toolSummary(ITEMS, VALUE)).toBe("6 of 8");
  expect(toolSummary(ITEMS, { tools_off: [], tools_new: true })).toBe("8 of 8");
  expect(toolSummary([], { tools_off: [], tools_new: true })).toBe("");
});
