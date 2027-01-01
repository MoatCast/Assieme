import { Fragment, useEffect, useState } from "react";
import { openLink, previewList, previewStart, previewStop, type Preview } from "./bridge";
import { Key, Sheet, StatusMark, TextAction, TextField, withCode } from "./ui";
import "./Preview.css";
import { andList, clock, errorText } from "./format";

const keyOf = (team: string, role: string) => `${team}/${role}`;
/** "localhost:5174", as Paper shows it. */
export const host = (p: Preview) => (p.url ?? "").replace(/^https?:\/\//, "");

type Asking = { team: string; role: string; project: string; command: string };
type Confirming = Preview & { asked: { command: string | null; install: boolean } };
/** `since`: when it began to start by this window's clock, to count on between two polls. */
type Seen = Preview & { since?: number };

/** One poller for every screen that shows previews (Review, Terminals and the Board can all be mounted): it runs while
 *  any of them is, and rests while the window is hidden. */
const store = {
  list: [] as Seen[],
  renders: new Set<() => void>(),
  wants: new Map<symbol, number>(), // each screen's poll interval
  opening: new Set<string>(), // started from a screen: opened once, when it runs
  looked: new Map<string, { fingerprint: string | null; at: string }>(), // "See the changes" pressed, for these scripts, at this time
  timer: undefined as ReturnType<typeof setTimeout> | undefined,
};
const show = (list: Seen[]) => {
  store.list = list.map((p) => (p.for_s == null || p.since != null ? p : { ...p, since: Date.now() - p.for_s * 1000 }));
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
        store.opening.clear(); // `looked` stays: See the changes swaps the Board for that agent's Review
      }
    };
  }, [pollMs]);

  const act = async (fn: () => Promise<void>) => {
    setBusy(true);
    setProblem("");
    try {
      await fn();
    } catch (e) {
      setProblem(errorText(e));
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
          looked={store.looked.get(keyOf(confirming.team, confirming.role))?.fingerprint === (confirming.fingerprint ?? null)
            ? store.looked.get(keyOf(confirming.team, confirming.role))!.at : null}
          onSee={() => {
            store.looked.set(keyOf(confirming.team, confirming.role), { fingerprint: confirming.fingerprint ?? null, at: clock(new Date()) });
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


/** Paper "Preview: states", the confirmation before an agent's first preview: what runs, since the agent may have
 *  written it. When the agent changed a script it runs, "See the changes" is the filled key. */
function ConfirmSheet({ p, looked, busy, problem, onCancel, onSee, onRun }: {
  p: Preview;
  /** When the person opened these changed scripts, from this sheet: Start preview is then the filled key. */
  looked: string | null;
  busy: boolean;
  problem: string;
  onCancel: () => void;
  onSee: () => void;
  onRun: () => void;
}) {
  const changed = p.changed ?? [];
  const scripts = changed.filter((n) => n !== "manage.py");
  const what = [scripts.length ? `the ${andList(scripts)} script${scripts.length > 1 ? "s" : ""}` : "",
    changed.includes("manage.py") ? "manage.py" : ""].filter(Boolean);
  const many = scripts.length > 1 || what.length > 1;
  return (
    <Sheet title={<>Start <code>{p.role}</code>’s preview?</>} onClose={onCancel}
      actions={<>
        <TextAction size="sm" onClick={onCancel}>Not now</TextAction>
        {what.length > 0 && looked ? <>
          <Key onClick={onSee}>See the changes</Key>
          <Key kind="primary" disabled={busy} onClick={onRun}>Start preview</Key>
        </> : what.length > 0 ? <>
          <Key disabled={busy} onClick={onRun}>Start preview</Key>
          <Key kind="primary" onClick={onSee}>See the changes</Key>
        </> : <Key kind="primary" disabled={busy} onClick={onRun}>Start preview</Key>}
      </>}>
      <div className="preview-sheet">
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
        {what.length > 0 && looked ? (
          <div className="preview-looked">
            <StatusMark state="done" />
            <p>You opened <code>{p.role}</code>’s changes to {what.join(" and ")} at {looked}.</p>
          </div>
        ) : what.length > 0 ? (
          <div className="preview-warn">
            <StatusMark state="needs" />
            <p><code>{p.role}</code> changed {what.join(" and ")} in its copy. Read the changes before you run {many ? "them" : "it"}.</p>
          </div>
        ) : <p className="preview-small mute">Scripts match <code>main</code>.</p>}
        {problem && <p className="preview-bad">{problem}</p>}
      </div>
    </Sheet>
  );
}

export type Previews = ReturnType<typeof usePreviews>;

/** Paper "Preview: states": how the project starts its dev server, asked once per project. */
function CommandSheet({ asking, busy, problem, onCancel, onStart }: {
  asking: Asking;
  busy: boolean;
  problem: string;
  onCancel: () => void;
  onStart: (command: string) => void;
}) {
  const [command, setCommand] = useState(asking.command);
  const go = () => command.trim() && !busy && onStart(command.trim());
  useEffect(() => document.getElementById("preview-command")?.focus(), []); // after Sheet's own focus, which goes to its key
  return (
    <Sheet size="md" close title={<>How does <code>{asking.project}</code> start its dev server?</>} onClose={onCancel}
      actions={<>
        <TextAction size="sm" onClick={onCancel}>Cancel</TextAction>
        <Key kind="primary" disabled={busy || !command.trim()} onClick={go}>Start preview</Key>
      </>}>
      <div className="preview-sheet">
        <TextField mono id="preview-command" aria-label="Start command" value={command} placeholder="npm run dev" onChange={setCommand}
          onKeyDown={(e) => e.key === "Enter" && go()} />
        <p className="preview-small">
          {asking.command ? "" : "Assieme couldn’t find one in the project. "}It’s saved for <code>{asking.project}</code> and used for
          every agent. Each agent’s preview gets its own port (<code>$PORT</code> if your server needs it).
        </p>
        {problem && <p className="preview-bad">{problem}</p>}
      </div>
    </Sheet>
  );
}

/** " 14 s": how long a dev server has been starting. */
function Elapsed({ since }: { since: number }) {
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, []);
  return <> {Math.floor((Date.now() - since) / 1000)} s</>;
}

/** The Preview group in Review's summary, from Paper "Preview: states". */
export function PreviewGroup({ team, role, pv }: { team: string; role: string; pv: Previews }) {
  const p = pv.of(team, role);
  const stop = <TextAction size="sm" disabled={pv.busy} onClick={() => pv.stop(team, role)}>Stop</TextAction>;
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
          <div className="preview-state"><StatusMark state="checking" label="Starting" /><span>Starting <code>{p.command}</code>…{p.since != null && <Elapsed since={p.since} />}</span></div>
          <div className="preview-buttons">{stop}</div>
        </>
      )}
      {p?.state === "running" && (
        <>
          <div className="preview-state"><StatusMark state="done" label="Running" /><span>Running at <code>{host(p)}</code></span></div>
          <div className="preview-sub"><code>{p.command}</code>, in <code>{role}</code>’s copy</div>
          <div className="preview-buttons">
            <Key size="sm" onClick={() => p.url && openLink(p.url)}>Open preview</Key>
            {stop}
          </div>
        </>
      )}
      {p?.state === "failed" && (
        <>
          <div className="preview-state bad"><StatusMark state="failed" /><span>The preview didn’t start</span></div>
          <div className="preview-sub">{withCode(p.reason ?? "")}</div>
          {p.output && <pre className="preview-out">{p.output}</pre>}
          <div className="preview-buttons">
            <Key kind="primary" size="sm" disabled={pv.busy} onClick={() => pv.start(team, role, null, p.fix === "install")}>
              {p.fix === "install" ? "Install and try again" : "Try again"}
            </Key>
            <TextAction size="sm" disabled={pv.busy} onClick={() => pv.change(p)}>Change the start command</TextAction>
          </div>
          {p.fix === "install" && p.install && (
            <div className="preview-sub small">Runs <code>{p.install}</code> in <code>{role}</code>’s copy. “Start <code>{role}</code>’s preview?” opens first and lists any script the agent changed.</div>
          )}
        </>
      )}
    </div>
  );
}
