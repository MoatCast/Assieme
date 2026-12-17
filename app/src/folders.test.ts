import { describe, expect, it } from "vitest";
import type { FolderEntry } from "./bridge";
import { arrange, deleteFolder, dropAt, foldersOn, moveTo, nameError, newFolder, renameFolder, step, toggleFolder, trimName, type TeamRow } from "./folders";

const t = (name: string, needs = 0): TeamRow => ({ name, agents: 2, needs, found: false });
const checkout = t("checkout-service", 1), docs = t("docs-site"), notes = t("notes"), ml = t("ml-pipeline");
const all = ["checkout-service", "docs-site", "notes"];
const northwind = (open = true, teams = ["checkout-service", "docs-site"]): FolderEntry => ({ folder: "Northwind", open, teams });
const shape = (rows: ReturnType<typeof arrange>) =>
  rows.map((r) => (r.kind === "folder" ? `${r.open ? "v" : ">"} ${r.name} ${r.teams.length}/${r.needs}` : `${r.inFolder ? "  " : ""}${r.team.name}`));

describe("arrange", () => {
  it("with no folders gives the teams as they are", () => {
    expect(shape(arrange([checkout, docs, notes], []))).toEqual(["checkout-service", "docs-site", "notes"]);
  });
  it("shows an open folder's teams under it, in saved order", () => {
    expect(shape(arrange([checkout, docs, notes], [northwind(), { team: "notes" }])))
      .toEqual(["v Northwind 2/1", "  checkout-service", "  docs-site", "notes"]);
  });
  it("a closed folder shows its count and needs and hides its teams", () => {
    const rows = arrange([checkout, t("docs-site", 2), notes], [{ team: "notes" }, northwind(false)]);
    expect(shape(rows)).toEqual(["notes", "> Northwind 2/3"]);
  });
  it("a closed folder counts only the needs its team rows show: not a team with no agents", () => {
    const outside: TeamRow = { name: "notes", agents: 0, needs: 1, found: true };
    expect(shape(arrange([checkout, outside], [{ folder: "Northwind", open: false, teams: ["checkout-service", "notes"] }])))
      .toEqual(["> Northwind 2/1"]);
  });
  it("skips names it does not know", () => {
    expect(shape(arrange([docs, notes], [{ team: "gone" }, northwind(true, ["gone", "docs-site"]), { team: "notes" }])))
      .toEqual(["v Northwind 1/0", "  docs-site", "notes"]);
  });
  it("a folder whose teams are all absent is hidden, not deleted", () => {
    const saved = [northwind(), { team: "notes" }];
    expect(shape(arrange([notes], saved))).toEqual(["notes"]);
    expect(saved).toEqual([northwind(), { team: "notes" }]);
  });
  it("new teams come last", () => {
    expect(shape(arrange([ml, notes, docs], [{ team: "docs-site" }]))).toEqual(["docs-site", "ml-pipeline", "notes"]);
  });
});

it("foldersOn lists only folders with a team on this machine", () => {
  const saved = [northwind(), { folder: "GPU", open: true, teams: ["ml-pipeline"] }];
  expect(foldersOn([ml], saved)).toEqual(["GPU"]);
  expect(foldersOn([checkout, notes], saved)).toEqual(["Northwind"]);
});

