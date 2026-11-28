import { render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { setMusicianMode } from "./musicianMode";
import SetupStage from "./SetupStage";
import { framesOf, seatSpots, stageFor, type SetupScene } from "./setupScene";

const scenes: SetupScene[] = [
  { at: "service", state: "working" }, { at: "service", state: "failed" }, { at: "service", state: "move" },
  { at: "ready", tools: [{ kind: "claude", state: "signing-in" }, { kind: "codex", state: "waiting" }, { kind: "gemini", state: "timed-out" }] },
  { at: "ready", tools: [], offer: { kinds: ["claude", "gemini", "opencode"], highlight: "claude" } },
  { at: "bring", found: ["claude", "codex"] }, { at: "becomes", chairs: 9, waiting: ["codex", "claude"] },
  { at: "task" }, { at: "task", later: true },
  { at: "team", seats: [{ role: "builder", instrument: "violin" }, { role: "reviewer", instrument: "reviewer", blocked: true }] },
  { at: "team", seats: [], reading: true }, { at: "kept", seats: [] }, { at: "discard", seats: [{ role: "a", instrument: "violin" }] },
  { at: "start", seats: [{ role: "builder", instrument: "violin" }] },
];

describe("setup stage", () => {
  afterEach(() => setMusicianMode("animated"));

  it("has every frame it names, and at most one moving layer per moment", () => {
    for (const s of scenes) {
      const { layers } = stageFor(s);
      for (const l of layers) expect(l.frames.length, `${s.at} ${l.key}`).toBeGreaterThan(0);
      expect(layers.filter((l) => l.play && l.kind !== "pose").length, s.at).toBeLessThanOrEqual(1);
    }
    expect(framesOf("stagehand/throw-switches")).toHaveLength(16);
  });

  it("shows a blocked seat as an empty chair with its case, never the musician", () => {
    const { layers } = stageFor(scenes[9]);
    expect(layers.some((l) => l.frames[0] === "props/chair")).toBe(true);
    expect(layers.some((l) => l.frames[0] === "props/case-small")).toBe(true);
    expect(layers.some((l) => l.frames[0] === "band/reviewer")).toBe(false);
  });

  it("keeps twelve seats right of the text column", () => {
    expect(Math.min(...seatSpots(12).map((p) => p.x))).toBeGreaterThanOrEqual(336);
  });

  it("is not drawn with Musicians off", () => {
    setMusicianMode("off");
    const { container } = render(<SetupStage scene={{ at: "task" }} />);
    expect(container.innerHTML).toBe("");
  });
});
