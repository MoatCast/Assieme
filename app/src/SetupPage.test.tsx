import { render, screen, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import SetupPage from "./SetupPage";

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
