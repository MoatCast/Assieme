import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";

import PermissionMenu, { LEVEL_NAME } from "./PermissionMenu";
import { MenuItem } from "./ui";

const SECRETS = "Folders with passwords and keys stay closed";
const open = (over: Partial<Parameters<typeof PermissionMenu>[0]> = {}) => {
  const onChange = vi.fn();
  render(<PermissionMenu role="builder-4" value="safe" onChange={onChange} {...over} />);
  fireEvent.click(screen.getByRole("button"));
  return onChange;
};
const names = () => [...document.querySelectorAll(`[role^="menuitem"]`)].map((i) => i.getAttribute("aria-label") ?? i.textContent);
const row = (name: RegExp) => screen.getByRole("menuitemradio", { name });

test("each level says what it can do, and the chosen one is checked", () => {
  const onChange = open();
  expect(screen.getByRole("button", { name: "Permissions Safe" })).toHaveTextContent("Safe");
  expect(screen.getAllByRole("menuitemradio").map((i) => i.getAttribute("aria-label"))).toEqual([
    "Read only: can’t edit, can’t go online, can’t push", "Safe: can edit, can’t go online, can’t push",
    "Trusted: can edit, can go online, can’t push", "Full control: can edit, can go online, can push"]);
  const tick = "path[d='M2.5 7.5l3 3 6-7']";
  expect(screen.getAllByRole("menuitemradio").map((i) => i.querySelectorAll(`.can ${tick}`).length)).toEqual([0, 1, 2, 3]); // the marks say the same
  expect(row(/^Safe/)).toBeChecked();
  expect(screen.getAllByRole("menuitemradio", { checked: true })).toHaveLength(1);
  expect(screen.getByText("builder-4").tagName).toBe("CODE");
  fireEvent.click(row(/^Trusted/));
  expect(onChange).toHaveBeenCalledExactlyOnceWith("trusted");
  expect(screen.queryByRole("menu")).toBeNull();
});

test("the details are those of the row pointed at or focused, else of the chosen one", () => {
  open();
  const safe = screen.getByText("Can’t install packages, go online or push"), trusted = screen.getByText("Can’t push, release or close programs");
  expect(screen.getByText("Safe, recommended")).toBeVisible();
  expect(safe).toBeVisible();
  expect(trusted).not.toBeVisible();
  act(() => row(/^Trusted/).focus());
  expect(screen.getByText("Also installs packages and goes online")).toBeVisible();
  expect(trusted).toBeVisible();
  expect(safe).not.toBeVisible();
  expect(row(/^Trusted/)).toHaveAccessibleDescription("Trusted Also installs packages and goes online Can’t push, release or close programs");
  fireEvent.mouseEnter(row(/^Read only/));
  expect(screen.getByText("Can’t edit files")).toBeVisible();
  fireEvent.mouseLeave(row(/^Read only/));
  expect(trusted).toBeVisible();
});

test("Full control says that folders with passwords and keys stay closed, unless they are open", () => {
  open({ value: "full", recommended: "full" });
  expect(screen.getByText(SECRETS)).toBeVisible();
  screen.getByText("Full control, recommended");
  cleanup();
  open({ value: "full", secrets: true });
  expect(screen.queryByText(SECRETS)).toBeNull();
  expect(screen.getByText(/^Also pushes, releases and closes programs/)).toBeVisible();
});

test("“Your own rules…” is there only when it can open, and `more` comes after it", () => {
  const own = vi.fn();
  open({ onOwnRules: own, more: <MenuItem>Set as default for new teams</MenuItem>, levels: ["read-only", "full"], value: "full", label: "Your own rules" });
  screen.getByRole("button", { name: "Permissions Your own rules" });
  expect(names()).toEqual([expect.stringMatching(/^Read only/), expect.stringMatching(/^Full control/), "Your own rules…", "Set as default for new teams"]);
  fireEvent.click(screen.getByText("Your own rules…"));
  expect(own).toHaveBeenCalledOnce();
});

test("without a branch: the plain menu, which says why there is one level", () => {
  open({ role: "reviewer", value: "read-only", noBranch: true });
  expect(names()).toEqual(["Read only"]);
  expect(row(/^Read only$/)).toBeChecked();
  expect(screen.getByText("reviewer").closest(".ui-menu-heading")).toHaveTextContent("What reviewer may do");
  screen.getByText("It has no branch, so its edits couldn’t be reviewed or merged. Add a builder to make changes.");
  expect(screen.queryByText("Go online")).toBeNull();
  expect(screen.queryByText("Your own rules…")).toBeNull();
});

test("several agents, and New team’s own name for the button", () => {
  open({ role: "builder-4 to builder-8", field: { name: "Permissions for builder", className: "wide" } });
  expect(screen.getByRole("button", { name: "Permissions for builder: Safe" }).closest(".ui-dropdown")).toHaveClass("wide");
  expect([...document.querySelectorAll(".rich-columns code")].map((c) => c.textContent)).toEqual(["builder-4", "builder-8"]);
  expect(LEVEL_NAME["read-only"]).toBe("Read only");
});
