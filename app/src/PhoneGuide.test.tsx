import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import type { AssistantApp } from "./bridge";
import PhoneGuide from "./PhoneGuide";
import { flush } from "./test/helpers";

beforeEach(() => { vi.resetAllMocks(); b.getSettings.mockResolvedValue({ keep_awake: false }); });

const apps = (code: boolean, codex: boolean): AssistantApp[] => [
  { app: "claude-code", label: "Claude Code", kind: "plugin", available: true, installed: code },
  { app: "claude-app", label: "The Claude app", kind: "connector", available: true, installed: true },
  { app: "codex", label: "Codex in the ChatGPT app", kind: "plugin", available: true, installed: codex },
];

test("the phone guide shows its steps and the Remote Control command", async () => {
  render(<PhoneGuide apps={apps(true, true)} onClose={() => {}} />);
  await flush();
  const d = screen.getByRole("dialog", { name: "Use your session from your phone" });
  expect(d).toBeTruthy();
  screen.getByText("Carry on in the Claude Code or Codex session you designed your team in. Assieme is already there, so from your phone you can do what you do here. Steering is free. Spending, merging and permanent changes ask you first.");
  screen.getByText("/remote-control");
  screen.getByText((_, el) => el?.tagName === "SPAN" && el.textContent === "In your session on this Mac, type /remote-control");
  screen.getByText("On your phone, open the Claude app, signed in to the same account, and go to Code");
  screen.getByText("Open the session and ask, for example: “What needs me?”");
  screen.getByText("In the ChatGPT app on this Mac, turn on remote control for Codex");
  screen.getByText("On your phone, open the ChatGPT app and pick this Mac in Codex");
  screen.getByText("Open your task and ask, for example: “What needs me?”");
  screen.getByText("Your phone reaches this Mac only while it’s awake and online");
  screen.getByText("If it sleeps or loses the internet, your phone loses the session until the Mac is back. Your agents keep their progress.");
  screen.getByText("Plugins and connectors are in Settings › General › Your assistants.");
  screen.getByText("plugin installed");
  screen.getByText("plugin installed, experimental");
});

test("an app without the plugin says so", async () => {
  render(<PhoneGuide apps={apps(false, false)} onClose={() => {}} />);
  await flush();
  screen.getByText("not installed");
  screen.getByText("not installed, experimental");
});

test("Done and Escape close it", () => {
  const onClose = vi.fn();
  render(<PhoneGuide apps={apps(true, true)} onClose={onClose} />);
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(onClose).toHaveBeenCalledTimes(2);
});

test("Keep this Mac awake sits in the warning card and saves through keepAwake", async () => {
  b.keepAwake.mockResolvedValue({ keep_awake: true });
  render(<PhoneGuide apps={apps(true, true)} onClose={() => {}} />);
  await flush();
  const toggle = screen.getByRole("switch", { name: "Keep this Mac awake while agents run" });
  expect(toggle.getAttribute("aria-checked")).toBe("false");
  fireEvent.click(toggle);
  await flush();
  expect(b.keepAwake).toHaveBeenCalledWith(true);
  expect(screen.getByRole("switch", { name: "Keep this Mac awake while agents run" }).getAttribute("aria-checked")).toBe("true");
});

test("a string rejection from Tauri shows as text, and a failed read says so", async () => {
  b.getSettings.mockRejectedValue("The service is not running.");
  render(<PhoneGuide apps={apps(true, true)} onClose={() => {}} />);
  await flush();
  screen.getByText("The service is not running.");
});
