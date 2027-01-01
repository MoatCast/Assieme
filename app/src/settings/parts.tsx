import { useState, type HTMLAttributes, type KeyboardEvent, type ReactNode } from "react";
import { errorText } from "../format";
import { IconButton, Key, Sheet } from "../ui";

/** The pieces every Settings page is built from (Paper page "Settings"): its head, a section, a card and a row. */

/** Arrow keys in a radiogroup of pictures or cards, whose buttons carry `data-value`: they move and choose. */
export const radioArrows = <T extends string>(values: T[], on: T, choose: (v: T) => void) => (e: KeyboardEvent<HTMLElement>) => {
  const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
  if (!step) return;
  e.preventDefault();
  const next = values[(values.indexOf(on) + step + values.length) % values.length];
  choose(next);
  e.currentTarget.querySelector<HTMLElement>(`[data-value="${next}"]`)?.focus();
};

/** The question mark after a title: a longer explanation, one paragraph for each line. */
const Help = ({ name, help }: { name: string; help?: string[] }) => (help ? <IconButton icon="help" aria-label={`About ${name}`} tip={help} /> : null);

export function Head({ title, children, help, action, extra }:
  { title: string; children: ReactNode; help?: string[]; action?: ReactNode; extra?: ReactNode }) {
  return (
    <div className="set-head">
      <div className="set-head-text">
        <div className="set-title"><h1>{title}</h1><Help name={title} help={help} /></div>
        <p>{children}</p>
        {extra}
      </div>
      {action}
    </div>
  );
}

/** A heading outside its cards. */
export function Section({ title, sub, help, children, ...rest }:
  { title: string; sub?: ReactNode; help?: string[]; children: ReactNode } & Omit<HTMLAttributes<HTMLElement>, "title">) {
  return (
    <section className="set-section" aria-label={title} {...rest}>
      <div className="set-sub">
        <div className="set-title"><h2>{title}</h2><Help name={title} help={help} /></div>
        {sub && <p>{sub}</p>}
      </div>
      {children}
    </section>
  );
}

/** A raised card of rows. `needs`: it waits for the person. */
export function Group({ children, tone, className }: { children: ReactNode; tone?: "needs"; className?: string }) {
  return <div className={["set-group", tone, className].filter(Boolean).join(" ")}>{children}</div>;
}

/** `icon` is an SVG path on a 24 px grid; `picture` stands in its place. `name` names the question mark when `title` is not text. */
export function Row({ title, sub, icon, picture, help, name, children }:
  { title: ReactNode; sub?: ReactNode; icon?: string; picture?: ReactNode; help?: string[]; name?: string; children?: ReactNode }) {
  return (
    <div className={icon || picture ? "set-row marked" : "set-row"}>
      {picture ?? (icon && (
        <span className="set-icon" aria-hidden="true">
          <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"><path d={icon} /></svg>
        </span>
      ))}
      <div className="set-text">
        <div className="set-title"><b>{title}</b><Help name={name ?? String(title)} help={help} /></div>
        {sub && <div>{sub}</div>}
      </div>
      {children && <div className="set-end">{children}</div>}
    </div>
  );
}

/** Lucide "app-window": an app whose own icon is not on this Mac, and other apps. */
export const WINDOW_ICON = "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM14 4v4M18 4v4M2 8h20";

export const MESSAGE_ICON = "M22 17a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 21.286V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2z";

/** A question before something is removed for good: a plain sheet, and the key that keeps it is the default. */
export function Ask({ title, action, keep, run, onClose, children }:
  { title: string; action: string; keep: string; run: () => Promise<unknown>; onClose: () => void; children: ReactNode }) {
  const [error, setError] = useState("");
  const confirm = async () => {
    try {
      await run();
      onClose();
    } catch (e) {
      setError(errorText(e));
    }
  };
  return (
    <Sheet title={title} size="sm" onClose={onClose}
      actions={<><Key onClick={confirm}>{action}</Key><Key kind="primary" onClick={onClose}>{keep}</Key></>}>
      {children}
      {error && <p className="set-error">{error}</p>}
    </Sheet>
  );
}
