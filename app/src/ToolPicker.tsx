import type { RoleDraft, ToolChoice, ToolItem } from "./bridge";

/** What a tool's row says: "All skills", a plugin without its marketplace ("planban", not "planban@planban"), else its name. */
export const toolLabel = (i: ToolItem) =>
  i.id === "skill:*" ? "All skills" : i.type === "plugin" ? i.name.split("@")[0] : i.name;

export const sameSet = (a: string[], b: string[]) => a.length === b.length && a.every((x) => b.includes(x));
/** What the person can choose: a locked tool comes with the coding agent. */
export const counted = (items: ToolItem[]) => items.filter((i) => !i.locked);

/** "6 of 8": what is on, of what this agent's kind lets Assieme choose. Empty when there is nothing to choose. */
export function toolSummary(items: ToolItem[], value: ToolChoice) {
  const all = counted(items);
  return all.length ? `${all.filter((i) => !value.tools_off.includes(i.id)).length} of ${all.length}` : "";
}

/** How many tools are on for an agent: what its kind lets Assieme choose and is not turned off. */
export const toolsOn = (items: ToolItem[], r: Pick<RoleDraft, "tools_off">) => counted(items).filter((i) => !(r.tools_off ?? []).includes(i.id)).length;
