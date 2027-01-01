import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, test, vi } from "vitest";
import { AnswerKeys, CheckRow, Dropdown, IconButton, Key, MenuButton, MenuChoices, MenuDivider, MenuFolder, MenuHeading, MenuItem, MenuNameField, MenuSwitch, PanelHeader, QuestionCard, Radio, Segmented, Sheet, SidePanel, StatusMark, TerminalFrame, TextAction, Toggle } from ".";
import uiCss from "./ui.css?raw";

/** Draws with the parts' own CSS, so a test can read what is dimmed. */
const withCss = (ui: ReactNode) => render(<><style>{uiCss}</style>{ui}</>);
const opacity = (el: Element) => getComputedStyle(el).opacity || "1";


test("Key: primary and secondary, md, sm and xs, disabled; a button that never submits by accident", () => {
  render(<><Key kind="primary">Go</Key><Key size="sm" disabled>Later</Key><Key size="xs">Copy</Key></>);
  const [go, later, copy] = screen.getAllByRole("button");
  expect(go.className).toBe("ui-key ui-key-primary ui-key-md");
  expect(go.getAttribute("type")).toBe("button");
  expect(later.className).toBe("ui-key ui-key-secondary ui-key-sm");
  expect((later as HTMLButtonElement)).toBeDisabled();
  expect(copy.className).toBe("ui-key ui-key-secondary ui-key-xs");
});

test("TextAction: md by default, sm inside rows and notes", () => {
  render(<><TextAction>Write a reply</TextAction><TextAction size="sm">Undo</TextAction></>);
  expect(screen.getByRole("button", { name: "Write a reply" }).className).toBe("ui-text-action");
  expect(screen.getByRole("button", { name: "Undo" }).className).toBe("ui-text-action sm");
});

test("AnswerKeys: every answer is brown with equal weight; digits answer unless the person is typing", () => {
  const onAnswer = vi.fn();
  render(<><AnswerKeys answers={["Behind a flag", "To main"]} onAnswer={onAnswer} /><textarea aria-label="reply" /></>);
  const keys = screen.getAllByRole("button");
  expect(keys.map((k) => k.className.includes("ui-key-secondary"))).toEqual([true, true]);
  expect(keys.map((k) => k.textContent)).toEqual(["Behind a flag", "To main"]);
  expect(keys.map((k) => k.getAttribute("aria-keyshortcuts"))).toEqual(["1", "2"]);
  focus(keys[0]);
  expect(screen.getByRole("tooltip")).toHaveTextContent("Send this answer 1");
  fireEvent.keyDown(window, { key: "2" });
  expect(onAnswer).toHaveBeenLastCalledWith(1);
  fireEvent.keyDown(window, { key: "3" }); // no third answer
  fireEvent.keyDown(screen.getByLabelText("reply"), { key: "1" });
  fireEvent.keyDown(window, { key: "1", metaKey: true });
  expect(onAnswer).toHaveBeenCalledTimes(1);
  fireEvent.click(keys[0]);
  expect(onAnswer).toHaveBeenLastCalledWith(0);
});

test("AnswerKeys: the recommended answer is the one ivory key", () => {
  render(<AnswerKeys answers={["Behind a flag", "To main"]} recommended={1} onAnswer={() => {}} />);
  const [flag, main] = screen.getAllByRole("button");
  expect(flag.className).toContain("ui-key-secondary");
  expect(main.className).toContain("ui-key-primary");
});

test("AnswerKeys: only an agent's ordinary question answers to digits or names one", () => {
  for (const ask of ["permission", "sandbox", "assieme"] as const) {
    const onAnswer = vi.fn();
    const { unmount } = render(<AnswerKeys ask={ask} answers={["Allow once", "Don't allow"]} recommended={ask === "assieme" ? 0 : undefined} onAnswer={onAnswer} />);
    fireEvent.keyDown(window, { key: "1" });
    fireEvent.keyDown(window, { key: "2" });
    expect(onAnswer, ask).not.toHaveBeenCalled();
    const keys = screen.getAllByRole("button");
    expect(keys.map((k) => k.textContent), ask).toEqual(["Allow once", "Don't allow"]);
    expect(keys.some((k) => k.hasAttribute("aria-keyshortcuts")), ask).toBe(false);
    focus(keys[0]);
    expect(screen.queryByRole("tooltip"), ask).toBeNull();
    fireEvent.click(keys[1]);
    expect(onAnswer, ask).toHaveBeenCalledWith(1);
    unmount();
  }
});

test("Sheet: focus on the primary key, Tab stays inside, Escape closes, focus returns to the opener", () => {
  const onClose = vi.fn();
  const opener = document.createElement("button");
  document.body.append(opener);
  opener.focus();
  const { unmount } = render(
    <Sheet title="Stop checkout-service?" onClose={onClose} actions={<><Key>Stop team</Key><Key kind="primary">Keep them running</Key></>}>
      <p>6 agents stop.</p>
    </Sheet>,
  );
  const dialog = screen.getByRole("dialog", { name: "Stop checkout-service?" });
  const [stop, keep] = dialog.querySelectorAll("button");
  expect(document.activeElement).toBe(keep);
  fireEvent.keyDown(keep, { key: "Tab" });
  expect(document.activeElement).toBe(stop);
  fireEvent.keyDown(dialog, { key: "Escape" });
  expect(onClose).toHaveBeenCalled();
  unmount();
  expect(document.activeElement).toBe(opener);
  opener.remove();
});

