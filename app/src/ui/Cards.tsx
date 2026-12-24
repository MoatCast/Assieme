import type { ReactNode } from "react";
import { StatusMark, coded } from "./Status";
import "./ui.css";

export type CardTone = "needs" | "note" | "assieme" | "neutral";

/** Paper QuestionCard: a question or a message with what the person can do about it. `label` says whose it is (in the
 *  tone's colour, with a square; `neutral` has none), `badge` stands before it and `end` at the end of its row.
 *  `children` is the detail between the question and `actions`; `more` stands under the actions. `compact` is the menu
 *  bar's size. */
export function QuestionCard({ tone, size = "md", label, badge, end, question, children, actions, more, testId }: {
  tone: CardTone; size?: "md" | "compact"; label: ReactNode; badge?: ReactNode; end?: ReactNode; question?: ReactNode;
  children?: ReactNode; actions?: ReactNode; more?: ReactNode; testId?: string;
}) {
  return (
    <div className={`ui-card ${tone}${size === "compact" ? " compact" : ""}`} data-card data-testid={testId}>
      {label && (
        <div className="ui-card-head">
          <div className="ui-card-label">
            {tone !== "neutral" && <span className="square" aria-hidden="true" />}
            {badge && <span className="badge">{badge}</span>}
            <span className="label">{coded(label)}</span>
          </div>
          {end}
        </div>
      )}
      {question && <div className="ui-card-question">{coded(question)}</div>}
      {children}
      {actions && <div className="ui-card-actions">{actions}</div>}
      {more}
    </div>
  );
}

const SAID = { note: "Note", needs: "Needs you", done: "Done" } as const;

/** Paper InlineNote: a note inside a page or a sheet, about what stands around it. Without `title`, the text takes the
 *  tone's colour. `mark` draws its StatusMark; left out, none. `beside` puts the actions at the end of the text's row. */
export function InlineNote({ tone, title, text, mark, actions, beside }: {
  tone: "note" | "needs" | "neutral"; title?: ReactNode; text?: ReactNode; mark?: "note" | "needs" | "done";
  actions?: ReactNode; beside?: boolean;
}) {
  const row = actions && <div className="actions">{actions}</div>;
  return (
    <div className={`ui-note ${tone}${beside ? " beside" : ""}`}>
      {mark && <StatusMark state={mark} label={SAID[mark]} inLine />}
      <div className="text">
        {title && <div className="title">{coded(title)}</div>}
        {text && <div className={title ? "body" : "body alone"}>{coded(text)}</div>}
        {!beside && row}
      </div>
      {beside && row}
    </div>
  );
}
