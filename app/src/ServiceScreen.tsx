import { useEffect, useState } from "react";
import { diagnostics, serviceDetails, serviceInstall, type ServiceDetails } from "./bridge";
import { Key, TextAction } from "./ui";
import StageSlot from "./StageSlot";
import "./Setup.css";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
export const LONG_MS = 20_000;

/** The background service as a full screen (Paper 0a "getting Assieme ready" and "taking longer", 0b "stopped" and
 *  "start didn't work"). `phase` "starting" while the app brings the service up; "stopped" when it doesn't answer. */
export default function ServiceScreen({ phase, longMs = LONG_MS }: { phase: "starting" | "stopped"; longMs?: number }) {
  const [long, setLong] = useState(false);
  const [starting, setStarting] = useState(false);
  const [failed, setFailed] = useState(false);
  const [details, setDetails] = useState<ServiceDetails | null>(null);
  const [showing, setShowing] = useState(false);
  const [copied, setCopied] = useState("");

  useEffect(() => {
    setLong(false);
    if (phase !== "starting") return;
    const t = setTimeout(() => setLong(true), longMs);
    return () => clearTimeout(t);
  }, [phase, longMs]);
  // The service's own steps and log, asked for only while Show details is open, and again each time it opens.
  useEffect(() => {
    if (showing) serviceDetails().then(setDetails, (e) => setDetails({ state: "failed", reason: message(e), steps: [], log: "" }));
  }, [showing, failed]);

  const start = async () => {
    setStarting(true);
    setFailed(false);
    try {
      await serviceInstall(); // the shell's own poll replaces this screen once the service answers
    } catch {
      setFailed(true);
    } finally {
      setStarting(false);
    }
  };
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(await diagnostics());
      setCopied("Copied");
    } catch (e) {
      setCopied(`Couldn’t copy: ${message(e)}`);
    }
  };
  const detailsLink = <TextAction onClick={() => setShowing((s) => !s)} aria-expanded={showing}>Show details ›</TextAction>;
  const detailsBox = showing && (
    <pre className="service-details" aria-label="Details">
      {details ? [details.reason, ...details.steps, details.log].filter(Boolean).join("\n") || "No details yet." : "Reading the details…"}
    </pre>
  );
  const stage = { step: "service" as const, git: false, tools: {},
    service: phase === "starting" ? (long ? "longer" as const : "working" as const) : failed ? "failed" as const : "stopped" as const };

  if (phase === "starting") {
    return (
      <div className="setup service" role="status">
        <StageSlot {...stage} />
        <div className="service-col">
          <h1 className="setup-title">Getting Assieme ready…</h1>
          <p className="setup-lede">Assieme is setting up its background service on this Mac.{!long && " This takes a few seconds."}</p>
          <div className="service-bar" aria-hidden="true"><i /></div>
          {long && <div className="service-small">This is taking longer than expected. {detailsLink}</div>}
          {detailsBox}
        </div>
      </div>
    );
  }
  return (
    <div className="setup service">
      <StageSlot {...stage} />
      <div className="service-col">
        <h1 className="setup-title">{failed ? "Assieme couldn’t start its background service" : "Assieme’s background service isn’t running"}</h1>
        <p className="setup-lede">{failed ? "Assieme needs this service before it can start a team."
          : "It stopped when the Mac restarted. Start the background service to continue."}</p>
        <div className="service-keys">
          <Key kind="primary" disabled={starting} onClick={() => void start()}>
            {starting ? "Starting…" : failed ? "Try again" : "Start the background service"}
          </Key>
        </div>
        <div className="service-small" role="alert" hidden={!failed && !showing}>
          {failed && <>{detailsLink}<TextAction onClick={() => void copy()}>Copy diagnostics</TextAction></>}
          {copied && <span role="status">{copied}</span>}
        </div>
        {detailsBox}
      </div>
    </div>
  );
}
