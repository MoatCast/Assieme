import type { AgentLines, Lines } from "./bridge";
import { andList } from "./format";

/** The names of a team put in the place of the words that stand for them, as the service does when an agent starts. */
export const fill = (text: string, words: AgentLines["words"]) => words.reduce((t, [word, is]) => t.split(word).join(is), text);
/** The other way round, for the person's own text: it then fits another team too. Only names (in backticks) go back; the longest
 *  first, since "ask `planner`" holds "`planner`". */
export const unfill = (text: string, words: AgentLines["words"]) => words.filter(([, is]) => is.includes("`"))
  .sort((a, b) => b[1].length - a[1].length).reduce((t, [word, is]) => t.split(is).join(word), text);

/** The person's lines as they are saved; null when they change none. */
export function ownLines(l: Lines | null | undefined): Lines | null {
  const changed = l?.changed ?? {}, added = (l?.added ?? []).filter((t) => t.trim());
  return Object.keys(changed).length || added.length ? { changed, added } : null;
}
const key = (l: Lines | null | undefined) => {
  const own = ownLines(l);
  return JSON.stringify(own && [Object.entries(own.changed!).sort(([a], [b]) => (a < b ? -1 : 1)), own.added]);
};
export const sameLines = (a: Lines | null | undefined, b: Lines | null | undefined) => key(a) === key(b);

/** Assieme's line `id` with the person's text; "" deletes it, and Assieme's exact words put it back. */
export function setLine(l: Lines, id: string, text: string, of: AgentLines): Lines {
  const { [id]: _was, ...changed } = l.changed ?? {};
  const same = text === of.lines.find((x) => x.id === id)?.text;
  return { changed: same ? changed : { ...changed, [id]: unfill(text, of.words) }, added: l.added ?? [] };
}

/** After an edit: without added lines that were left empty, and lines that only differ from Assieme's by the spaces around them. */
export const tidy = (l: Lines, of: AgentLines | undefined): Lines => ({
  changed: Object.fromEntries(Object.entries(l.changed ?? {}).filter(([id, t]) => fill(t, of?.words ?? []).trim() !== of?.lines.find((x) => x.id === id)?.text)),
  added: (l.added ?? []).map((t) => t.trim()).filter(Boolean),
});

const counts = (l: Lines | null | undefined) => {
  const own = ownLines(l), texts = Object.values(own?.changed ?? {});
  const changed = texts.filter((t) => t.trim()).length;
  return ([[changed, "changed"], [own?.added?.length ?? 0, "added"], [texts.length - changed, "deleted"]] as const).filter(([n]) => n > 0);
};
/** "1 line changed and 2 added by you"; empty when the lines are all Assieme's. */
export function yours(l: Lines | null | undefined): string {
  const parts = counts(l).map(([n, what], i) => `${n}${i ? "" : n === 1 ? " line" : " lines"} ${what}`);
  return parts.length ? `${andList(parts)} by you` : "";
}
/** "How it works: 5 lines from Assieme, 1 added by you." `of`: the lines this agent gets at its level. */
export function linesLine(of: AgentLines, l: Lines | null | undefined): string {
  const changed = Object.fromEntries(Object.entries(l?.changed ?? {}).filter(([id]) => of.lines.some((x) => x.id === id)));
  const n = of.lines.length - Object.keys(changed).length;
  const mine = counts({ changed, added: l?.added }).map(([k, what]) => `${k} ${what}`);
  return `How it works: ${n} ${n === 1 ? "line" : "lines"} from Assieme${mine.length ? `, ${andList(mine)} by you` : ""}.`;
}