describe("moving teams", () => {
  it("moveTo puts a team at a folder's end and writes out teams not yet saved", () => {
    expect(moveTo([northwind()], all, "notes", "Northwind"))
      .toEqual([northwind(true, ["checkout-service", "docs-site", "notes"])]);
  });
  it("moveTo out of a folder puts the team right after it", () => {
    expect(moveTo([northwind(), { team: "notes" }], all, "checkout-service", null))
      .toEqual([northwind(true, ["docs-site"]), { team: "checkout-service" }, { team: "notes" }]);
  });
  it("removing the last team removes the folder", () => {
    expect(moveTo([{ team: "notes" }, { folder: "Solo", open: false, teams: ["docs-site"] }], ["notes", "docs-site"], "docs-site", null))
      .toEqual([{ team: "notes" }, { team: "docs-site" }]);
  });
  it("newFolder puts the folder where the team was", () => {
    expect(newFolder([{ team: "checkout-service" }, { team: "docs-site" }, { team: "notes" }], all, "docs-site", "Side projects"))
      .toEqual([{ team: "checkout-service" }, { folder: "Side projects", open: true, teams: ["docs-site"] }, { team: "notes" }]);
  });
  it("renameFolder and toggleFolder change only that folder", () => {
    const saved = [northwind(), { team: "notes" }];
    expect(renameFolder(saved, "Northwind", "Clients")).toEqual([{ folder: "Clients", open: true, teams: ["checkout-service", "docs-site"] }, { team: "notes" }]);
    expect(toggleFolder(saved, "Northwind")).toEqual([northwind(false), { team: "notes" }]);
  });
  it("deleteFolder puts its teams back where the folder was", () => {
    expect(deleteFolder([{ team: "notes" }, northwind()], "Northwind"))
      .toEqual([{ team: "notes" }, { team: "checkout-service" }, { team: "docs-site" }]);
  });
  it("saves keep teams that are not shown", () => {
    const saved = [northwind(true, ["gone", "docs-site"])];
    expect(toggleFolder(saved, "Northwind")).toEqual([northwind(false, ["gone", "docs-site"])]);
    expect(moveTo(saved, ["docs-site", "notes"], "notes", "Northwind")).toEqual([northwind(true, ["gone", "docs-site", "notes"])]);
    expect(moveTo(saved, ["docs-site"], "docs-site", null)).toEqual([northwind(true, ["gone"]), { team: "docs-site" }]);
  });
});

describe("dropAt", () => {
  const saved: FolderEntry[] = [northwind(), { team: "notes" }, { team: "ml-pipeline" }];
  const every = [...all, "ml-pipeline"];
  it("into a folder", () => {
    expect(dropAt(saved, every, { team: "notes" }, { before: null, into: "Northwind" }))
      .toEqual([northwind(true, ["checkout-service", "docs-site", "notes"]), { team: "ml-pipeline" }]);
  });
  it("before a team inside a folder moves it into that folder", () => {
    expect(dropAt(saved, every, { team: "notes" }, { before: { team: "docs-site" } }))
      .toEqual([northwind(true, ["checkout-service", "notes", "docs-site"]), { team: "ml-pipeline" }]);
  });
  it("before a folder or at the end", () => {
    expect(dropAt(saved, every, { team: "ml-pipeline" }, { before: { folder: "Northwind" } }))
      .toEqual([{ team: "ml-pipeline" }, northwind(), { team: "notes" }]);
    expect(dropAt(saved, every, { folder: "Northwind" }, { before: null }))
      .toEqual([{ team: "notes" }, { team: "ml-pipeline" }, northwind()]);
  });
  it("a folder dropped onto a folder only reorders", () => {
    const two = [{ team: "notes" }, { folder: "A", open: true, teams: ["docs-site"] }, { folder: "B", open: true, teams: ["checkout-service"] }];
    expect(dropAt(two, all, { folder: "B" }, { before: null, into: "A" }))
      .toEqual([{ team: "notes" }, { folder: "B", open: true, teams: ["checkout-service"] }, { folder: "A", open: true, teams: ["docs-site"] }]);
  });
  it("on its own place changes nothing", () => {
    expect(dropAt(saved, every, { team: "notes" }, { before: { team: "ml-pipeline" } })).toEqual(saved);
    expect(dropAt(saved, every, { team: "notes" }, { before: { team: "notes" } })).toEqual(saved);
    expect(dropAt(saved, every, { team: "docs-site" }, { before: null, into: "Northwind" })).toEqual(saved);
  });
  it("a move that changes nothing gives back the saved list, without the teams not saved yet", () => {
    const one = [northwind()];
    expect(dropAt(one, all, { team: "docs-site" }, { before: null, into: "Northwind" })).toBe(one);
    expect(dropAt(one, all, { team: "notes" }, { before: null })).toBe(one);
    expect(moveTo(one, all, "checkout-service", "Northwind")).toBe(one);
    expect(moveTo(one, all, "notes", null)).toBe(one);
  });
  it("dragging a folder's only team out of it removes the folder", () => {
    expect(dropAt([{ folder: "Solo", open: true, teams: ["notes"] }, { team: "docs-site" }], ["notes", "docs-site"], { team: "notes" }, { before: null }))
      .toEqual([{ team: "docs-site" }, { team: "notes" }]);
  });
});

