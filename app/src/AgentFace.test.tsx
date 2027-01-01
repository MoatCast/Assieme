import { render } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";
import AgentFace from "./AgentFace";
import { INSTRUMENTS } from "./instruments";
import { MUSICIANS_KEY } from "./musicianMode";

beforeEach(() => localStorage.clear());

const face = (instrument: Parameters<typeof AgentFace>[0]["instrument"]) => render(<AgentFace instrument={instrument} />).container.firstElementChild as HTMLElement;

test("shows the head of each musician, and is silent: the name stands beside it", () => {
  const violin = face("violin");
  expect(violin.style.backgroundPosition).toBe("-18px -12px");
  expect(violin.style.backgroundImage).toContain("violin/resting");
  expect(violin).toHaveAttribute("aria-hidden", "true");
  for (const i of INSTRUMENTS) {
    const el = face(i);
    expect(el.style.backgroundPosition, i).toMatch(/^-\d+px -\d+px$/);
    expect(el.style.backgroundImage, i).toMatch(/resting/);
  }
});

test("Assieme's own lines have its A, also with Musicians off", () => {
  localStorage.setItem(MUSICIANS_KEY, "off");
  const el = face("assieme");
  expect(el).toHaveAttribute("aria-hidden", "true");
  expect(el.querySelector(".ui-badge")).toHaveTextContent("A");
});

test("with Musicians off the face is an empty place of the same size, so names stay in line", () => {
  localStorage.setItem(MUSICIANS_KEY, "off");
  const el = face("violin");
  expect(el).toHaveClass("ui-face", "off");
  expect(el.style.backgroundImage).toBe("");
});
