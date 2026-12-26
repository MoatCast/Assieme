import { render, screen, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import SetupPage from "./SetupPage";
import { Key } from "./ui";
import newTeamCss from "./NewTeam.css?raw";
import setupCss from "./Setup.css?raw";

test("the bar shows Back, the position label and Cancel; a page without a position shows none", () => {
  const onBack = vi.fn(), onCancel = vi.fn();
  const { rerender } = render(<SetupPage step="mac" position="2 of 4 · This Mac" onBack={onBack} onCancel={onCancel}>body</SetupPage>);
  expect(screen.getByText("2 of 4 · This Mac")).toHaveClass("setup-position");
  fireEvent.click(screen.getByRole("button", { name: "‹ Back" }));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(onBack).toHaveBeenCalled();
  expect(onCancel).toHaveBeenCalled();
  rerender(<SetupPage step="mac">body</SetupPage>);
  expect(document.querySelector(".setup-position")).toBeNull();
});

test("a drawn stage is placed as it is and a stage description goes through the slot", () => {
  const { rerender } = render(<SetupPage step="mac" stage={<i data-testid="drawn" />}>body</SetupPage>);
  expect(screen.getByTestId("drawn")).toBeInTheDocument();
  expect(document.querySelector("[data-slot='setup-stage']")).toBeNull();
  rerender(<SetupPage step="mac" stage={{ step: "ready", tools: {} }}>body</SetupPage>);
  expect(document.querySelector("[data-slot='setup-stage']")).not.toBeNull();
});

test("the stage's slot fills the page behind its parts, whichever stylesheet loads last", () => {
  for (const css of [setupCss + newTeamCss, newTeamCss + setupCss]) {
    const style = document.createElement("style");
    style.textContent = css;
    document.head.append(style);
    const { unmount } = render(<SetupPage step="mac" stage={{ step: "ready", tools: {} }}>body</SetupPage>);
    expect(getComputedStyle(document.querySelector("[data-slot='setup-stage']")!).position).toBe("absolute");
    unmount();
    style.remove();
  }
});

test("a page can name its two exits", () => {
  render(<SetupPage step="mac" onBack={() => {}} backLabel="‹ Back to team" onCancel={() => {}} cancelLabel="Discard rule changes">body</SetupPage>);
  screen.getByRole("button", { name: "‹ Back to team" });
  screen.getByRole("button", { name: "Discard rule changes" });
});

const cmdReturn = (on: Element, more = {}) => fireEvent.keyDown(on, { key: "Enter", metaKey: true, ...more });

test("⌘Return presses the footer's ivory key from anywhere, also from a field that uses Return itself", () => {
  const go = vi.fn(), row = vi.fn(), own = vi.fn();
  const page = (off = false) => <SetupPage step="mac" footer={<Key kind="primary" disabled={off} onClick={go}>Start</Key>}>
    <input aria-label="words" onKeyDown={(e) => e.key === "Enter" && own()} /><Key kind="primary" onClick={row}>Sign in</Key></SetupPage>;
  const { rerender } = render(page());
  cmdReturn(screen.getByLabelText("words"));
  cmdReturn(document.body);
  expect(go).toHaveBeenCalledTimes(2);
  cmdReturn(document.body, { repeat: true }); // a held key must not run through the pages
  rerender(page(true));
  cmdReturn(screen.getByLabelText("words"));
  expect(go).toHaveBeenCalledTimes(2);
  expect(row).not.toHaveBeenCalled(); // the footer's key is off: no other key stands in for it
  expect(own).not.toHaveBeenCalled();
});

test("⌘Return without an ivory key in the footer presses the page's own", () => {
  const go = vi.fn(), note = vi.fn();
  render(<SetupPage step="mac" footer={<Key>Continue</Key>}><Key kind="primary" onClick={go}>Continue</Key><Key kind="primary" onClick={note}>Try again</Key></SetupPage>);
  cmdReturn(document.body);
  expect(go).toHaveBeenCalledTimes(1);
  expect(note).not.toHaveBeenCalled(); // a note under it holds a key of its own
});

test("⌘Return is left alone while a menu or a sheet is open, and on a page under another or hidden", () => {
  const go = vi.fn(), top = vi.fn();
  const under = <SetupPage step="mac" footer={<Key kind="primary" onClick={go}>Under</Key>}>body</SetupPage>;
  const { rerender } = render(<>{under}<div role="menu" /></>);
  cmdReturn(document.body);
  rerender(<>{under}<div role="dialog" aria-modal="true" /></>);
  cmdReturn(document.body);
  rerender(<div hidden>{under}</div>);
  cmdReturn(document.body);
  rerender(<div inert>{under}</div>);
  cmdReturn(document.body);
  rerender(<>{under}<SetupPage step="mac" footer={<Key kind="primary" onClick={top}>Top</Key>}>body</SetupPage></>);
  cmdReturn(document.body);
  expect(go).not.toHaveBeenCalled();
  expect(top).toHaveBeenCalledTimes(1);
});
