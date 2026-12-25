import { useEffect, useRef, useState } from "react";
import { diagnostics, loginItemsOpen, openLink, quitApp, serviceDetails, serviceInstall, type ServiceDetails } from "./bridge";
import { Key, TextAction } from "./ui";
import StageSlot from "./StageSlot";
import "./Setup.css";
import { errorText } from "./format";
import { usePoll } from "./usePoll";

export const LONG_MS = 20_000;

/** Where "Report this problem…" goes: the project's issue form, with nothing from this Mac filled in. */
const REPORT = "https://github.com/MoatCast/assieme/issues/new";

/** The background service as a full screen (Paper 0a "getting Assieme ready" and "taking longer", 0b "start didn't
 *  work"). `phase` "starting" while the app brings the service up; "stopped" when it doesn't answer: the screen then
 *  starts the service itself, looks the same as "starting", and says so only if that start didn't work. With Assieme
 *  turned off in Login Items it waits for the person to turn it on there, then starts the service by itself. */
export default function ServiceScreen({ phase, longMs = LONG_MS }: { phase: "starting" | "stopped"; longMs?: number }) {
  const [long, setLong] = useState(false);
  const [starting, setStarting] = useState(phase === "stopped");
  const [failed, setFailed] = useState(false);
  const [details, setDetails] = useState<ServiceDetails | null>(null);
  const [showing, setShowing] = useState(false);
  const [copied, setCopied] = useState("");

  useEffect(() => {
    setLong(false);
    if (failed) return;
    const t = setTimeout(() => setLong(true), longMs);
    return () => clearTimeout(t);
  }, [phase, longMs, failed]);
  // The service's own steps, log and likely cause: asked for when the start didn't work, and again for Show details.
  useEffect(() => {
    if (showing || failed) serviceDetails().then(setDetails, (e) => setDetails({ state: "failed", reason: errorText(e), steps: [], log: "" }));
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
  const began = useRef(false); // React.StrictMode mounts effects twice in development
  useEffect(() => {
    if (phase === "stopped" && !began.current) {
      began.current = true;
      void start();
    }
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const off = failed && details?.cause === "login_items_off";
  usePoll(async (live) => {
    const d = await serviceDetails(); // a check that fails says nothing about Login Items: the next one asks again
    if (!live()) return;
    setDetails(d); // a start that fails again must not go by the old cause
    if (d.cause === "login_items_off") return;
    void start();
    return false;
  }, 3000, [off], off);
  const openLoginItems = async () => {
    try {
      await loginItemsOpen();
    } catch (e) {
      setCopied(errorText(e));
    }
  };
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(await diagnostics());
      setCopied("Copied");
    } catch (e) {
      setCopied(`Couldn’t copy: ${errorText(e)}`);
    }
  };
  const detailsLink = <TextAction size="sm" onClick={() => setShowing((s) => !s)} aria-expanded={showing}>Show details</TextAction>;
  const copyLink = <TextAction size="sm" onClick={() => void copy()}>Copy diagnostics</TextAction>;
  const detailsBox = showing && (
    <pre className="service-details" aria-label="Details">
      {details ? [details.reason, ...details.steps, details.log].filter(Boolean).join("\n") || "No details yet." : "Reading the details…"}
    </pre>
  );
  const stage = { step: "service" as const, tools: {},
    service: failed ? "failed" as const : long ? "longer" as const : "working" as const };

  if (!failed) {
    return (
      <div className="setup service" role="status">
        <StageSlot {...stage} />
        <div className="service-col">
          <h1 className="setup-title">Getting Assieme ready…</h1>
          <p className="setup-lede">Assieme is setting up its background service on this Mac.{!long && " This takes a few seconds."}</p>
          <div className="service-bar" aria-hidden="true"><i /></div>
          {long && (
            <div className="service-small">
              This is taking longer than expected.
              <div className="links">{detailsLink}{copyLink}<TextAction size="sm" onClick={() => void quitApp(false)}>Quit Assieme</TextAction></div>
              {copied && <span role="status">{copied}</span>}
            </div>
          )}
          {detailsBox}
        </div>
      </div>
    );
  }
  return (
    <div className="setup service">
      <StageSlot {...stage} />
      <div className="service-col">
        <h1 className="setup-title">Assieme couldn’t start its background service</h1>
        <p className="setup-lede">{off
          ? "macOS turned off Assieme in Login Items, and Assieme needs this service before it can start a team. Turn it on there and Assieme continues by itself."
          : "Assieme needs this service before it can start a team."}</p>
        <div className="service-keys">
          <Key onClick={() => void quitApp(false)}>Quit Assieme</Key>
          {off ? <Key kind="primary" onClick={() => void openLoginItems()}>Open Login Items</Key>
            : <Key kind="primary" disabled={starting} onClick={() => void start()}>{starting ? "Starting…" : "Try again"}</Key>}
        </div>
        <div className="service-small" role="alert">
          <div className="links">{detailsLink}{copyLink}<TextAction size="sm" onClick={() => openLink(REPORT)}>Report this problem…</TextAction></div>
          {copied && <span role="status">{copied}</span>}
        </div>
        {detailsBox}
      </div>
    </div>
  );
}
