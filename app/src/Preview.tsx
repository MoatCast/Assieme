import { Fragment, useEffect, useRef, useState } from "react";
import { openLink, previewList, previewStart, previewStop, type Preview } from "./bridge";
import { PLAIN_TEXT, Key, Spinner, TextAction } from "./ui";
import "./Preview.css";

const words = (e: unknown) => (e instanceof Error ? e.message : String(e));
const keyOf = (team: string, role: string) => `${team}/${role}`;
/** "localhost:5174", as Paper shows it. */
export const host = (p: Preview) => (p.url ?? "").replace(/^https?:\/\//, "");

type Asking = { team: string; role: string; project: string; command: string };
type Confirming = Preview & { asked: { command: string | null; install: boolean } };

/** One poller for every screen that shows previews (Review, Terminals and the Board can all be mounted): it runs while
 *  any of them is, and rests while the window is hidden. */
const store = {
  list: [] as Preview[],
  renders: new Set<() => void>(),
  wants: new Map<symbol, number>(), // each screen's poll interval
  opening: new Set<string>(), // started from a screen: opened once, when it runs
  timer: undefined as ReturnType<typeof setTimeout> | undefined,
};
const show = (list: Preview[]) => {
  store.list = list;
  for (const render of store.renders) render();
};
const wake = () => !document.hidden && void poll();

async function poll() {
  clearTimeout(store.timer);
  if (!store.wants.size || document.hidden) return; // visibilitychange wakes it
  try {
    const all = await previewList();
    if (!store.wants.size) return;
    show(all);
    for (const p of all) {
      const k = keyOf(p.team, p.role);
      if (store.opening.has(k) && p.state !== "starting") {
        store.opening.delete(k);
        if (p.state === "running" && p.url) void openLink(p.url);
      }
    }
  } catch {
    // the screen's own poll says when the brain is away
  }
  clearTimeout(store.timer); // a refresh may have polled meanwhile: keep one timer
  if (store.wants.size && !document.hidden)
    store.timer = setTimeout(poll, store.opening.size ? 1000 : Math.min(...store.wants.values()));
}

/** Every agent's preview, with start, stop and the sheets they need. A preview started from a screen opens in the
 *  browser once, when it is running. */
export function usePreviews(pollMs = 3000, onSeeChanges?: (team: string, role: string) => void) {
  const [, render] = useState(0);
  const [asking, setAsking] = useState<Asking | null>(null);
  const [confirming, setConfirming] = useState<Confirming | null>(null);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const me = Symbol("previews");
    const draw = () => render((n) => n + 1);
    store.renders.add(draw);
    store.wants.set(me, pollMs);
    if (store.wants.size === 1) {
      document.addEventListener("visibilitychange", wake);
      void poll();
    } else draw();
    return () => {
      store.renders.delete(draw);
      store.wants.delete(me);
      if (!store.wants.size) {
        clearTimeout(store.timer);
        document.removeEventListener("visibilitychange", wake);
        store.list = [];
        store.opening.clear();
      }
    };
  }, [pollMs]);

  const act = async (fn: () => Promise<void>) => {
    setBusy(true);
    setProblem("");
    try {
      await fn();
    } catch (e) {
      setProblem(words(e));
    } finally {
      setBusy(false);
      void poll();
    }
  };

  const start = (team: string, role: string, command: string | null = null, install = false, confirm: string | null = null) =>
    act(async () => {
      const p = await previewStart(team, role, command, install, confirm);
      setAsking(null);
      if (p.state === "needs_command") return setAsking({ team, role, project: p.project, command: "" });
      if (p.state === "confirm") return setConfirming({ ...p, asked: { command, install } });
      setConfirming(null);
      store.opening.add(keyOf(team, role));
      show([...store.list.filter((x) => keyOf(x.team, x.role) !== keyOf(team, role)), p]);
    });
  const stop = (team: string, role: string) => act(async () => {
    store.opening.delete(keyOf(team, role));
    await previewStop(team, role);
    show(store.list.filter((x) => keyOf(x.team, x.role) !== keyOf(team, role)));
  });
  const change = (p: Preview) => setAsking({ team: p.team, role: p.role, project: p.project, command: p.command ?? "" });
  const of = (team: string, role: string) => store.list.find((p) => p.team === team && p.role === role);

  const sheet = (
    <>
      {asking && (
        <CommandSheet key={keyOf(asking.team, asking.role)} asking={asking} busy={busy} problem={problem}
          onCancel={() => setAsking(null)} onStart={(command) => start(asking.team, asking.role, command)} />
      )}
      {confirming && !asking && (
        <ConfirmSheet p={confirming} busy={busy} problem={problem} onCancel={() => setConfirming(null)}
          onSee={() => {
            setConfirming(null);
            onSeeChanges?.(confirming.team, confirming.role);
          }}
          onRun={() => start(confirming.team, confirming.role, confirming.asked.command, confirming.asked.install,
            confirming.fingerprint ?? null)} />
      )}
      {problem && !asking && !confirming && (
        <div className="preview-problem" role="alert">
          <span>{problem}</span>
          <TextAction onClick={() => setProblem("")}>OK</TextAction>
        </div>
      )}
    </>
  );
  return { of, start, stop, change, busy, sheet };
}

