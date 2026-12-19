import { act, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
import { assignMusicians, guessSeat, useBand } from "./band";


test("the rule matches the brain's (musicians.rs)", () => {
  const b = "builder";
  const kinds = ["planner", b, b, b, b, b, b, b, "reviewer", "tester", null, null];
  expect(assignMusicians(kinds.map((kind) => ({ kind }))).map((s) => s.musician)).toEqual(["piano", "violin", "cello", "bass",
    "harp", "horn", "tuba", "violin", "reviewer", "timpani", "flute", "clarinet"]);
  expect(assignMusicians(kinds.map((kind) => ({ kind }))).map((s) => s.palette)).toEqual([0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
  expect(assignMusicians([{ kind: "builder", musician: "trumpet" }, { kind: "builder", musician: "kazoo" }]).map((s) => s.musician))
    .toEqual(["trumpet", "cello"]);
});

test("a found agent's instrument is guessed from its name", () => {
  expect(guessSeat("builder-2")).toEqual({ musician: "cello", palette: 0 });
  expect(guessSeat("builder-4")).toEqual({ musician: "harp", palette: 0 });
  expect(guessSeat("builder-6")).toEqual({ musician: "tuba", palette: 0 });
  expect(guessSeat("builder-7")).toEqual({ musician: "violin", palette: 1 });
  expect(guessSeat("tester")).toEqual({ musician: "timpani", palette: 0 });
  expect(guessSeat("docs-writer").musician).toBe("flute");
});

function Face({ team, role }: { team: string; role: string }) {
  const band = useBand(team);
  return <span data-testid={role}>{(band[role] ?? guessSeat(role)).musician}</span>;
}

test("a saved instrument wins over the guess", async () => {
  b.teamBand.mockResolvedValue({ "builder-2": { musician: "trumpet", palette: 0 } });
  render(<Face team="band-shop" role="builder-2" />);
  await act(async () => {});
  expect(screen.getByTestId("builder-2").textContent).toBe("trumpet");
});

test("many faces of one team ask the brain once", async () => {
  b.teamBand.mockClear();
  b.teamBand.mockResolvedValue({});
  render(<>{["a", "b", "c", "d"].map((r) => <Face key={r} team="one-question" role={r} />)}</>);
  await act(async () => {});
  expect(b.teamBand).toHaveBeenCalledTimes(1);
});
