import { render, screen, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import SetupPage from "./SetupPage";
import newTeamCss from "./NewTeam.css?raw";
import setupCss from "./Setup.css?raw";

test("the bar shows Back, the position label and Cancel; a page without a position shows none", () => {
  const onBack = vi.fn(), onCancel = vi.fn();
  const { rerender } = render(<SetupPage position="2 of 3 · This Mac" onBack={onBack} onCancel={onCancel}>body</SetupPage>);
  expect(screen.getByText("2 of 3 · This Mac")).toHaveClass("setup-position");
  fireEvent.click(screen.getByRole("button", { name: "‹ Back" }));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(onBack).toHaveBeenCalled();
  expect(onCancel).toHaveBeenCalled();
  rerender(<SetupPage>body</SetupPage>);
  expect(document.querySelector(".setup-position")).toBeNull();
});

test("a drawn stage is placed as it is and a stage description goes through the slot", () => {
  const { rerender } = render(<SetupPage stage={<i data-testid="drawn" />}>body</SetupPage>);
  expect(screen.getByTestId("drawn")).toBeInTheDocument();
  expect(document.querySelector("[data-slot='setup-stage']")).toBeNull();
  rerender(<SetupPage stage={{ step: "ready", git: true, tools: {} }}>body</SetupPage>);
  expect(document.querySelector("[data-slot='setup-stage']")).not.toBeNull();
});

test("the stage's slot fills the page behind its parts, whichever stylesheet loads last", () => {
  for (const css of [setupCss + newTeamCss, newTeamCss + setupCss]) {
    const style = document.createElement("style");
    style.textContent = css;
    document.head.append(style);
    const { unmount } = render(<SetupPage stage={{ step: "ready", git: true, tools: {} }}>body</SetupPage>);
    expect(getComputedStyle(document.querySelector("[data-slot='setup-stage']")!).position).toBe("absolute");
    unmount();
    style.remove();
  }
});