const listed = (xs: string[]) => (xs.length < 2 ? xs.join("") : `${xs.slice(0, -1).join(", ")} and ${xs[xs.length - 1]}`);

/** Paper "v2 — Preview: states", row 4: what runs, shown before an agent's first preview, since the agent may have
 *  written it. */
function ConfirmSheet({ p, busy, problem, onCancel, onSee, onRun }: {
  p: Preview;
  busy: boolean;
  problem: string;
  onCancel: () => void;
  onSee: () => void;
  onRun: () => void;
}) {
  const dialog = useRef<HTMLDivElement>(null);
  const changed = p.changed ?? [];
  useEffect(() => (changed.length ? dialog.current : dialog.current?.querySelector<HTMLElement>(".ui-key-primary"))?.focus(), []); // eslint-disable-line react-hooks/exhaustive-deps
  const scripts = changed.filter((n) => n !== "manage.py");
  const what = [scripts.length ? `the ${listed(scripts)} script${scripts.length > 1 ? "s" : ""}` : "",
    changed.includes("manage.py") ? "manage.py" : ""].filter(Boolean);
  const many = scripts.length > 1 || what.length > 1;
  return (
    <div className="ui-scrim" onKeyDown={(e) => e.key === "Escape" && onCancel()}>
      <div className="ui-sheet preview-sheet" role="dialog" aria-modal="true" aria-labelledby="preview-confirm-title" ref={dialog} tabIndex={-1}>
        <h2 id="preview-confirm-title" className="ui-sheet-title">Start <code>{p.role}</code>’s preview?</h2>
        <div className="ui-sheet-body">
          <p>This runs in <code>{p.role}</code>’s copy with your permissions, not the agent’s:</p>
          <div className="preview-steps">
            {(p.steps ?? []).map((step) => (
              <Fragment key={step.line}>
                <div>{step.line}</div>
                {step.scripts.map((s) => (
                  <Fragment key={s.name}>
                    <div className="preview-label">{s.name}{s.changed ? ", changed in this copy:" : ":"}</div>
                    <div className="preview-script">{s.runs}</div>
                  </Fragment>
                ))}
              </Fragment>
            ))}
          </div>
          {p.install && (
            <p className="preview-small"><code>{p.install}</code> comes first: this copy has no packages yet, and it downloads them.</p>
          )}
          {what.length > 0 && (
            <div className="preview-warn">
              <p><code>{p.role}</code> changed {what.join(" and ")} in its copy. Read {many ? "them" : "it"} before you run {many ? "them" : "it"}.</p>
              <button type="button" className="pv-link" onClick={onSee}>See the changes</button>
            </div>
          )}
          {problem && <p className="preview-bad">{problem}</p>}
        </div>
        <div className="ui-actions preview-actions">
          <TextAction onClick={onCancel}>Cancel</TextAction>
          <Key kind="primary" disabled={busy} onClick={onRun}>Start preview</Key>
        </div>
      </div>
    </div>
  );
}