test("Sheet: size sets the width, and close: true adds the ×", () => {
  const onClose = vi.fn();
  const { unmount } = render(<Sheet title="Add a coding agent" size="md" close onClose={onClose}>Form</Sheet>);
  expect(screen.getByRole("dialog").style.width).toBe("var(--size-sheet-md)");
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(onClose).toHaveBeenCalledOnce();
  unmount();
  render(<Sheet title="Continue?" onClose={() => {}} />);
  expect(screen.getByRole("dialog").style.width).toBe("var(--size-sheet)");
  expect(screen.queryByRole("button", { name: "Close" })).toBeNull(); // confirmations have no ×
});

test("IconButton: named by what it does; the flag says whether it is on", () => {
  render(<><IconButton icon="more" /><IconButton icon="flag" on /><IconButton icon="close" aria-label="Close the find bar" /></>);
  expect(screen.getByRole("button", { name: "More" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Mark for follow-up" }).getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByRole("button", { name: "Close the find bar" })).toBeTruthy();
});

const focus = (el: HTMLElement) => act(() => el.focus());

test("IconButton: every icon says its name on focus, in a hover text and never in a title", () => {
  const names = { more: "More", close: "Close", flag: "Mark for follow-up", list: "Hide the list", reply: "Write a reply", previous: "Previous",
    next: "Next", editor: "Open in editor", edit: "Edit", remove: "Remove", expand: "Open full size", shrink: "Show the list", settings: "Settings",
    history: "Show history", add: "New task", bell: "Pause notifications for 1 hour", "bell-off": "Resume notifications" } as const;
  for (const [icon, name] of Object.entries(names)) {
    const { unmount } = render(<IconButton icon={icon as keyof typeof names} />);
    const button = screen.getByRole("button", { name });
    expect(button, icon).not.toHaveAttribute("title");
    expect(button.querySelector("svg")!.children.length, icon).toBeGreaterThan(0);
    focus(button);
    expect(screen.getByRole("tooltip"), icon).toHaveTextContent(new RegExp(`^${name}$`));
    unmount();
  }
});

test("IconButton: a tip and a shortcut show in place of the name, which stays the label; words beside the icon need none", () => {
  const { unmount } = render(<IconButton icon="flag" aria-label="Mark planner for follow-up" tip="Mark for follow-up" keys="⌘⇧L" />);
  const flag = screen.getByRole("button", { name: "Mark planner for follow-up" });
  focus(flag);
  expect(screen.getByRole("tooltip")).toHaveTextContent("Mark for follow-up ⌘⇧L");
  expect(flag).toHaveAttribute("aria-pressed", "false");
  unmount();
  render(<IconButton icon="list">2 agents need you</IconButton>);
  focus(screen.getByRole("button"));
  expect(screen.queryByRole("tooltip")).toBeNull();
});

test("IconButton: an open history says what a click does, and is not a pressed button", () => {
  const { rerender } = render(<IconButton icon="history" />);
  expect(screen.getByRole("button", { name: "Show history" })).not.toHaveAttribute("aria-pressed");
  rerender(<IconButton icon="history" on />);
  expect(screen.getByRole("button", { name: "Hide history" })).not.toHaveAttribute("aria-pressed");
});

test("IconButton: the question mark explains on focus and on a click, and the text is its description", () => {
  render(<IconButton icon="help" aria-label="About tools" tip={["One.", "Two."]} />);
  const help = screen.getByRole("button", { name: "About tools" });
  expect(help).toHaveAccessibleDescription("One. Two.");
  const paragraphs = () => [...screen.getByRole("tooltip").children].map((c) => c.textContent);
  focus(help);
  expect(paragraphs()).toEqual(["One.", "Two."]);
  act(() => help.blur());
  expect(screen.queryByRole("tooltip")).toBeNull();
  fireEvent.click(help);
  expect(paragraphs()).toEqual(["One.", "Two."]);
});

test("Segmented: the arrows reach an unavailable choice that says why, and don't choose it", () => {
  const onChange = vi.fn();
  render(<Segmented label="Start from" value="new" onChange={onChange}
    options={[{ value: "new", label: "New" }, { value: "saved", label: "Saved team", disabled: true, tip: "You have no saved team yet" }, { value: "file", label: "File" }]} />);
  const [first, saved] = screen.getAllByRole("radio");
  focus(first);
  fireEvent.keyDown(first, { key: "ArrowRight" });
  expect(saved).toHaveFocus();
  expect(screen.getByRole("tooltip")).toHaveTextContent("You have no saved team yet");
  fireEvent.click(saved);
  expect(onChange).not.toHaveBeenCalled();
  fireEvent.keyDown(saved, { key: "ArrowRight" });
  expect(onChange).toHaveBeenLastCalledWith("file");
});

test("Toggle, MenuButton and Dropdown say a second fact; an open menu hides it", () => {
  render(<>
    <Toggle label="Keep awake" checked onChange={() => {}} tip="Only while agents run" />
    <MenuButton label="Appearance" tip="Light comes later"><MenuItem checked={false}>Dark</MenuItem></MenuButton>
    <Dropdown label="Limit" value="a" onChange={() => {}} options={[{ value: "a", label: "None" }]} tip="For each day" />
  </>);
  expect(screen.getByRole("switch", { name: "Keep awake" })).toHaveAccessibleDescription("Only while agents run");
  expect(screen.getByRole("button", { name: "Limit None" })).toHaveAccessibleDescription("For each day");
  const menu = screen.getByRole("button", { name: "Appearance" });
  focus(menu);
  expect(screen.getByRole("tooltip")).toHaveTextContent("Light comes later");
  fireEvent.click(menu);
  expect(screen.getByRole("menu")).toBeTruthy();
  expect(screen.queryByRole("tooltip")).toBeNull();
});

test("SidePanel: × and the scrim close it", () => {
  const onClose = vi.fn();
  const { container } = render(<SidePanel title="Team brief" subtitle="Agents read it." onClose={onClose}>Goal</SidePanel>);
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.click(container.querySelector(".ui-side-scrim")!);
  expect(onClose).toHaveBeenCalledTimes(2);
});

test("Menu: opens on the button, arrows move, Escape closes back to the button, an item closes it", () => {
  const pick = vi.fn();
  render(
    <MenuButton label="Appearance">
      <MenuItem checked onSelect={pick}>Dark</MenuItem>
      <MenuItem checked={false} disabled hint="Coming soon">Light</MenuItem>
      <MenuDivider />
      <MenuItem checked={false} onSelect={pick}>Still</MenuItem>
    </MenuButton>,
  );
  const button = screen.getByRole("button", { name: "Appearance" });
  fireEvent.click(button);
  const menu = screen.getByRole("menu");
  const items = screen.getAllByRole("menuitemradio");
  expect(items[0].getAttribute("aria-checked")).toBe("true");
  expect(document.activeElement).toBe(items[0]);
  fireEvent.keyDown(menu, { key: "ArrowDown" }); // skips the disabled Light
  expect(document.activeElement).toBe(items[2]);
  fireEvent.keyDown(menu, { key: "ArrowDown" }); // wraps
  expect(document.activeElement).toBe(items[0]);
  fireEvent.keyDown(menu, { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(button);
  fireEvent.click(button);
  fireEvent.click(screen.getByText("Still"));
  expect(pick).toHaveBeenCalledOnce();
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.click(button);
  fireEvent.mouseDown(document.body);
  expect(screen.queryByRole("menu")).toBeNull();
});

test("Segmented: one choice checked, arrows change it", () => {
  const onChange = vi.fn();
  render(<Segmented label="Review" value="end" onChange={onChange}
    options={[{ value: "every", label: "Every change" }, { value: "end", label: "At the end" }]} />);
  const end = screen.getByRole("radio", { name: "At the end" });
  expect(end.getAttribute("aria-checked")).toBe("true");
  fireEvent.keyDown(end, { key: "ArrowRight" });
  expect(onChange).toHaveBeenLastCalledWith("every");
  fireEvent.click(screen.getByRole("radio", { name: "Every change" }));
  expect(onChange).toHaveBeenCalledTimes(2);
});

test("Toggle: a wordless switch that flips", () => {
  const onChange = vi.fn();
  render(<Toggle label="Keep this Mac awake" checked={false} onChange={onChange} />);
  const sw = screen.getByRole("switch", { name: "Keep this Mac awake" });
  expect(sw.getAttribute("aria-checked")).toBe("false");
  expect(sw.textContent).toBe("");
  fireEvent.click(sw);
  expect(onChange).toHaveBeenCalledWith(true);
});

test("CheckRow: each state says what it is, its mark drawn by StatusMark", () => {
  const { container } = render(<><CheckRow state="done">Connected</CheckRow><CheckRow state="running">Installing</CheckRow><CheckRow state="warn">Sign in</CheckRow>
    <CheckRow state="note">Docker is old</CheckRow><CheckRow state="pending">Start agents</CheckRow></>);
  expect(screen.getByText("Done:")).toBeInTheDocument();
  expect(screen.getByText("In progress:")).toBeInTheDocument();
  expect(screen.queryByRole("img", { name: "Working" })).toBeNull(); // one label, not two
  expect(screen.getByText("Needs you:")).toBeInTheDocument();
  expect(screen.getByText("Note:")).toBeInTheDocument();
  expect(screen.getByText("Not started:")).toBeInTheDocument();
  expect(container.querySelectorAll(".ui-check .mark svg")).toHaveLength(5); // pending is a dashed ring, not blank
  expect(container.querySelector(".ui-check.pending circle")!.getAttribute("stroke-dasharray")).toBe("2.6 1.72");
});

test("CheckRow twoLine: a title with the detail on its own line", () => {
  const { container } = render(<CheckRow state="failed" twoLine detail="Open Docker, then check again.">Docker isn't running</CheckRow>);
  expect(container.querySelector(".ui-check.two-line .title")!.textContent).toBe("Docker isn't running");
  expect(container.querySelector(".ui-check.two-line .detail")!.textContent).toBe("Open Docker, then check again.");
});

test("AnswerKeys: ignores held keys, handled keys, and keys inside a sheet or menu open over it", () => {
  const onAnswer = vi.fn();
  render(<>
    <AnswerKeys answers={["Behind a flag", "To main"]} onAnswer={onAnswer} />
    <div role="dialog"><button type="button">Stop team</button></div>
  </>);
  fireEvent.keyDown(window, { key: "1", repeat: true });
  fireEvent.keyDown(screen.getByRole("button", { name: "Stop team" }), { key: "1" });
  const handled = new KeyboardEvent("keydown", { key: "1", cancelable: true });
  handled.preventDefault();
  window.dispatchEvent(handled);
  expect(onAnswer).not.toHaveBeenCalled();
  fireEvent.keyDown(screen.getByRole("button", { name: /Behind a flag/ }), { key: "2" }); // focus on its own key still answers
  expect(onAnswer).toHaveBeenCalledWith(1);
});

test("Sheet: Tab also reaches inputs, selects and links", () => {
  render(<Sheet title="Connect" onClose={() => {}} actions={<Key kind="primary">Test</Key>}><input aria-label="Address" /><a href="#x">Help</a></Sheet>);
  const dialog = screen.getByRole("dialog");
  const key = screen.getByRole("button", { name: "Test" });
  fireEvent.keyDown(key, { key: "Tab" }); // last → first
  expect(document.activeElement).toBe(screen.getByLabelText("Address"));
  fireEvent.keyDown(dialog, { key: "Tab", shiftKey: true });
  expect(document.activeElement).toBe(key);
});

test("Segmented: with no enabled choice selected, the first enabled option is the Tab stop", () => {
  render(<Segmented label="Review" value="end" onChange={() => {}}
    options={[{ value: "every", label: "Every change", disabled: true }, { value: "mine", label: "Decide for me" }, { value: "end", label: "At the end", disabled: true }]} />);
  expect(screen.getByRole("radio", { name: "Decide for me" }).tabIndex).toBe(0);
});

test("Menu: Tab closes it with focus back on its button", () => {
  render(<MenuButton label="Appearance"><MenuItem checked>Dark</MenuItem></MenuButton>);
  fireEvent.click(screen.getByRole("button", { name: "Appearance" }));
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Tab" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Appearance" }));
});

test("AnswerKeys: a question on a page that Settings covers does not answer to digits", () => {
  const onAnswer = vi.fn();
  render(<div inert><AnswerKeys answers={["Behind a flag", "To main"]} onAnswer={onAnswer} /></div>);
  fireEvent.keyDown(window, { key: "1" });
  expect(onAnswer).not.toHaveBeenCalled();
});

test("AnswerKeys: a modal open elsewhere owns the digits, even with focus on the page behind it", () => {
  const onAnswer = vi.fn();
  render(<><AnswerKeys answers={["Behind a flag", "To main"]} onAnswer={onAnswer} /><div role="dialog" aria-modal="true">Stop planner?</div></>);
  fireEvent.keyDown(document.body, { key: "1" });
  expect(onAnswer).not.toHaveBeenCalled();
});

test("a menu that would pass the window's bottom opens upward, or scrolls when neither side has room", () => {
  const rect = (top: number, height: number) => ({ top, bottom: top + height, height, left: 0, right: 0, width: 0, x: 0, y: top, toJSON: () => ({}) });
  const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect");
  const open = (anchorTop: number, menuHeight: number) => {
    spy.mockImplementation(function (this: HTMLElement) {
      return (this.getAttribute("role") === "menu" ? rect(anchorTop + 30, menuHeight) : rect(anchorTop, 24)) as DOMRect;
    });
    render(<MenuButton label="Model"><MenuItem>Haiku</MenuItem></MenuButton>);
    fireEvent.click(screen.getByRole("button", { name: "Model" }));
    const style = screen.getByRole("menu").style;
    cleanup();
    return style;
  };
  vi.stubGlobal("innerHeight", 800);
  expect(open(100, 300).bottom).toBe(""); // fits below
  expect(open(600, 300).bottom).toBe("206px"); // room above: 6 px over the button
  const tall = open(300, 700);
  expect(tall.maxHeight).toBe("462px"); // the room below, 8 px inside the edge; the rows scroll in the box inside
  spy.mockRestore();
  vi.unstubAllGlobals();
});

test("a menu that would pass the window's right edge moves left to stay inside it", () => { // bug 7
  const box = (left: number, width: number) => ({ top: 100, bottom: 124, height: 24, left, right: left + width, width, x: left, y: 100, toJSON: () => ({}) });
  const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect");
  const open = (anchorLeft: number) => {
    spy.mockImplementation(function (this: HTMLElement) {
      return (this.getAttribute("role") === "menu" ? box(anchorLeft, 352) : box(anchorLeft, 120)) as DOMRect;
    });
    render(<MenuButton label="Coding agent"><MenuItem>Codex</MenuItem></MenuButton>);
    fireEvent.click(screen.getByRole("button", { name: "Coding agent" }));
    const left = screen.getByRole("menu").style.left;
    cleanup();
    return left;
  };
  vi.stubGlobal("innerWidth", 1000);
  vi.stubGlobal("innerHeight", 800);
  expect(open(100)).toBe("100px"); // fits: under its button
  expect(open(800)).toBe("640px"); // 800 + 352 would end at 1152: 8 px inside the edge instead
  spy.mockRestore();
  vi.unstubAllGlobals();
});

test("a menu row can carry a second action", () => {
  const pick = vi.fn(), second = vi.fn();
  render(
    <MenuButton label="This Mac">
      <MenuItem checked={false} hint="2 agents" onSelect={pick} second={{ label: "Open in new window", spoken: "Open docs-site in new window", onSelect: second }}>docs-site</MenuItem>
      <MenuItem>New team…</MenuItem>
    </MenuButton>,
  );
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  const other = screen.getByRole("menuitem", { name: "Open docs-site in new window" });
  expect(other.textContent).toBe("Open in new window");
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(other);
  fireEvent.click(other);
  expect(second).toHaveBeenCalledOnce();
  expect(pick).not.toHaveBeenCalled();
  expect(screen.queryByRole("menu")).toBeNull();
});

test("onOpen runs each time the menu opens", () => {
  const onOpen = vi.fn();
  render(<MenuButton label="This Mac" onOpen={onOpen}><MenuItem>notes</MenuItem></MenuButton>);
  const button = screen.getByRole("button", { name: "This Mac" });
  fireEvent.click(button);
  fireEvent.click(button);
  fireEvent.click(button);
  expect(onOpen).toHaveBeenCalledTimes(2);
});

test("a folder row toggles and keeps the menu open", () => {
  const onToggle = vi.fn();
  render(<MenuButton label="This Mac"><MenuFolder name="Northwind" open onToggle={onToggle} /></MenuButton>);
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  const folder = screen.getByRole("menuitem", { name: /Northwind/ });
  expect(folder.getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(folder);
  expect(onToggle).toHaveBeenCalledOnce();
  expect(screen.getByRole("menu")).toBeTruthy();
});

test("a closed folder row shows its count and needs", () => {
  render(<MenuButton label="This Mac"><MenuFolder name="Side projects" open={false} hint="3 teams" needs="1 needs you" onToggle={() => {}} /></MenuButton>);
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  const folder = screen.getByRole("menuitem", { name: /Side projects/ });
  expect(folder.getAttribute("aria-expanded")).toBe("false");
  expect(folder.querySelector(".hint")!.textContent).toBe("3 teams · 1 needs you");
  expect(folder.querySelector(".needs")!.textContent).toBe("1 needs you");
});

const rowMenu = (pick = vi.fn()) => (
  <MenuButton label="This Mac">
    <MenuItem mono rowMenu={<><MenuHeading>docs-site</MenuHeading><MenuItem onSelect={pick}>Open in new window</MenuItem><MenuItem>Remove from folder</MenuItem></>}>docs-site</MenuItem>
    <MenuItem>notes</MenuItem>
  </MenuButton>
);

test("Control-click opens the row menu and Escape closes only it", () => {
  render(rowMenu());
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  const row = screen.getByRole("menuitem", { name: "docs-site" });
  fireEvent.contextMenu(row);
  const menus = screen.getAllByRole("menu");
  expect(menus).toHaveLength(2);
  expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Open in new window" }));
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(screen.getAllByRole("menu")).toHaveLength(1);
  expect(document.activeElement).toBe(row);
});

test("Shift+F10 opens the row menu from the keyboard, and choosing an item closes both menus", () => {
  const pick = vi.fn();
  render(rowMenu(pick));
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  fireEvent.keyDown(document.activeElement!, { key: "F10", shiftKey: true });
  expect(screen.getAllByRole("menu")).toHaveLength(2);
  fireEvent.click(screen.getByRole("menuitem", { name: "Open in new window" }));
  expect(pick).toHaveBeenCalledOnce();
  expect(screen.queryByRole("menu")).toBeNull();
});

test("arrow keys in the outer menu skip the row menu's items, and the row menu's arrows stay in it", () => {
  render(rowMenu());
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  const [row, notes] = [screen.getByRole("menuitem", { name: "docs-site" }), screen.getByRole("menuitem", { name: "notes" })];
  fireEvent.contextMenu(row);
  const open = screen.getByRole("menuitem", { name: "Open in new window" });
  fireEvent.keyDown(open, { key: "ArrowDown" });
  expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Remove from folder" }));
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(open);
  fireEvent.keyDown(open, { key: "Escape" });
  fireEvent.keyDown(row, { key: "ArrowDown" });
  expect(document.activeElement).toBe(notes);
});

test("ArrowRight opens a submenu; ArrowLeft closes it", () => {
  render(
    <MenuButton label="This Mac">
      <MenuItem keepOpen submenu={<><MenuItem checked>Northwind</MenuItem><MenuItem checked={false}>Side projects</MenuItem></>}>Move to folder</MenuItem>
    </MenuButton>,
  );
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  const move = screen.getByRole("menuitem", { name: "Move to folder" });
  expect(move.getAttribute("aria-haspopup")).toBe("menu");
  fireEvent.keyDown(move, { key: "ArrowRight" });
  expect(document.activeElement).toBe(screen.getByRole("menuitemradio", { name: "Northwind" }));
  fireEvent.keyDown(document.activeElement!, { key: "ArrowLeft" });
  expect(screen.queryByRole("menuitemradio", { name: "Northwind" })).toBeNull();
  expect(document.activeElement).toBe(move);
  fireEvent.click(move); // a click opens it too, and keeps the menu open
  expect(screen.getByRole("menuitemradio", { name: "Northwind" })).toBeTruthy();
});

test("the name field keeps Home and Escape to itself and saves on Enter", () => {
  const onSave = vi.fn(), onCancel = vi.fn();
  render(
    <MenuButton label="This Mac">
      <MenuItem>notes</MenuItem>
      <MenuNameField initial="Northwind" onSave={onSave} onCancel={onCancel} error="A folder with this name already exists." />
    </MenuButton>,
  );
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  const field = screen.getByRole("textbox", { name: "Folder name" }) as HTMLInputElement;
  expect(field.value).toBe("Northwind");
  expect(screen.getByText("A folder with this name already exists.")).toBeTruthy();
  field.focus();
  fireEvent.keyDown(field, { key: "Home" });
  expect(document.activeElement).toBe(field);
  fireEvent.change(field, { target: { value: "Clients" } });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(onSave).toHaveBeenCalledWith("Clients");
  fireEvent.keyDown(field, { key: "Escape" });
  expect(onCancel).toHaveBeenCalledOnce();
  expect(screen.getByRole("menu")).toBeTruthy();
});

test("MenuItem draws Paper's markup: the hint at the end, an SVG tick at the start, mono names", () => {
  const { container } = render(<><MenuItem hint="⌘N">New team…</MenuItem><MenuItem mono checked>notes</MenuItem></>);
  expect(container.innerHTML).toBe(
    '<button type="button" role="menuitem" tabindex="-1" class="ui-menu-item"><span class="label">New team…</span><span class="hint">⌘N</span></button>'
    + '<button type="button" role="menuitemradio" aria-checked="true" tabindex="-1" class="ui-menu-item"><span class="check"><svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="var(--color-text)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2.5 7.5l3 3 6-7"></path></svg></span><span class="label mono">notes</span></button>',
  );
});

test("MenuItem: detail, allowed and refused lines sit under a strong label, each line read out with it", () => {
  render(<MenuItem strong detail="Asks before each change." allowed="Edits files in its copy" refused="Pushes to main">Ask first</MenuItem>);
  const row = screen.getByRole("menuitem");
  expect(row.querySelector(".label")!.className).toBe("label strong");
  expect(row.querySelector(".detail")!.textContent).toBe("Asks before each change.");
  expect([...row.querySelectorAll(".line")].map((l) => l.textContent)).toEqual([" Edits files in its copy", " Pushes to main"]);
  expect(row).toHaveAccessibleName("Ask first Asks before each change. Allowed Edits files in its copy Not allowed Pushes to main");
});

test("an indented team row and its needs", () => {
  render(<MenuItem indent hint="6 agents" needs="1 needs you">checkout-service</MenuItem>);
  const row = screen.getByRole("menuitem");
  expect(row.className).toBe("ui-menu-item indent");
  expect(row.querySelector(".hint")!.textContent).toBe("6 agents · 1 needs you");
});

test("a row menu takes focus only once it is visible", () => {
  const seen: string[] = [];
  const real = HTMLElement.prototype.focus;
  const spy = vi.spyOn(HTMLElement.prototype, "focus").mockImplementation(function (this: HTMLElement) {
    const pop = this.closest<HTMLElement>("[data-popover]");
    if (pop) seen.push(pop.style.visibility);
    real.call(this);
  });
  render(rowMenu());
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  fireEvent.contextMenu(screen.getByRole("menuitem", { name: "docs-site" }));
  expect(seen.length).toBeGreaterThan(0);
  expect(seen).not.toContain("hidden");
  spy.mockRestore();
});

test("Control-click on a second row closes the first row's menu", () => {
  render(
    <MenuButton label="This Mac">
      <MenuItem rowMenu={<MenuItem>Open in new window</MenuItem>}>docs-site</MenuItem>
      <MenuItem rowMenu={<MenuItem>Open notes in new window</MenuItem>}>notes</MenuItem>
    </MenuButton>,
  );
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  fireEvent.contextMenu(screen.getByRole("menuitem", { name: "docs-site" }));
  const notes = screen.getByRole("menuitem", { name: "notes" });
  fireEvent.mouseDown(notes);
  fireEvent.contextMenu(notes);
  expect(screen.getAllByRole("menu")).toHaveLength(2);
  expect(screen.getByRole("menuitem", { name: "Open notes in new window" })).toBeTruthy();
});

test("a submenu opens on pointing without taking focus, a click keeps it open, and pointing at another item closes it", () => {
  render(
    <MenuButton label="This Mac">
      <MenuItem rowMenu={<>
        <MenuItem keepOpen submenu={<><MenuItem checked>Northwind</MenuItem><MenuItem>New folder…</MenuItem></>}>Move to folder</MenuItem>
        <MenuItem>Remove from folder</MenuItem>
      </>}>docs-site</MenuItem>
    </MenuButton>,
  );
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  fireEvent.contextMenu(screen.getByRole("menuitem", { name: "docs-site" }));
  const move = screen.getByRole("menuitem", { name: "Move to folder" });
  expect(move.querySelector(".hint")).toBeNull(); // the chevron is an SVG at the end, not a hint
  expect(move.lastElementChild!.getAttribute("class")).toBe("chevron");
  const before = document.activeElement;
  fireEvent.mouseEnter(move);
  expect(screen.getByRole("menuitemradio", { name: "Northwind" })).toBeTruthy();
  expect(document.activeElement).toBe(before);
  fireEvent.click(move);
  expect(document.activeElement).toBe(screen.getByRole("menuitemradio", { name: "Northwind" }));
  fireEvent.mouseOver(screen.getAllByRole("menu")[1]); // the row menu's own padding, on the way across
  expect(screen.queryByRole("menuitemradio", { name: "Northwind" })).not.toBeNull();
  fireEvent.mouseOver(screen.getByRole("menuitem", { name: "Remove from folder" }));
  expect(screen.queryByRole("menuitemradio", { name: "Northwind" })).toBeNull();
});

test("a limit is a plain × without a ring", () => {
  const { container } = render(<><StatusMark state="limit" label="Not allowed" /><MenuItem refused="Pushes to main">Safe</MenuItem></>);
  expect(container.querySelector("circle")).toBeNull();
  expect(screen.getAllByRole("img", { name: "Not allowed" })).toHaveLength(2); // the menu's refused lines are limits, not failures
});

test("a disabled row with a reason keeps the reason readable", () => {
  withCss(<Dropdown label="Give it to" value="" onChange={() => {}} options={[{ value: "", label: "Not assigned yet" },
    { value: "reviewer", label: "reviewer", detail: "Only reads", disabled: true }, { value: "tester", label: "tester", disabled: true }]} />);
  fireEvent.click(screen.getByRole("button", { name: /Give it to/ }));
  const row = screen.getByRole("menuitemradio", { name: /reviewer/ });
  expect(row).toHaveAttribute("aria-disabled", "true");
  expect([row, screen.getByText("Only reads"), screen.getByText("reviewer")].map(opacity)).toEqual(["1", "1", "0.5"]);
  expect(opacity(screen.getByRole("menuitemradio", { name: "tester" }))).toBe("0.5"); // no reason: the whole row dims
});

test("names in backticks are set in the code font, in rows and check lines", () => {
  render(<><MenuItem detail="Stops `planner`" hint="on `main`">Restart `planner`</MenuItem><CheckRow state="done" detail="on `shop`">Installed on `mini`</CheckRow></>);
  expect(document.body.textContent).not.toContain("`");
  expect([...document.querySelectorAll("code")].map((c) => c.textContent)).toEqual(["planner", "planner", "main", "mini", "shop"]);
});

test("the leave hint shows only while typing goes to the terminal", () => {
  const { rerender } = render(<TerminalFrame aside="⌘L to leave" focused={false}>x</TerminalFrame>);
  expect(screen.queryByText("⌘L to leave")).toBeNull();
  rerender(<TerminalFrame aside="⌘L to leave" focused>x</TerminalFrame>);
  expect(screen.getByText("⌘L to leave").closest(".ui-terminal")).toHaveClass("focused");
  rerender(<TerminalFrame aside="Read at 14:20">x</TerminalFrame>); // another note, on a frame that says nothing of focus
  expect(screen.getByText("Read at 14:20").closest(".ui-terminal")).not.toHaveClass("focused");
});

test("AnswerKeys: a chosen radio elsewhere types nothing, so the digits still answer", () => {
  const onAnswer = vi.fn();
  render(<><Radio name="who" checked onChange={() => {}} aria-label="Claude Code" /><input aria-label="Reply" />
    <AnswerKeys answers={["Behind a flag", "To main"]} onAnswer={onAnswer} /></>);
  fireEvent.keyDown(screen.getByLabelText("Reply"), { key: "2" });
  expect(onAnswer).not.toHaveBeenCalled();
  fireEvent.keyDown(screen.getByRole("radio"), { key: "2" });
  expect(onAnswer).toHaveBeenCalledExactlyOnceWith(1);
});

test("TextAction `align` and StatusMark `inLine` ask for their place", () => {
  const { container } = render(<><TextAction align="start">Undo</TextAction><TextAction align="end">Show</TextAction><StatusMark state="note" inLine /></>);
  expect(screen.getByRole("button", { name: "Undo" })).toHaveClass("align-start");
  expect(screen.getByRole("button", { name: "Show" })).toHaveClass("align-end");
  expect(container.querySelector(".ui-mark")).toHaveClass("in-line");
});

const openMenu = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

test("MenuItem: with a picture the tick stands at the end of the row", () => {
  render(<MenuButton label="Agent"><MenuItem checked picture={<i data-testid="face" />} detail="Anthropic" hint="Install…">Claude Code</MenuItem></MenuButton>);
  openMenu("Agent");
  const row = screen.getByRole("menuitemradio");
  expect(row.firstElementChild).toBe(screen.getByTestId("face"));
  expect(row.lastElementChild).toHaveClass("check");
  expect(row.lastElementChild!.querySelector("svg")).toBeTruthy();
});

test("MenuSwitch: the whole row switches, the menu stays open and the arrows reach it", () => {
  const onChange = vi.fn();
  render(<MenuButton label="Tools">
    <MenuItem>First</MenuItem>
    <MenuSwitch checked={false} mono onChange={onChange} detail="Claude Code turns them on or off together">github</MenuSwitch>
    <MenuSwitch checked disabled onChange={onChange} detail="Set in the project">linear</MenuSwitch>
  </MenuButton>);
  openMenu("Tools");
  const [github, linear] = screen.getAllByRole("menuitemcheckbox");
  expect(github).toHaveAttribute("aria-checked", "false");
  expect(github).toHaveAccessibleName("github Claude Code turns them on or off together");
  fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" });
  expect(github).toHaveFocus();
  fireEvent.click(github); // Enter and Space press a button
  expect(onChange).toHaveBeenCalledExactlyOnceWith(true);
  fireEvent.click(linear);
  expect(onChange).toHaveBeenCalledOnce();
  expect(screen.getByRole("menu")).toBeTruthy();
});

test("MenuChoices: a named group; Left and Right move, a choice keeps the menu open, and a step fills those before it", () => {
  const onChange = vi.fn();
  const options = [{ value: "low", label: "Low" }, { value: "medium", label: "Medium", tip: "A good default" }, { value: "high", label: "High" }];
  const { rerender } = render(<MenuButton label="Agent"><MenuChoices label="Model" look="segments" options={options} value="low" onChange={onChange} /></MenuButton>);
  openMenu("Agent");
  const choice = (name: string) => screen.getByRole("menuitemradio", { name });
  expect(screen.getByRole("group", { name: "Model" })).toBeTruthy();
  expect(choice("Low")).toHaveFocus();
  fireEvent.keyDown(choice("Low"), { key: "ArrowRight" });
  expect(choice("Medium")).toHaveFocus();
  expect(screen.getByRole("tooltip")).toHaveTextContent("A good default");
  fireEvent.keyDown(choice("Medium"), { key: "ArrowLeft" });
  expect(choice("Low")).toHaveFocus();
  fireEvent.click(choice("High"));
  expect(onChange).toHaveBeenCalledExactlyOnceWith("high");
  expect(screen.getByRole("menu")).toBeTruthy();
  rerender(<MenuButton label="Agent"><MenuChoices label="Thinking effort" look="steps" options={options} value="medium" onChange={onChange} /></MenuButton>);
  expect(screen.getAllByRole("menuitemradio").map((c) => [c.getAttribute("aria-checked"), c.className, (c.firstElementChild as HTMLElement).style.height]))
    .toEqual([["false", "on", "12px"], ["true", "on", "24px"], ["false", "", "36px"]]);
  act(() => choice("High").focus()); // a bar has no words of its own
  expect(screen.getByRole("tooltip")).toHaveTextContent("High");
});

test("Menu: `data-menu-first` takes the first focus; a text field keeps Home and End, and the arrows leave it", () => {
  render(<MenuButton label="Tools"><MenuItem>Before</MenuItem><input aria-label="Search tools" data-menu-first /><MenuItem>github</MenuItem></MenuButton>);
  openMenu("Tools");
  const search = screen.getByRole("textbox");
  expect(search).toHaveFocus();
  expect(fireEvent.keyDown(search, { key: "Home" })).toBe(true); // the field's own
  expect(fireEvent.keyDown(search, { key: "End" })).toBe(true);
  expect(search).toHaveFocus();
  fireEvent.keyDown(search, { key: "ArrowDown" });
  expect(screen.getByRole("menuitem", { name: "github" })).toHaveFocus();
  fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowUp" });
  expect(search).toHaveFocus();
  fireEvent.click(search);
  expect(screen.getByRole("menu")).toBeTruthy();
});

test("Menu: new items while it is open keep it open, with the focus on the same row", () => {
  const ui = (rows: string[]) => <MenuButton label="Agent">{rows.map((r) => <MenuItem key={r}>{r}</MenuItem>)}</MenuButton>;
  const { rerender } = render(ui(["Codex", "Gemini CLI"]));
  openMenu("Agent");
  fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" });
  rerender(ui(["Claude Code", "Codex", "Gemini CLI", "OpenCode"]));
  expect(screen.getByRole("menuitem", { name: "Gemini CLI" })).toHaveFocus();
});

test("MenuItem: submenuWidth sets how wide its submenu is", () => {
  render(<MenuButton label="Agent"><MenuItem submenu={<MenuItem>GPT</MenuItem>} submenuWidth={360}>Model</MenuItem></MenuButton>);
  openMenu("Agent");
  fireEvent.click(screen.getByRole("menuitem", { name: "Model" }));
  expect(screen.getAllByRole("menu")[1].style.width).toBe("360px");
});

test("Dropdown: `more` stands last, after a divider, and closes the menu", () => {
  const other = vi.fn();
  render(<Dropdown label="Limit" value="a" onChange={() => {}} options={[{ value: "a", label: "None" }]} align="end" more={<MenuItem onSelect={other}>Other…</MenuItem>} />);
  openMenu("Limit None");
  const last = screen.getByRole("menuitem", { name: "Other…" });
  expect(last.previousElementSibling).toBe(screen.getByRole("separator"));
  fireEvent.click(last);
  expect(other).toHaveBeenCalledOnce();
  expect(screen.queryByRole("menu")).toBeNull();
});

test("Sheet and SidePanel with a picture: the × closes, the picture is silent, and the title or `name` names the dialog", () => {
  const onClose = vi.fn();
  const picture = { src: "/mountain.png", height: 216, children: <i data-testid="musician" /> };
  for (const Part of [Sheet, SidePanel]) {
    const { unmount } = render(<Part title="Improve this team" subtitle="2 suggestions" picture={picture} onClose={onClose}>Body</Part>);
    const dialog = screen.getByRole("dialog", { name: "Improve this team" });
    expect(dialog).toHaveTextContent("2 suggestions");
    const art = screen.getByTestId("musician").parentElement!;
    expect(art).toHaveAttribute("aria-hidden", "true");
    expect([art.style.height, art.style.backgroundImage]).toEqual(["216px", 'url("/mountain.png")']);
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    unmount();
  }
  expect(onClose).toHaveBeenCalledTimes(2);
  render(<SidePanel title={<><code>builder-4</code><button>Rename</button></>} name="Add agent" picture={{ src: "/a.png" }} icon={<i data-testid="icon" />} onClose={onClose}>Body</SidePanel>);
  expect(screen.getByRole("dialog", { name: "Add agent" })).toBeTruthy();
  expect(screen.queryByTestId("icon")).toBeNull(); // the picture has the musician
  expect(document.querySelector(".ui-picture-art")).toHaveStyle({ height: "168px" });
});

test("Sheet with a picture: a key at the end of the title's row", () => {
  render(<Sheet title="What’s new" size="md" titleEnd={<Key>Restart</Key>} picture={{ src: "/a.png" }} onClose={() => {}} />);
  expect(screen.getByRole("heading").closest(".ui-title-row")).toContainElement(screen.getByRole("button", { name: "Restart" }));
});

test("SidePanel: no footer without one, also with a picture", () => {
  const { container } = render(<SidePanel title="Team brief" picture={{ src: "/a.png" }} onClose={() => {}}>Goal</SidePanel>);
  expect(container.querySelector(".ui-side-foot")).toBeNull();
});

test("QuestionCard: labelTip shows on focus of the label, which is a Tab stop only then", () => {
  const { rerender } = render(<QuestionCard tone="needs" label="Waiting for you for 12 min" question="Go?" />);
  expect(screen.getByText("Waiting for you for 12 min")).not.toHaveAttribute("tabindex");
  rerender(<QuestionCard tone="needs" label="Waiting for you for 12 min" labelTip="Waiting for you since 14:19" question="Go?" />);
  const label = screen.getByText("Waiting for you for 12 min");
  expect(label).toHaveAttribute("tabindex", "0");
  focus(label);
  expect(screen.getByRole("tooltip")).toHaveTextContent("Waiting for you since 14:19");
});

test("PanelHeader: the hint stands before the buttons", () => {
  render(<PanelHeader name="planner" hint="⌘L to leave the terminal" end={<IconButton icon="more" />} />);
  const hint = screen.getByText("⌘L to leave the terminal");
  expect(hint.compareDocumentPosition(screen.getByRole("button")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

test("TerminalFrame: with only a terminal in it, it has no bar and is the region Terminal", () => {
  const { container } = render(<TerminalFrame>x</TerminalFrame>);
  expect(container.querySelector("header")).toBeNull();
  expect(screen.getByRole("region", { name: "Terminal" })).toHaveTextContent("x");
});
