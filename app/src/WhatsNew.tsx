import { useEffect, useState, type ReactNode } from "react";
import { Key, Sheet, StatusMark, Tooltip } from "./ui";
import { onOpenWhatsNew, onWhatsNew, releaseNotes, updateRestart, useUpdateState, type Release, type UpdateState } from "./updates";
import picture from "./assets/sheets/whats-new.png";
import "./WhatsNew.css";

type Block = { heading?: string; sub?: string; text?: string };

/** A release's Markdown as the sheet draws it: a heading is a bold line, a line all in bold a
 *  sub-heading, anything else a paragraph; list items are paragraphs. How to download the .dmg is left out: Assieme is here. */
export function notesBlocks(body: string): Block[] {
  const blocks: Block[] = [];
  let para: string[] = [];
  const flush = () => {
    const text = para.join(" ");
    if (text && !/^Download \S+\.dmg\b/.test(text)) blocks.push({ text });
    para = [];
  };
  for (const raw of body.split("\n")) {
    const sub = /^\*\*([^*]+)\*\*$/.exec(raw.trim());
    const line = raw.trim().replace(/\*\*|`/g, "");
    const heading = /^#{1,6}\s+(.*)$/.exec(line);
    if (heading || sub) {
      flush();
      blocks.push(heading ? { heading: heading[1] } : { sub: sub![1] });
    } else if (/^[-*]\s+/.test(line)) {
      flush();
      blocks.push({ text: line.replace(/^[-*]\s+/, "") });
    } else if (line) para.push(line);
    else flush();
  }
  flush();
  return blocks;
}

export type ChangeIcon = "message" | "flag" | "search" | "folder" | "change";
export type ReleaseParts = {
  features: { title: string; text: string; picture: string | null }[]; // 0 to 2
  small: { icon: ChangeIcon; text: string; more: string }[];
  rest: ReturnType<typeof notesBlocks>;
};

/** Lucide: message-square, flag, search, folder and, for any other change, sparkle. */
const ICONS: Record<ChangeIcon, string> = {
  message: "M22 17a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 21.286V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2z",
  flag: "M4 22V4a1 1 0 0 1 .4-.8A6 6 0 0 1 8 2c3 0 5 2 7.333 2q2 0 3.067-.8A1 1 0 0 1 20 4v10a1 1 0 0 1-.4.8A6 6 0 0 1 16 16c-3 0-5-2-8-2a6 6 0 0 0-4 1.528",
  search: "M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM21 21l-4.34-4.34",
  folder: "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z",
  change: "M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z",
};

const PICTURES = "https://raw.githubusercontent.com/MoatCast/assieme/";
/** The notes come from GitHub, so only a picture from Assieme's own repository is loaded, `..` resolved first. */
const ownPicture = (url: string) => {
  try {
    const { href } = new URL(url);
    return href.startsWith(PICTURES) ? href : null;
  } catch {
    return null;
  }
};
const plain = (s: string) => s.replace(/\*\*|`/g, "");
const IMAGE = /^!\[([^\]]*)\]\((\S+)\)$/;

/** One release's notes in the sheet's parts. A release marks them with HTML comments, which GitHub does not show, so
 *  one text serves both places:
 *
 *      ## Teams come back <!-- feature -->
 *      ![](https://raw.githubusercontent.com/MoatCast/assieme/main/art/releases/0.10.0/teams-come-back.png)
 *      After a restart, one click continues each conversation.
 *
 *      - <!-- icon: message --> Messages wait while you type. An agent’s prompt keeps your unsent text.
 *
 *  Up to two features: the heading, its picture (496 × 256 PNG, in git under `art/releases/<version>/`) and the first
 *  paragraph. A smaller change is one list item with an icon (message, flag, search, folder, change): its first sentence
 *  is the line, the rest its hover text. Everything else is `rest`, drawn as `notesBlocks` reads it. */
export function releaseParts(body: string): ReleaseParts {
  const features: ReleaseParts["features"] = [];
  const small: ReleaseParts["small"] = [];
  const rest: string[] = [];
  const lines = body.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].trim();
    const item = /^[-*]\s+<!--\s*icon:\s*([\w-]+)\s*-->\s*(.*)$/.exec(line);
    const feature = features.length < 2 && /^#{1,6}\s+(.*?)\s*<!--\s*feature\s*-->$/.exec(line);
    if (item) {
      let text = item[2];
      while (/^\s+[^\s*-]/.test(lines[i + 1] ?? "")) text += ` ${lines[++i].trim()}`;
      const [, first, more = ""] = /^(.*?[.!?])\s+(.*)$/.exec(plain(text)) ?? [, plain(text)];
      small.push({ icon: item[1] in ICONS ? (item[1] as ChangeIcon) : "change", text: first!.replace(/\.$/, ""), more });
    } else if (feature) {
      let shown: string | null = null;
      const text: string[] = [];
      for (; i + 1 < lines.length; i++) {
        const next = lines[i + 1].trim();
        const image = IMAGE.exec(next);
        if (image) shown = ownPicture(image[2]);
        else if (/^(#|[-*]\s|\*\*[^*]+\*\*$)/.test(next) || (!next && text.length)) break;
        else if (next) text.push(next);
      }
      features.push({ title: plain(feature[1]), text: plain(text.join(" ")), picture: shown });
    } else rest.push(line.replace(IMAGE, "$1").replace(/\s*<!--.*?-->/g, ""));
  }
  return { features, small, rest: notesBlocks(rest.join("\n")) };
}

/** "13 December", from GitHub's "2026-12-13". */
const day = (iso: string) => new Date(`${iso.slice(0, 10)}T12:00:00`).toLocaleDateString("en-GB", { day: "numeric", month: "long" });
const parts = (v: string) => v.split(".").map((n) => parseInt(n, 10) || 0);
/** Negative when `a` is the older version. */
const compare = (a: string, b: string) => {
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
  return 0;
};

/** When the update came down: "today", "yesterday" or a date. */
function downloaded(at: string | null | undefined, now = new Date()) {
  if (!at) return "Downloaded";
  const d = new Date(at);
  const days = Math.round((new Date(now.toDateString()).getTime() - new Date(d.toDateString()).getTime()) / 86_400_000);
  return `Downloaded ${days <= 0 ? "today" : days === 1 ? "yesterday" : day(d.toISOString())}`;
}

const Chevron = () => (
  <svg className="chevron" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M9 18l6-6-6-6" />
  </svg>
);

/** A row that opens what is under it. */
function Fold({ label, className = "", children }: { label: ReactNode; className?: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <div className={`wn-fold ${className}`}>
      <button type="button" aria-expanded={open} onClick={() => setOpen((o) => !o)}>{label}</button>
      {open && <div className="wn-open">{children}</div>}
    </div>
  );
}

/** Paper FeatureCard: its picture over the words; without one, or when it doesn't load, the words alone. */
function Feature({ title, text, picture }: ReleaseParts["features"][number]) {
  const [broken, setBroken] = useState(false);
  const shown = picture && !broken;
  return (
    <div className={`wn-feature${shown ? "" : " words"}`}>
      {shown && <img src={picture} alt="" onError={() => setBroken(true)} />}
      <div><h4>{title}</h4><p>{text}</p></div>
    </div>
  );
}

const Blocks = ({ blocks }: { blocks: ReleaseParts["rest"] }) => (
  <div className="wn-notes">
    {blocks.map((b, i) => (b.heading ? <h4 key={i}>{b.heading}</h4> : b.sub ? <h5 key={i}>{b.sub}</h5> : <p key={i}>{b.text}</p>))}
  </div>
);

/** One version's changes, drawn the same way for each: features, smaller changes, then the rest of its notes, folded
 *  when the parts above already tell what is new. */
function Parts({ version, body }: { version: string; body: string }) {
  const { features, small, rest } = releaseParts(body);
  const marked = features.length > 0 || small.length > 0;
  return (
    <>
      {features.length > 0 && <div className="wn-features">{features.map((f, i) => <Feature key={i} {...f} />)}</div>}
      {small.length > 0 && (
        <ul className="wn-small">
          {small.map((c, i) => (
            <li key={i}>
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={ICONS[c.icon]} /></svg>
              {c.more ? <Tooltip text={c.more}><span tabIndex={0}>{c.text}</span></Tooltip> : <span>{c.text}</span>}
            </li>
          ))}
        </ul>
      )}
      {rest.length > 0 && (marked ? <Fold label={<>All changes in {version}<Chevron /></>}><Blocks blocks={rest} /></Fold> : <Blocks blocks={rest} />)}
    </>
  );
}

/** Paper "What's new: change log, update ready": the downloaded version with its key, then the version you have and the
 *  older ones folded. With nothing downloaded, the version you have leads. */
export function WhatsNew({ state, onClose }: { state: UpdateState | null; onClose: () => void }) {
  const [releases, setReleases] = useState<Release[] | "failed" | null>(null);
  useEffect(() => {
    let live = true;
    releaseNotes().then((r) => live && setReleases(r.releases), () => live && setReleases("failed"));
    return () => { live = false; };
  }, []);
  const list = Array.isArray(releases) ? releases : [];
  const installed = list.find((r) => r.installed);
  const older = state ? list.filter((r) => compare(r.version, state.current) < 0) : [];
  const ready = state?.state === "ready" && state.version ? { ...state, version: state.version } : null;
  // "idle" hasn't looked yet: the list of releases has to show that none is newer
  const current = !ready && !!state && (state.state === "latest"
    || (state.state === "idle" && Array.isArray(releases) && !list.some((r) => compare(r.version, state.current) > 0)));
  const shown = ready?.version ?? state?.current;
  return (
    <Sheet name="What’s new in Assieme" title={shown ? `What’s new in ${shown}` : "What’s new in Assieme"} size="md" onClose={onClose}
      picture={{ src: picture, height: 232 }}
      subtitle={ready && `${downloaded(ready.downloaded_at)}. Your agents keep running.`}
      titleEnd={ready ? <Key kind="primary" onClick={() => void updateRestart().catch(() => {}) /* the update state brings the reason */}>Restart to update</Key>
        : current ? <span className="wn-current"><StatusMark state="done" /> Up to date</span> : undefined}>
      <div className="whats-new">
        {ready?.error && <p role="alert">{ready.error}</p>}
        {ready?.notes && <Parts version={ready.version} body={ready.notes} />}
        {!ready && installed && <Parts version={installed.version} body={installed.notes} />}
        {releases === "failed" && <p>Couldn’t reach GitHub</p>}
        <div className="wn-earlier">
          {ready && (
            <section className="wn-installed">
              <header><h3>{ready.current}</h3><span className="grow">The version you have</span>{installed && <span>{day(installed.date)}</span>}</header>
              {installed && <Parts version={installed.version} body={installed.notes} />}
            </section>
          )}
          {older.length > 0 && (
            <Fold className="wn-older" label={<>{older.length === 1 ? "1 older version" : `${older.length} older versions`}<Chevron /></>}>
              {older.map((r) => (
                <Fold key={r.version} className="wn-version" label={<><span className="version">{r.version}</span><span className="when">{day(r.date)}{r.version === "0.1.0" && ", first release"}</span></>}>
                  <Parts version={r.version} body={r.notes} />
                </Fold>
              ))}
            </Fold>
          )}
        </div>
      </div>
    </Sheet>
  );
}

/** Opens the change log when the menu asks (Assieme menu, Help) or a notice does. One of these in each team window. */
export function WhatsNewHost() {
  const [open, setOpen] = useState(false);
  const state = useUpdateState();
  useEffect(() => {
    const show = () => setOpen(true);
    const menu = onWhatsNew(show);
    const off = onOpenWhatsNew(show);
    return () => {
      off();
      void menu.then((f) => f());
    };
  }, []);
  return open ? <WhatsNew state={state} onClose={() => setOpen(false)} /> : null;
}