describe("nameError", () => {
  const saved = [northwind(), { team: "notes" }];
  it("asks for a name", () => {
    expect(nameError(saved, "")).toBe("Enter a folder name.");
    expect(nameError(saved, "   ")).toBe("Enter a folder name.");
  });
  it("refuses more than 40 characters, counting an emoji as one", () => {
    expect(nameError(saved, "a".repeat(41))).toBe("Use 40 characters or fewer.");
    expect(nameError(saved, "a".repeat(39) + "📁")).toBeNull();
  });
  it("refuses a name already used, ignoring case and spaces around it", () => {
    expect(nameError(saved, "  northwind ")).toBe("A folder with this name already exists.");
    expect(nameError(saved, "NORTHWIND", "Northwind")).toBeNull();
    expect(nameError(saved, "  Side projects  ")).toBeNull();
  });
  it("trims the same spaces as the brain, U+0085 included", () => {
    expect(nameError(saved, "\u0085")).toBe("Enter a folder name.");
    expect(trimName("\u0085 Side　")).toBe("Side");
  });
});

it("a folder dropped in front of its own team stays put, and in front of another folder's team goes before that folder", () => {
  const saved: FolderEntry[] = [{ team: "notes" }, northwind()];
  expect(dropAt(saved, all, { folder: "Northwind" }, { before: { team: "docs-site" } })).toEqual(saved);
  const two: FolderEntry[] = [{ folder: "A", open: true, teams: ["notes"] }, northwind()];
  expect(dropAt(two, all, { folder: "Northwind" }, { before: { team: "notes" } })).toEqual([northwind(), { folder: "A", open: true, teams: ["notes"] }]);
});

describe("step (Alt+arrow keys)", () => {
  // Northwind (open: checkout-service, docs-site), notes, Side (closed: ml-pipeline)
  const saved: FolderEntry[] = [northwind(), { team: "notes" }, { folder: "Side", open: false, teams: ["ml-pipeline"] }];
  const every = [...all, "ml-pipeline"];
  const rows = arrange([checkout, docs, notes, ml], saved);
  const go = (key: { team: string } | { folder: string }, dir: -1 | 1) => step(saved, every, rows, key, dir);
  it("does nothing past the ends", () => {
    expect(go({ folder: "Northwind" }, -1)).toBeNull();
    expect(go({ folder: "Side" }, 1)).toBeNull();
  });
  it("moves a team within its folder", () => {
    expect(go({ team: "docs-site" }, -1)?.[0]).toEqual(northwind(true, ["docs-site", "checkout-service"]));
    expect(go({ team: "checkout-service" }, 1)?.[0]).toEqual(northwind(true, ["docs-site", "checkout-service"]));
  });
  it("takes the first or last team out of its folder", () => {
    expect(go({ team: "checkout-service" }, -1)?.slice(0, 2)).toEqual([{ team: "checkout-service" }, northwind(true, ["docs-site"])]);
    expect(go({ team: "docs-site" }, 1)?.slice(0, 3)).toEqual([northwind(true, ["checkout-service"]), { team: "docs-site" }, { team: "notes" }]);
  });
  it("puts a loose team into the open folder above it, and past a closed one", () => {
    expect(go({ team: "notes" }, -1)?.[0]).toEqual(northwind(true, ["checkout-service", "docs-site", "notes"]));
    expect(go({ team: "notes" }, 1)).toEqual([northwind(), { folder: "Side", open: false, teams: ["ml-pipeline"] }, { team: "notes" }]);
  });
  it("moves a folder past the next item, with its teams", () => {
    expect(go({ folder: "Northwind" }, 1)).toEqual([{ team: "notes" }, northwind(), { folder: "Side", open: false, teams: ["ml-pipeline"] }]);
    expect(go({ folder: "Side" }, -1)).toEqual([northwind(), { folder: "Side", open: false, teams: ["ml-pipeline"] }, { team: "notes" }]);
  });
});
