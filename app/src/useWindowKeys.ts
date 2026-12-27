// The window's keyboard: the shortcuts, the arrows and Return in the list, and where the focus goes after each.
import { useEffect, useRef, useState } from "react";
import { VIEWS, viewSelection, type Selection, type View } from "./AgentList";
import type { ListModel } from "./listModel";
import { useShortcuts, type Shortcuts } from "./useShortcuts";
import { rows } from "./useWindowSelection";

function entrySelection(el: Element | null): Selection | null {
  const v = el?.getAttribute("data-entry") ?? "";
  if (v.startsWith("agent:")) return { kind: "agent", role: v.slice(6) };
  if (v.startsWith("view:")) return viewSelection(v.slice(5) as View);
  return null;
}

/** `enabled`: false while the palette is open, which has its own keys. */
export function useWindowKeys({ team, model, sel, select, showList, enabled, ...handlers }: {
  team: string | null; model: ListModel | null; sel: Selection | null; select: (s: Selection) => void; showList: () => void; enabled: boolean;
} & Pick<Shortcuts, "palette" | "newTeam" | "settings" | "review" | "sendHeld" | "mark" | "toggleList">) {
  const list = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const [intoPanel, setIntoPanel] = useState(0);
  const [toList, setToList] = useState(0);
  const listed = model ? rows(model) : [];

  const goAgent = (role: string) => {
    select({ kind: "agent", role });
    setToList((n) => n + 1);
  };
  const nextNeeds = () => {
    const needs = model?.needs ?? [];
    if (!needs.length) { // a pause of the whole team has its question on Team overview
      if (model?.paused.some((r) => r.asks)) goView("overview");
      return;
    }
    const i = needs.findIndex((r) => sel?.kind === "agent" && r.role === sel.role);
    goAgent(needs[(i + 1) % needs.length].role);
  };
  const nextMarked = (marks: string[]) => {
    const at = listed.findIndex((r) => sel?.kind === "agent" && r.role === sel.role);
    const next = [...listed.slice(at + 1), ...listed.slice(0, at + 1)].find((r) => marks.includes(r.role));
    if (next) goAgent(next.role);
  };
  const goView = (view: View) => { select(viewSelection(view)); setToList((n) => n + 1); };

  // ⌘1–⌘9 in list order, ⌘J the next agent that needs you (wrapping), ⌘⌥1–5 the views, ⌘⌥R review, ⌘⇧M send held
  // messages, ⌘⇧L the follow-up mark, ⌘N, ⌘, ⌘L back to the list and ⌘K for the palette.
  const covered = () => !!list.current?.closest("[inert]"); // Settings or a panel is open over the window: a choice would not show
  useShortcuts({
    ...handlers,
    list: () => { showList(); setToList((n) => n + 1); },
    agent: (i) => { if (listed[i] && !covered()) goAgent(listed[i].role); },
    needsYou: () => { if (!covered()) nextNeeds(); },
    view: team ? (i) => { if (!covered()) goView(VIEWS[i].view); } : undefined,
  }, enabled);

  useEffect(() => {
    if (toList) list.current?.querySelector<HTMLElement>("[aria-current='true']")?.focus();
  }, [toList]);

  // Return: the card's first answer, or its first button, when the panel has a card, else the terminal. An agent's own card
  // comes before the plan warning above it.
  useEffect(() => {
    if (!intoPanel) return;
    const p = panel.current;
    (p?.querySelector<HTMLElement>(".agent-panel > [data-card] .ui-card-actions button") ?? p?.querySelector<HTMLElement>(".agent-panel > [data-card] button") ?? p?.querySelector<HTMLElement>("[data-card] .ui-card-actions button") ?? p?.querySelector<HTMLElement>("[data-card] button") ?? p?.querySelector<HTMLElement>("[data-terminal]"))?.focus();
  }, [intoPanel]);

  const onListKey = (e: React.KeyboardEvent) => {
    const entries = [...(list.current?.querySelectorAll<HTMLElement>("[data-entry]") ?? [])];
    const i = entries.indexOf(document.activeElement as HTMLElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = entries[Math.min(entries.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))];
      next?.focus();
      const s = entrySelection(next ?? null);
      if (s) select(s);
    } else if (e.key === "Enter") {
      const s = entrySelection(document.activeElement);
      if (!s) return;
      e.preventDefault();
      select(s);
      setIntoPanel((n) => n + 1);
    }
  };

  return { list, panel, listed, onListKey, goAgent, goView, nextNeeds, nextMarked };
}
