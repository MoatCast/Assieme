import { useEffect, useRef, type ButtonHTMLAttributes } from "react";
import { withCode } from "./Status";
import "./ui.css";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement>;

/** Paper Key. One primary (ivory) key per place; brown beside it. md 36 px, sm 28, xs 24. Hover, pressed, focused and disabled come from CSS. */
export function Key({ kind = "secondary", size = "md", className = "", type = "button", ...rest }:
  ButtonProps & { kind?: "primary" | "secondary"; size?: "md" | "sm" | "xs" }) {
  return <button type={type} className={`ui-key ui-key-${kind} ui-key-${size} ${className}`.trim()} {...rest} />;
}

/** Underlined text that acts: Write a reply, Undo, Show details. md beside keys (36 px hit area), sm inside rows and
 *  notes (28). `align` lines its words, not its hit area, up with the edge on that side. */
export function TextAction({ size = "md", align, className = "", type = "button", ...rest }: ButtonProps & { size?: "md" | "sm"; align?: "start" | "end" }) {
  return <button type={type} className={`ui-text-action${size === "sm" ? " sm" : ""}${align ? ` align-${align}` : ""} ${className}`.trim()} {...rest} />;
}

/** Typing in these keeps its digits; the terminal's own input is a textarea too. A radio is an input, but takes no text. */
const typing = (t: EventTarget | null) => t instanceof HTMLElement && (t.isContentEditable || t.matches('input:not([type="radio"]), textarea, select'));

/** What a set of answers replies to. Only an agent's ordinary `question` takes number keys: a permission or sandbox
 *  request and Assieme's own cards never answer to a digit. */
export type Ask = "question" | "permission" | "sandbox" | "assieme";

/** Answers to an agent's question, Assieme's own card, or a permission or sandbox request ("Allow once", "Don't allow",
 *  as the screen passes them). Every answer is a brown key with equal weight unless `recommended` names one, which turns
 *  ivory (the agent's own recommendation, or the next step Assieme recommends). For a `question` each key shows its
 *  number and pressing 1, 2… answers at once, unless the person is typing somewhere; `keys={false}` (and no
 *  numbers) when another question on screen owns the digits; `faded` dims the numbers while typing goes to the terminal,
 *  which then gets the digits. */
export function AnswerKeys({ answers, onAnswer, disabled = false, keys = true, ask = "question", recommended, faded }: {
  answers: string[];
  onAnswer: (index: number) => void;
  disabled?: boolean;
  keys?: boolean;
  ask?: Ask;
  /** The index of the recommended answer. */
  recommended?: number;
  faded?: boolean;
}) {
  const own = useRef<HTMLSpanElement>(null);
  const numbered = keys && ask === "question";
  useEffect(() => {
    if (!numbered || disabled) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.repeat || e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
      // A sheet, panel or menu open over the question owns the keyboard.
      const over = e.target instanceof Element && e.target.closest('[role="dialog"], [role="menu"]');
      if (over && !over.contains(own.current)) return;
      // Settings covers the page behind it, which is inert.
      if (own.current?.closest("[inert]")) return;
      // A modal open elsewhere owns the digits even while focus sits on the page behind it.
      const modal = [...document.querySelectorAll('[aria-modal="true"]')].some((m) => !m.contains(own.current));
      if (modal) return;
      const i = Number(e.key) - 1;
      if (Number.isInteger(i) && i >= 0 && i < Math.min(answers.length, 9)) {
        e.preventDefault();
        onAnswer(i);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [answers.length, onAnswer, disabled, numbered]);
  return (
    <span ref={own} className={`ui-answers-keys${faded ? " faded" : ""}`}>
      {answers.map((a, i) => (
        <Key key={i} kind={i === recommended ? "primary" : "secondary"} className="ui-key-answer" disabled={disabled} onClick={() => onAnswer(i)}
          aria-keyshortcuts={numbered && i < 9 ? String(i + 1) : undefined}>
          {numbered && <span className="ui-key-number" aria-hidden="true">{i + 1}</span>}{withCode(a)}
        </Key>
      ))}
    </span>
  );
}
