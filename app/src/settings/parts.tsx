import type { HTMLAttributes, ReactNode } from "react";
import { IconButton } from "../ui";

/** The pieces every Settings page is built from (Paper page "Settings"): its head, a section, a card and a row. */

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
export function Group({ children, tone }: { children: ReactNode; tone?: "needs" }) {
  return <div className={tone ? `set-group ${tone}` : "set-group"}>{children}</div>;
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
