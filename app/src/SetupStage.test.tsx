import { act, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setMusicianMode } from "./musicianMode";
import SetupStage from "./SetupStage";
import { frameMs, framesOf, sceneFromSlot, stageFor, UNCOVER_BEAT, walkIn, walkMs, type SetupScene } from "./setupScene";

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
  afterEach(() => { setMusicianMode("animated"); vi.restoreAllMocks(); vi.useRealTimers(); });

  it("has every frame it names, and at most one moving layer per moment", () => {
    for (const s of scenes) {
      const { layers } = stageFor(s);
      for (const l of layers) expect(l.frames.length, `${s.at} ${l.key}`).toBeGreaterThan(0);
      expect(layers.filter((l) => l.play && l.kind !== "pose").length, s.at).toBeLessThanOrEqual(1);
    }
    expect(framesOf("stagehand/throw-switches")).toHaveLength(16);
  });

  it("Start plays the whole downbeat, arms out, and holds its last frame", () => {
    const beat = stageFor(scenes[13]).layers.find((l) => l.key === "conductor");
    expect(beat?.frames).toEqual(framesOf("conductor/downbeat"));
    expect(beat?.frames.slice(-1)[0]).toBe("conductor/downbeat-7");
  });

  it("cancelled closes the whole case and holds it shut, unlike installing", () => {
    const close = stageFor({ at: "ready", tools: [{ kind: "codex", state: "cancelled" }] }).layers.find((l) => l.key === "codex");
    expect(close?.frames).toEqual(framesOf("codex/close-case"));
    expect(close?.frames.slice(-1)[0]).toBe("codex/close-case-8");
  });

  it("signing in plays the tune loop, not the single tune pose", () => {
    const tune = stageFor(scenes[3]).layers.find((l) => l.key === "claude");
    expect(tune?.frames).toEqual(Array.from({ length: 8 }, (_, i) => `claude-code/tune-${i}`));
    expect(framesOf("codex/stand-case")).toEqual(["codex/stand-case"]);
  });

  it("the stagehand presses the switches with the whole motion, a frame every 300 ms like the band", () => {
    const hand = stageFor(scenes[0]).layers.find((l) => l.key === "stagehand");
    expect(hand?.frames).toEqual(framesOf("stagehand/throw-switches"));
    expect(frameMs(hand!)).toBe(300);
  });

  it("no setup motion is faster than the team stage: loops 300 ms a frame, two-frame idles 900 ms, gestures and walk-ins 150 ms", () => {
    for (const s of scenes) {
      for (const l of stageFor(s, { arriving: ["claude"] }).layers) {
        if (l.kind === "pose" || l.frames.length < 2) continue;
        expect(frameMs(l), `${s.at} ${l.key}`).toBeGreaterThanOrEqual(150);
        if (l.kind === "loop" && !l.arrive) expect(frameMs(l), `${s.at} ${l.key}`).toBeGreaterThanOrEqual(300);
      }
    }
  });

  it("shows a blocked seat as an empty chair with its case, never the musician", () => {
    const { layers } = stageFor(scenes[9]);
    expect(layers.some((l) => l.frames[0] === "props/chair")).toBe(true);
    expect(layers.some((l) => l.frames[0] === "props/case-small")).toBe(true);
    expect(layers.some((l) => l.frames[0] === "band/reviewer")).toBe(false);
  });

  it("turns pages in a slow loop while Help me choose works, as the spec says (5e)", () => {
    const page = stageFor(scenes[10]).layers.find((l) => l.frames[0] === "conductor/turn-page-0");
    expect(page?.kind).toBe("loop");
    expect(page?.frames).toEqual(framesOf("conductor/turn-page"));
    expect(frameMs(page!)).toBe(300);
  });

  it("walks every arriving tool in, even while another tool installs", () => {
    const scene: SetupScene = { at: "ready", tools: [{ kind: "codex", state: "installing" }, { kind: "claude", state: "ready" }, { kind: "gemini", state: "ready" }] };
    const walks = stageFor(scene, { arriving: ["claude", "gemini"] }).layers.filter((l) => l.frames[0]?.includes("/walk-"));
    expect(walks).toHaveLength(2);
    expect(walks.every((l) => l.play && l.arrive! > 0 && l.flip)).toBe(true);  // from the right wing, facing the way they walk
    expect(stageFor(scene, { arriving: ["claude", "gemini"] }).layers.find((l) => l.frames[0]?.includes("/open-case-"))?.play).toBe(true);
  });

  it("a player who has walked in stands facing that way for a beat, then turns to the podium", () => {
    vi.useFakeTimers();
    const scene = (state: "installing" | "ready"): SetupScene => ({ at: "ready", tools: [{ kind: "claude", state }] });
    const { container, rerender } = render(<SetupStage scene={scene("installing")} />);
    rerender(<SetupStage scene={scene("ready")} />);
    const player = () => {
      const img = [...container.querySelectorAll<HTMLImageElement>(".setup-figure")].find((i) => i.getAttribute("src")?.includes("claude-code"))!;
      return `${/walk/.test(img.getAttribute("src")!) ? "walks" : "stands"} ${img.style.transform ? "left" : "right"}`;
    };
    expect(player()).toBe("walks left");
    act(() => { vi.advanceTimersByTime(walkMs(walkIn(0, 1)) - 10); });
    expect(player()).toBe("walks left");
    act(() => { vi.advanceTimersByTime(20); });
    expect(player()).toBe("stands left");
    act(() => { vi.advanceTimersByTime(300); });
    expect(player()).toBe("stands right");
  });

  it("whoever walks in faces the way it walks, and covers a stride a step so the feet don't slide", () => {
    const walking = [
      ...stageFor({ at: "ready", tools: [{ kind: "claude", state: "ready" }] }, { arriving: ["claude"] }).layers,
      ...stageFor(scenes[4]).layers, ...stageFor(scenes[5]).layers,
    ].filter((l) => l.arrive);
    expect(walking.map((l) => l.key)).toEqual(["claude", "claude", "stagehand"]);
    for (const l of walking) {
      expect(!!l.flip, l.key).toBe(l.arrive! > 0);  // the art faces right
      if (l.kind === "once") expect(walkMs(l.arrive!), l.key).toBe((l.frames.length - 1) * frameMs(l));  // stops on the last frame
    }
    const carry = walking[2].frames;
    expect(carry.slice(0, -1)).not.toContain("stagehand/carry-chairs-0");  // feet together only once he stops
    expect(carry[carry.length - 1]).toBe("stagehand/carry-chairs-0");
  });

  it("8a: the podium stays covered until the stagehand takes the sheet, then shows plain while he holds it", () => {
    const podium = (uncovered: boolean) => stageFor(scenes[11], { uncovered }).layers.find((l) => l.key.startsWith("podium"))?.frames[0];
    expect(podium(false)).toBe("props/podium-covered");
    expect(podium(true)).toBe("props/podium");
    const hand = stageFor(scenes[11]).layers.find((l) => l.key === "stagehand")!;
    expect(hand.frames.indexOf("stagehand/pull-sheet-0")).toBe(UNCOVER_BEAT);  // the sheet leaves the podium on this frame
    expect(hand.frames[hand.frames.length - 1]).toBe("stagehand/uncover-6");  // and he rests with it gathered, not in mid-swing
  });

  it("a fourth agent makes everyone smaller, so the lights dip; a third only blinks its own seat", () => {
    const scene = (n: number): SetupScene => ({ at: "team", seats: ["a", "b", "c", "d"].slice(0, n).map((role) => ({ role, instrument: "violin" })) });
    const { container, rerender } = render(<SetupStage scene={scene(2)} />);
    const art = () => container.querySelector(".setup-stage-art");
    const first = art();
    rerender(<SetupStage scene={scene(3)} />);
    expect(art()).toBe(first);  // the same stage: no new dip
    expect(container.querySelectorAll(".blink")).toHaveLength(1);
    rerender(<SetupStage scene={scene(4)} />);
    expect(art()).not.toBe(first);
    expect(art()?.classList.contains("dip")).toBe(true);
  });

  it("draws floor marks under the players' shoes", () => {
    const { container } = render(<SetupStage scene={{ at: "ready", tools: [{ kind: "claude", state: "ready" }] }} />);
    const [mark, player] = [...container.querySelectorAll<HTMLImageElement>(".setup-figure")]
      .filter((i) => /mark|stand-case/.test(i.getAttribute("src") ?? ""));
    expect(/mark/.test(mark.getAttribute("src")!) && Number(mark.style.zIndex) < Number(player.style.zIndex)).toBe(true);
  });

  it("rests while the window is behind others, and plays in front", () => {
    vi.useFakeTimers();
    const tune = (front: boolean) => {
      vi.spyOn(document, "hasFocus").mockReturnValue(front);
      const { container, unmount } = render(<SetupStage scene={{ at: "ready", tools: [{ kind: "codex", state: "signing-in" }] }} />);
      const src = () => [...container.querySelectorAll("img")].map((i) => i.getAttribute("src")).find((u) => u?.includes("tune"));
      const before = src();
      act(() => { vi.advanceTimersByTime(700); });
      const after = src();
      unmount();
      return before !== after;
    };
    expect(tune(false)).toBe(false);
    expect(tune(true)).toBe(true);
  });

  it("is not drawn with Musicians off", () => {
    setMusicianMode("off");
    const { container } = render(<SetupStage scene={{ at: "task" }} />);
    expect(container.innerHTML).toBe("");
  });

  it("takes S3's StageSlot props: a missing tool is not on stage, a sign-in waits on Ready check and tunes while installing", () => {
    const tools = { claude: "signed_in", codex: "signin", gemini: "missing" } as const;
    expect(sceneFromSlot({ step: "ready", git: true, tools })).toEqual({ at: "ready", tools: [
      { kind: "claude", state: "ready" }, { kind: "codex", state: "waiting" }] });
    expect(sceneFromSlot({ step: "install", git: true, tools: { codex: "signin" } })).toEqual({ at: "ready", tools: [{ kind: "codex", state: "signing-in" }] });
    expect(sceneFromSlot({ step: "welcome", git: false, tools: {} })).toBeNull();
    expect(sceneFromSlot({ step: "service", service: "move", git: false, tools: {} })).toEqual({ at: "service", state: "move" });
    const { container } = render(<SetupStage step="service" git={false} tools={{}} />);
    expect(container.querySelector(".setup-stage")).not.toBeNull();
  });
});
