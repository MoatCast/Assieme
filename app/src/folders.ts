// The This Mac menu's folders (Paper "Projects in folders: the This Mac menu (16 Dec)"): laying out one machine's rows
// from the saved `folders` setting, and the changes a person makes to it. Plain functions over arrays.
import type { FolderEntry } from "./bridge";

export type TeamRow = { name: string; agents: number; needs: number; found: boolean; review?: number };
export type Row =
  | { kind: "team"; team: TeamRow; inFolder: string | null }
  | { kind: "folder"; name: string; open: boolean; teams: TeamRow[]; needs: number };
/** A team or a folder, as dragged or dropped in front of. */
export type Ref = { team: string } | { folder: string };
type Folder = Extract<FolderEntry, { folder: string }>;

const isFolder = (e: FolderEntry): e is Folder => "folder" in e;
const teamsOf = (e: FolderEntry) => (isFolder(e) ? e.teams : [e.team]);
const loose = (team: TeamRow): Row => ({ kind: "team", team, inFolder: null });

/** One machine's rows in saved order. Saved names it doesn't know are skipped (stopped, hidden or not in yet); a folder
 *  shows only with at least one of these teams, and its teams follow it only when it is open. Unsaved teams come last. */
export function arrange(teams: TeamRow[], saved: FolderEntry[]): Row[] {
  const known = new Map(teams.map((t) => [t.name, t]));
  const placed = new Set<string>();
  const take = (names: string[]) => names.flatMap((n) => {
    const t = known.get(n);
    if (!t || placed.has(n)) return [];
    placed.add(n);
    return [t];
  });
  const rows = saved.flatMap((e): Row[] => {
    const mine = take(teamsOf(e));
    if (!isFolder(e)) return mine.map(loose);
    if (!mine.length) return [];
    const folder: Row = { kind: "folder", name: e.folder, open: e.open, teams: mine, needs: mine.reduce((n, t) => n + (t.agents ? t.needs : 0), 0) }; // as the team rows show it
    return [folder, ...(e.open ? mine.map((team): Row => ({ kind: "team", team, inFolder: e.folder })) : [])];
  });
  return [...rows, ...teams.filter((t) => !placed.has(t.name)).map(loose)];
}

/** The folders holding at least one of these teams: one machine's "Move to folder" list. */
export const foldersOn = (teams: TeamRow[], saved: FolderEntry[]) =>
  saved.filter(isFolder).filter((f) => f.teams.some((n) => teams.some((t) => t.name === n))).map((f) => f.folder);

/** A copy of `saved` with every team of `all` not in it written out at the end, where `arrange` shows it. */
function full(saved: FolderEntry[], all: string[]): FolderEntry[] {
  const have = new Set(saved.flatMap(teamsOf));
  return [...saved.map((e) => (isFolder(e) ? { ...e, teams: [...e.teams] } : { ...e })), ...all.filter((n) => !have.has(n)).map((team) => ({ team }))];
}

/** `next`, or `saved` itself when the change leaves the layout as it was: no teams written out for nothing. */
const kept = (saved: FolderEntry[], all: string[], next: FolderEntry[]) =>
  JSON.stringify(tidy(next)) === JSON.stringify(full(saved, all)) ? saved : tidy(next);

/** Where a team is: its entry's index and, inside a folder, that folder. */
function find(list: FolderEntry[], team: string): { i: number; folder: Folder | null } | null {
  const i = list.findIndex((e) => teamsOf(e).includes(team));
  if (i < 0) return null;
  const e = list[i];
  return { i, folder: isFolder(e) ? e : null };
}

// A moved item leaves this mark in its old place until the move is done, so indexes found before stay right.
const GONE = "\0";
function mark(list: FolderEntry[], team: string) {
  const at = find(list, team)!;
  if (at.folder) at.folder.teams = at.folder.teams.map((n) => (n === team ? GONE : n));
  else list[at.i] = { team: GONE };
}
/** Removes the marks, and the folders left holding no team at all. */
const tidy = (list: FolderEntry[]): FolderEntry[] =>
  list.flatMap((e): FolderEntry[] => {
    if (!isFolder(e)) return e.team === GONE ? [] : [e];
    const teams = e.teams.filter((n) => n !== GONE);
    return teams.length ? [{ ...e, teams }] : [];
  });

/** Moves a team into a folder (at its end) or out to the top level (right after the folder it left). */
export function moveTo(saved: FolderEntry[], all: string[], team: string, folder: string | null): FolderEntry[] {
  const list = full(saved, all);
  const at = find(list, team);
  if (!at || (at.folder?.folder ?? null) === folder) return saved;
  const into = list.find((e): e is Folder => isFolder(e) && e.folder === folder);
  if (folder !== null && !into) return saved;
  mark(list, team);
  if (into) into.teams.push(team);
  else list.splice(at.i + 1, 0, { team });
  return kept(saved, all, list);
}

/** An open folder named `name` where the team was, with the team in it. */
export function newFolder(saved: FolderEntry[], all: string[], team: string, name: string): FolderEntry[] {
  const list = full(saved, all);
  const at = find(list, team);
  if (!at) return list;
  mark(list, team);
  list.splice(at.folder ? at.i + 1 : at.i, 0, { folder: name, open: true, teams: [team] });
  return tidy(list);
}

