import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import { Checkbox, Dropdown, DropdownLabel, TextField } from "./Fields";
import { MenuButton, MenuItem } from "./Menu";

test("Checkbox: Space toggles, Enter and held keys do not, mixed reads as mixed and becomes checked", () => {
  const onChange = vi.fn();
  const { rerender } = render(<Checkbox checked={false} onChange={onChange}>Fix the flaky retry test</Checkbox>);
  const box = screen.getByRole("checkbox", { name: "Fix the flaky retry test" });
  expect(box).not.toBeChecked();
  fireEvent.keyDown(box, { key: " " });
  expect(onChange).toHaveBeenLastCalledWith(true);
  fireEvent.keyDown(box, { key: "Enter" });
  fireEvent.keyDown(box, { key: " ", repeat: true });
  expect(onChange).toHaveBeenCalledOnce();
  fireEvent.click(screen.getByText("Fix the flaky retry test")); // the label toggles it too
  expect(onChange).toHaveBeenCalledTimes(2);
  rerender(<Checkbox checked={false} mixed onChange={onChange} aria-label="All tasks" />);
  const all = screen.getByRole("checkbox", { name: "All tasks" });
  expect(all).toBePartiallyChecked();
  fireEvent.keyDown(all, { key: " " });
  expect(onChange).toHaveBeenLastCalledWith(true);
});

function Agent({ error }: { error?: string }) {
  const [v, setV] = useState<"claude" | "codex" | "none">("none");
  return <Dropdown label="Coding agent" value={v} onChange={setV} error={error}
    options={[{ value: "none", label: "Choose…" }, { value: "claude", label: "Claude Code" }, { value: "codex", label: "Codex", disabled: true }]} />;
}

test("Dropdown: named by its label and value; Arrow Down opens it on the chosen item; choosing closes it with focus back", () => {
  render(<Agent />);
  const field = screen.getByRole("button", { name: "Coding agent Choose…" });
  expect(field.getAttribute("aria-haspopup")).toBe("menu");
  fireEvent.keyDown(field, { key: "ArrowDown" });
  expect(field.getAttribute("aria-expanded")).toBe("true");
  expect(document.activeElement).toBe(screen.getByRole("menuitemradio", { name: "Choose…" }));
  fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" });
  expect(document.activeElement).toBe(screen.getByRole("menuitemradio", { name: "Claude Code" }));
  fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" }); // skips the disabled Codex, wraps
  expect(document.activeElement).toBe(screen.getByRole("menuitemradio", { name: "Choose…" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Claude Code" }));
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Coding agent Claude Code" }));
  fireEvent.click(document.activeElement!);
  expect(document.activeElement).toBe(screen.getByRole("menuitemradio", { name: "Claude Code" })); // opens on the chosen one
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
});

test("Dropdown: an invalid choice is marked and its message read with the field", () => {
  render(<Agent error="Choose a coding agent to continue." />);
  const field = screen.getByRole("button", { name: "Coding agent Choose…" });
  expect(field).toBeInvalid();
  expect(field).toHaveAccessibleDescription("Choose a coding agent to continue.");
});

test("TextField: labelled, one line or several, invalid with its message read out", () => {
  const onChange = vi.fn();
  const { rerender } = render(<TextField label="Team name" value="" onChange={onChange} placeholder="Name this team" />);
  const field = screen.getByRole("textbox", { name: "Team name" });
  expect(field.tagName).toBe("INPUT");
  fireEvent.change(field, { target: { value: "docs" } });
  expect(onChange).toHaveBeenCalledWith("docs");
  expect(field).toBeValid();
  rerender(<TextField label="Team name" value="" onChange={onChange} lines={4} mono error="A team needs a name." />);
  const area = screen.getByRole("textbox", { name: "Team name" });
  expect([area.tagName, area.getAttribute("rows"), area.getAttribute("spellcheck")]).toEqual(["TEXTAREA", "4", "false"]);
  expect(area).toBeInvalid();
  expect(area).toHaveAccessibleDescription("A team needs a name.");
});

test("Dropdown: its label shows above only when asked, and names it either way; an option's hint is at the end of its row", () => {
  const field = (showLabel?: boolean) => <Dropdown label="Give it to" showLabel={showLabel} value="a" onChange={() => {}}
    options={[{ value: "a", label: "builder-1", hint: "Working" }]} />;
  const { rerender } = render(field());
  expect(screen.getByText("Give it to")).not.toBeVisible();
  rerender(field(true));
  expect(screen.getByText("Give it to")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Give it to builder-1" }));
  expect(screen.getByRole("menuitemradio").querySelector(".hint")!.textContent).toBe("Working");
});

test("DropdownLabel: a menu of its own rows looks like a Dropdown", () => {
  const { container } = render(<><Dropdown label="Role" value="b" onChange={() => {}} options={[{ value: "b", label: "Builder" }]} />
    <MenuButton className="ui-dropdown-field" label={<DropdownLabel>Builder</DropdownLabel>}><MenuItem>Builder</MenuItem></MenuButton></>);
  const [own, made] = container.querySelectorAll(".ui-dropdown-field");
  expect(made.querySelector(".value")!.textContent).toBe("Builder");
  expect(made.querySelector(".chevron")!.outerHTML).toBe(own.querySelector(".chevron")!.outerHTML);
});
