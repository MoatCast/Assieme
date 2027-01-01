import { useState } from "react";

/** A form's edits over its saved values: only fields that differ are kept, so a later answer of the service updates the
 *  untouched ones. An edit that equals what is saved is over. */
export default function useChanges<T extends object>(saved: T): {
  value: T; changes: Partial<T>; set: (part: Partial<T>) => void; changed: boolean; reset: () => void;
} {
  const [edits, setEdits] = useState<Partial<T>>({});
  const open = (Object.keys(edits) as (keyof T)[]).filter((k) => JSON.stringify(edits[k]) !== JSON.stringify(saved[k]));
  const changes = Object.fromEntries(open.map((k) => [k, edits[k]])) as Partial<T>;
  if (open.length < Object.keys(edits).length) setEdits(changes);
  return { value: { ...saved, ...changes }, changes, set: (part) => setEdits((e) => ({ ...e, ...part })), changed: open.length > 0, reset: () => setEdits({}) };
}