export type Previews = ReturnType<typeof usePreviews>;

/** Paper "v2 — Preview: states": how the project starts its dev server, asked once per project. */
function CommandSheet({ asking, busy, problem, onCancel, onStart }: {
  asking: Asking;
  busy: boolean;
  problem: string;
  onCancel: () => void;
  onStart: (command: string) => void;
}) {
  const [command, setCommand] = useState(asking.command);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  const go = () => command.trim() && !busy && onStart(command.trim());
  return (
    <div className="ui-scrim" onKeyDown={(e) => e.key === "Escape" && onCancel()}>
      <div className="ui-sheet preview-sheet" role="dialog" aria-modal="true" aria-labelledby="preview-sheet-title">
        <label id="preview-sheet-title" className="ui-sheet-title" htmlFor="preview-command">
          How does <code>{asking.project}</code> start its dev server?
        </label>
        <input {...PLAIN_TEXT} id="preview-command" ref={input} value={command} placeholder="npm run dev"
          onChange={(e) => setCommand(e.target.value)} onKeyDown={(e) => e.key === "Enter" && go()} />
        <p className="preview-small">
          {asking.command ? "" : "Assieme couldn’t find one in the project. "}It’s saved for <code>{asking.project}</code> and used for
          every agent. Each agent’s preview gets its own port (<code>$PORT</code> if your server needs it).
        </p>
        {problem && <p className="preview-bad">{problem}</p>}
        <div className="ui-actions preview-actions">
          <TextAction onClick={onCancel}>Cancel</TextAction>
          <Key kind="primary" disabled={busy || !command.trim()} onClick={go}>Start preview</Key>
        </div>
      </div>
    </div>
  );
}

export const Cross = ({ size = 13 }: { size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
    <path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="var(--color-needs-you-text)" strokeWidth="2" strokeLinecap="round" />
  </svg>
);

/** The Preview group in Review's sidebar, from Paper "Preview: states". */
export function PreviewGroup({ team, role, pv }: { team: string; role: string; pv: Previews }) {
  const p = pv.of(team, role);
  const stop = <TextAction disabled={pv.busy} onClick={() => pv.stop(team, role)}>Stop</TextAction>;
  return (
    <div className="side-group preview-group">
      <h2>Preview</h2>
      {!p && (
        <>
          <p className="preview-text">See <code>{role}</code>’s changes running before you merge them.</p>
          <div className="preview-buttons">
            <Key size="sm" disabled={pv.busy} onClick={() => pv.start(team, role)}>Start preview</Key>
          </div>
        </>
      )}
      {p?.state === "starting" && (
        <>
          <div className="preview-state"><Spinner label="Starting" />Starting <code>{p.command}</code>…</div>
          <div className="preview-buttons indent">{stop}</div>
        </>
      )}
      {p?.state === "running" && (
        <>
          <div className="preview-state"><span className="preview-tick">✓</span>Running at <code>{host(p)}</code></div>
          <div className="preview-sub"><code>{p.command}</code>, in <code>{role}</code>’s copy</div>
          <div className="preview-buttons indent">
            <Key size="sm" onClick={() => p.url && openLink(p.url)}>Open preview</Key>
            {stop}
          </div>
        </>
      )}
      {p?.state === "failed" && (
        <>
          <div className="preview-state bad"><span className="preview-cross">✕</span>The preview didn’t start</div>
          <div className="preview-sub">{p.reason}</div>
          {p.output && <pre className="preview-out">{p.output}</pre>}
          <div className="preview-buttons">
            <Key size="sm" disabled={pv.busy} onClick={() => pv.start(team, role, null, p.fix === "install")}>
              {p.fix === "install" ? "Install and try again" : "Try again"}
            </Key>
            <TextAction disabled={pv.busy} onClick={() => pv.change(p)}>Change the start command</TextAction>
          </div>
          {p.fix === "install" && p.install && (
            <div className="preview-sub small">Runs <code>{p.install}</code> in <code>{role}</code>’s copy, which downloads its packages.</div>
          )}
        </>
      )}
    </div>
  );
}
