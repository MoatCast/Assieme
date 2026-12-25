import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import { Breadcrumb, IconButton, PanelHeader, Radio } from ".";

test("Breadcrumb: named by where it goes back to, without the ‹", () => {
  const onClick = vi.fn();
  render(<><Breadcrumb label="Changes" onClick={onClick} /><Breadcrumb label="tester" mono onClick={() => {}} /></>);
  const back = screen.getByRole("button", { name: "Changes" });
  expect(back.textContent).toBe("‹Changes");
  fireEvent.click(back);
  expect(onClick).toHaveBeenCalledOnce();
  expect(screen.getByRole("button", { name: "tester" })).toHaveClass("mono");
});

test("PanelHeader: the name is the panel's heading, its line under it, its buttons at the end", () => {
  const { container, rerender } = render(<PanelHeader name="planner" mono line="Claude Code: reads `main`" end={<IconButton icon="more" />} />);
  expect(screen.getByRole("heading", { level: 2, name: "planner" })).toHaveClass("mono");
  expect(container.querySelector("p")!.textContent).toBe("Claude Code: reads main");
  expect(container.firstElementChild!.lastElementChild).toContainElement(screen.getByRole("button", { name: "More" }));
  rerender(<PanelHeader name="Board" />);
  expect(screen.getByRole("heading", { name: "Board" })).not.toHaveClass("mono");
  expect(container.querySelector("p")).toBeNull();
});

test("Radio: native radios with one name, so the platform moves between them; choosing one says so, a disabled one can't be chosen", () => {
  const chosen = vi.fn();
  render(<div role="radiogroup" aria-label="Who reviews">
    {["builder", "reviewer", "tester"].map((r) => (
      <Radio key={r} name="who" checked={r === "builder"} disabled={r === "tester"} onChange={() => chosen(r)}>{r}</Radio>
    ))}
  </div>);
  const radios = screen.getAllByRole("radio") as HTMLInputElement[];
  expect(radios.map((r) => [r.type, r.name, r.checked, r.disabled])).toEqual([
    ["radio", "who", true, false], ["radio", "who", false, false], ["radio", "who", false, true]]);
  fireEvent.click(screen.getByText("reviewer")); // the words choose it too
  screen.getByRole("radio", { name: "tester" }).click(); // as the browser does it: a disabled one takes no click
  expect(chosen.mock.calls).toEqual([["reviewer"]]);
});

test("Radio: without words beside it, its aria-label names it", () => {
  render(<Radio name="row" checked={false} onChange={() => {}} aria-label="Finding 2" />);
  expect(screen.getByRole("radio", { name: "Finding 2" })).toBeTruthy();
});

test("Radio: choosing in one group leaves a group with another name as it was", () => {
  const Group = ({ name }: { name: string }) => {
    const [at, setAt] = useState("a");
    return <div role="radiogroup" aria-label={name}>
      {["a", "b"].map((v) => <Radio key={v} name={name} checked={at === v} onChange={() => setAt(v)}>{`${name} ${v}`}</Radio>)}
    </div>;
  };
  render(<><Group name="who" /><Group name="where" /></>);
  fireEvent.click(screen.getByRole("radio", { name: "where b" }));
  const on = (name: string) => (screen.getByRole("radio", { name }) as HTMLInputElement).checked;
  expect(["who a", "who b", "where a", "where b"].map(on)).toEqual([true, false, false, true]);
});