export const renameFolder = (saved: FolderEntry[], from: string, to: string): FolderEntry[] =>
  saved.map((e) => (isFolder(e) && e.folder === from ? { ...e, folder: to } : e));
export const toggleFolder = (saved: FolderEntry[], name: string): FolderEntry[] =>
  saved.map((e) => (isFolder(e) && e.folder === name ? { ...e, open: !e.open } : e));
/** The folder goes; its teams stay where it was, at the top level. */
export const deleteFolder = (saved: FolderEntry[], name: string): FolderEntry[] =>
  saved.flatMap((e) => (isFolder(e) && e.folder === name ? e.teams.map((team) => ({ team })) : [e]));

const same = (a: Ref, b: Ref) => ("team" in a && "team" in b && a.team === b.team) || ("folder" in a && "folder" in b && a.folder === b.folder);

/** Drops a dragged team or folder in front of `before` (`null`: at the end), or a team `into` a folder. Before a team
 *  inside a folder, a team joins that folder and a folder goes in front of that folder. A folder onto a folder only
 *  reorders. */
export function dropAt(saved: FolderEntry[], all: string[], dragged: Ref, target: { before: Ref | null; into?: string }): FolderEntry[] {
  if (target.into !== undefined) {
    if ("team" in dragged) return moveTo(saved, all, dragged.team, target.into);
    target = { before: { folder: target.into } };
  }
  const list = full(saved, all);
  const { before } = target;
  if (before && same(before, dragged)) return saved;
  const folderAt = (name: string) => list.findIndex((e) => isFolder(e) && e.folder === name);
  let item: FolderEntry;
  if ("team" in dragged) {
    if (!find(list, dragged.team)) return saved;
    mark(list, dragged.team);
    item = { team: dragged.team };
  } else {
    const i = folderAt(dragged.folder);
    if (i < 0 || (before && "team" in before && teamsOf(list[i]).includes(before.team))) return saved; // in front of its own team
    item = list[i];
    list[i] = { team: GONE };
  }
  let i = list.length;
  if (before && "folder" in before) i = folderAt(before.folder);
  else if (before) {
    const at = find(list, before.team);
    if (at?.folder && "team" in item) {
      at.folder.teams.splice(at.folder.teams.indexOf(before.team), 0, item.team);
      return kept(saved, all, list);
    }
    i = at ? at.i : -1;
  }
  list.splice(i < 0 ? list.length : i, 0, item);
  return kept(saved, all, list);
}

/** A name without the spaces around it, as the brain's `str::trim` sees them: JavaScript's `trim` keeps U+0085. */
export const trimName = (name: string) => name.replace(/^[\s\u0085]+|[\s\u0085]+$/g, "");

/** Why a folder name can't be used, or null. `except`: the folder being renamed. Callers save `trimName(name)`. */
export function nameError(saved: FolderEntry[], name: string, except?: string): string | null {
  const n = trimName(name);
  if (!n) return "Enter a folder name.";
  if ([...n].length > 40) return "Use 40 characters or fewer.";
  const taken = saved.some((e) => isFolder(e) && e.folder !== except && e.folder.toLowerCase() === n.toLowerCase());
  return taken ? "A folder with this name already exists." : null;
}

const refOf = (r: Row): Ref => (r.kind === "folder" ? { folder: r.name } : { team: r.team.name });
const inOf = (r?: Row) => (r?.kind === "team" ? r.inFolder : null);

/** Alt+ArrowUp (-1) or Alt+ArrowDown (1) on `key`, one of one machine's `rows` (from `arrange`): the list with it moved
 *  one place, or null at the ends. A team steps into and out of folders on the way; a folder moves with its teams. */
export function step(saved: FolderEntry[], all: string[], rows: Row[], key: Ref, dir: -1 | 1): FolderEntry[] | null {
  const i = rows.findIndex((r) => same(refOf(r), key));
  const me = rows[i];
  if (!me) return null;
  if (me.kind === "folder") {
    if (dir < 0) {
      const p = rows[i - 1];
      return p ? dropAt(saved, all, key, { before: inOf(p) ? { folder: inOf(p)! } : refOf(p) }) : null;
    }
    let j = i + 1;
    while (inOf(rows[j]) === me.name) j++;
    return rows[j] ? dropAt(saved, all, refOf(rows[j]), { before: key }) : null;
  }
  const mine = me.inFolder, name = me.team.name;
  if (dir < 0) {
    const p = rows[i - 1];
    if (!p) return null;
    if (p.kind === "folder") return dropAt(saved, all, key, { before: refOf(p) }); // out above its folder, or above a closed one
    if (inOf(p) && inOf(p) !== mine) return moveTo(saved, all, name, inOf(p)); // into the open folder above, at its end
    return dropAt(saved, all, key, { before: refOf(p) });
  }
  const n = rows[i + 1];
  if (mine && inOf(n) !== mine) return moveTo(saved, all, name, null); // out below its folder
  if (!n) return null;
  if (n.kind === "folder" && n.open) return dropAt(saved, all, key, { before: refOf(rows[i + 2]) }); // into it, first
  return dropAt(saved, all, refOf(n), { before: key });
}
