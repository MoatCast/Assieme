import { useEffect, useState } from "react";
import { Key, Sheet } from "./ui";
import { onOpenWhatsNew, onWhatsNew, releaseNotes, updateRestart, useUpdateState, type Release, type UpdateState } from "./updates";
import "./WhatsNew.css";

type Block = { heading?: string; text?: string };

/** A release's Markdown as the sheet draws it: a heading is a bold line, anything else a paragraph; list items are paragraphs. */
export function notesBlocks(body: string): Block[] {
  const blocks: Block[] = [];
  let para: string[] = [];
  const flush = () => {
    if (para.length) blocks.push({ text: para.join(" ") });
    para = [];
  };
  for (const raw of body.split("\n")) {
    const line = raw.trim().replace(/\*\*/g, "");
    const heading = /^#{1,6}\s+(.*)$/.exec(line);
    if (heading) {
      flush();
      blocks.push({ heading: heading[1] });
    } else if (/^[-*]\s+/.test(line)) {
      flush();
      blocks.push({ text: line.replace(/^[-*]\s+/, "") });
    } else if (line) para.push(line);
    else flush();
  }
  flush();
  return blocks;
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
function downloaded(at: number | null, now = new Date()) {
  if (!at) return "Downloaded";
  const d = new Date(at);
  const days = Math.round((new Date(now.toDateString()).getTime() - new Date(d.toDateString()).getTime()) / 86_400_000);
  return `Downloaded ${days <= 0 ? "today" : days === 1 ? "yesterday" : day(d.toISOString())}`;
}

const Notes = ({ body }: { body: string }) => (
  <>
    {notesBlocks(body).map((b, i) => (b.heading ? <h4 key={i}>{b.heading}</h4> : <p key={i}>{b.text}</p>))}
  </>
);

/** An older version folded to one row; its notes open on a click. */
function OlderRow({ release }: { release: Release }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="older">
      <button type="button" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        <span className="version">{release.version}</span>
        <span className="when">{day(release.date)}{release.version === "0.1.0" && " · First release"}</span>
        <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
          <path d="M4.5 3l3 3-3 3" fill="none" stroke="var(--color-text-mute)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      {open && <div className="notes"><Notes body={release.body} /></div>}
    </div>
  );
}

/** Paper "What's new: change log sheet, update ready": the downloaded version first with its key, the installed one
 *  open, the older ones folded. */
export function WhatsNew({ state, onClose }: { state: UpdateState | null; onClose: () => void }) {
  const [releases, setReleases] = useState<Release[] | "failed" | null>(null);
  useEffect(() => {
    let live = true;
    releaseNotes().then((r) => live && setReleases(r), () => live && setReleases("failed"));
    return () => { live = false; };
  }, []);
  const list = Array.isArray(releases) ? releases : [];
  const installed = state && list.find((r) => r.version === state.current);
  const older = state ? list.filter((r) => compare(r.version, state.current) < 0) : [];
  return (
    // shortcut: a Close key in the footer until the shared Sheet has its × (Foundation); then `size="lg"` and `close`
    <Sheet title="What’s new in Assieme" width={720} onClose={onClose} actions={<Key onClick={onClose}>Close</Key>}>
      <div className="whats-new">
        {state?.phase === "ready" && state.version && (
          <section>
            <header>
              <h3 className="big">{state.version}</h3>
              <span className="when">{downloaded(state.downloadedAt)}, ready to install</span>
              <Key kind="primary" size="sm" onClick={() => void updateRestart()}>Restart to update</Key>
            </header>
            {state.notes && <Notes body={state.notes} />}
          </section>
        )}
        {state && (
          <section className="installed">
            <header>
              <h3>{state.current}</h3>
              <span className="when">{installed && `${day(installed.date)} · `}Installed</span>
            </header>
            {installed && <Notes body={installed.body} />}
          </section>
        )}
        {releases === "failed" && <p className="when">Couldn’t reach GitHub</p>}
        {older.length > 0 && <div className="olders">{older.map((r) => <OlderRow key={r.version} release={r} />)}</div>}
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
