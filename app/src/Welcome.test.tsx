import { act, render } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import Welcome from "./Welcome";

afterEach(() => { vi.restoreAllMocks(); });

const picture = (c: HTMLElement) => (c.querySelector(".welcome-demo") as HTMLElement).style.backgroundImage;

test("the Welcome picture rests on its still while the window is behind others", () => {
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  const { container } = render(<Welcome onContinue={() => {}} privacy="Privacy" />);
  expect(picture(container)).toContain(".gif");
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  act(() => { window.dispatchEvent(new Event("blur")); });
  expect(picture(container)).toContain(".png");
});
