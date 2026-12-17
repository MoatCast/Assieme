import { useEffect, useState } from "react";
import { getSettings, keepAwake, type AssistantApp, type Settings } from "./bridge";
import { Key, Toggle } from "./ui";
import useModal from "./useModal";
import "./PhoneGuide.css";
import { errorText } from "./format";

/** Step 18a: reaching your own Claude Code or Codex session from your phone (Paper "v2 — Assistants and phone: phone
 *  guide"). Assieme is installed in those apps from Settings; the session's own remote control does the rest. */
const SESSIONS = [
  {
    app: "claude-code", title: "Claude Code", experimental: false, steps: [
      ["In your session on this Mac, type ", "/remote-control"],
      "On your phone, open the Claude app, signed in to the same account, and go to Code",
      "Open the session and ask, for example: “What needs me?”",
    ],
  },
  {
    app: "codex", title: "Codex in the ChatGPT app", experimental: true, steps: [
      "In the ChatGPT app on this Mac, turn on remote control for Codex",
      "On your phone, open the ChatGPT app and pick this Mac in Codex",
      "Open your task and ask, for example: “What needs me?”",
    ],
  },
] as const;


/** `onValues` hands a saved change to Settings, so its own Keep awake switch follows this one. */
export default function PhoneGuide({ apps, onClose, onValues }: { apps: AssistantApp[]; onClose: () => void; onValues?: (v: Settings) => void }) {
  const { ref, onKeyDown } = useModal(onClose, []);
  const [awake, setAwake] = useState<boolean | null>(null);
  const [error, setError] = useState("");
  useEffect(() => { void getSettings().then((v) => setAwake(v.keep_awake === true)).catch((e) => setError(errorText(e))); }, []);
  const toggle = (on: boolean) => keepAwake(on).then((v) => { setAwake(v.keep_awake === true); onValues?.(v); setError(""); })
    .catch((e) => setError(errorText(e)));
  const installed = (app: string) => apps.some((a) => a.app === app && a.installed);
  return (
    <div className="modal-dim">
      <div className="modal phone-guide" role="dialog" aria-modal="true" aria-label="Use your session from your phone"
        tabIndex={-1} ref={ref} onKeyDown={onKeyDown}>
        <div className="modal-head">
          <h2>Use your session from your phone</h2>
          <p className="big">
            Carry on in the Claude Code or Codex session you designed your team in. Assieme is
            already there, so from your phone you can do what you do here. Steering is free. Spending, merging and permanent changes ask you first.
          </p>
        </div>
        {SESSIONS.map((s) => (
          <section key={s.app} className="phone-session">
            <div className="phone-session-head">
              <span className="tick" aria-hidden="true">{installed(s.app) ? "✓" : ""}</span>
              <b>{s.title}</b>
              <span className="note">{`${installed(s.app) ? "plugin installed" : "not installed"}${s.experimental ? ", experimental" : ""}`}</span>
            </div>
            <ol>
              {s.steps.map((step) => <li key={String(step)}><span>{typeof step === "string" ? step : <>{step[0]}<code>{step[1]}</code></>}</span></li>)}
            </ol>
          </section>
        ))}
        <section className="phone-awake">
          <b>Your phone reaches this Mac only while it’s awake and online</b>
          <p>If it sleeps or loses the internet, your phone loses the session until the Mac is back. Your agents keep their progress.</p>
          <div className="phone-awake-row">
            <span>Keep this Mac awake while agents run</span>
            <Toggle label="Keep this Mac awake while agents run" checked={awake === true} disabled={awake === null} onChange={toggle} />
          </div>
          {error && <p className="set-error">{error}</p>}
        </section>
        <div className="phone-foot">
          <span>Plugins and connectors are in Settings › General › Your assistants.</span>
          <Key kind="primary" onClick={onClose}>Done</Key>
        </div>
      </div>
    </div>
  );
}
