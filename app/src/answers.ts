// What the person answered, kept by the window: Team overview's card, the agent's own panel and the palette all know it.
import type { HeldAnswer, Pane } from "./bridge";

export type Answer = {
  role: string;
  /** null: a key that sends the agent no words ("Wait until midnight"). */
  label: string | null;
  held: HeldAnswer | null;
  /** When it was given, in ms. */
  nonce: number;
  /** What was answered (`asked`). */
  key?: string;
};

/** One asking of a question: the same words asked again are another, answers that join it later are not; a pause that
 *  takes its place is another too. */
export const asked = ({ key, fix }: Pane) => [key ?? fix?.id, fix?.budget, fix?.pause?.at].join("|");

/** How long after its hold an answer may take to reach the agent; then the question that still stands counts again, as a
 *  service that restarted meanwhile has lost the answer without saying so. */
const LOST_MS = 30_000;

/** Whether this answer is on its way to what the agent asks now. */
export const isAnswered = (a: Answer | null | undefined, p: Pane) => !!a && !!p.fix && a.key === asked(p) && !p.fix.failed
  && (!!p.waiting || Date.now() < (a.held?.until ?? a.nonce) + LOST_MS);
