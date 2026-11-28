import { useEffect, useRef, type ButtonHTMLAttributes } from "react";
import "./ui.css";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement>;

/** A key from Paper "key states (A)". One primary (ivory) key per place; pressed, focused and disabled come from CSS.
 *  `outline`: no fill, a control-edge ring (Paper Setup flow "Other teams"). */
export function Key({ kind = "secondary", size = "md", className = "", type = "button", ...rest }:
  ButtonProps & { kind?: "primary" | "secondary" | "outline"; size?: "md" | "sm" }) {
  return <button type={type} className={`ui-key ui-key-${kind}${size === "sm" ? " ui-key-sm" : ""} ${className}`.trim()} {...rest} />;
}

/** Underlined text that acts: Write a reply, Undo, Show details. */
export function TextAction({ className = "", type = "button", ...rest }: ButtonProps) {
  return <button type={type} className={`ui-text-action ${className}`.trim()} {...rest} />;
}

/** Typing in these keeps its digits; the terminal's own input is a textarea too. */
const typing = (t: EventTarget | null) => t instanceof HTMLElement && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName));

/** Numbered answers to an agent's question: 1 is the ivory key, the rest brown. Pressing 1, 2… answers at once, unless
 *  the person is typing somewhere. `keys={false}` when another question on screen owns the digits. */
export function AnswerKeys({ answers, onAnswer, disabled = false, keys = true }:
  { answers: string[]; onAnswer: (index: number) => void; disabled?: boolean; keys?: boolean }) {
  const own = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!keys || disabled) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.repeat || e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
      // A sheet, panel or menu open over the question owns the keyboard.
      const over = e.target instanceof Element && e.target.closest('[role="dialog"], [role="menu"]');
      if (over && !over.contains(own.current)) return;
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
  }, [answers.length, onAnswer, disabled, keys]);
  return (
    <span ref={own} className="ui-answers-keys">
      {answers.map((a, i) => (
        <Key key={i} kind={i === 0 ? "primary" : "secondary"} className="ui-key-answer" disabled={disabled} onClick={() => onAnswer(i)}
          aria-keyshortcuts={i < 9 ? String(i + 1) : undefined}>
          <span className="ui-key-number" aria-hidden="true">{i + 1}</span>{a}
        </Key>
      ))}
    </span>
  );
}
