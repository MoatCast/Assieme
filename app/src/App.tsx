import { useEffect, useState } from "react";
import Shell from "./Shell";
import { appMisplaced, appMove } from "./bridge";
import "./tokens.css";
import "./Sheets.css";
import "./FirstRun.css";

/** Run from Downloads or a disk image, macOS gives the app a temporary place that its service can't outlive: it moves
 *  to Applications first, before the service is installed. */
function MoveToApplications() {
  const [moving, setMoving] = useState(false);
  const [error, setError] = useState("");
  const move = async () => {
    setMoving(true);
    setError("");
    try {
      await appMove(); // the copy in Applications opens and this one quits
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setMoving(false);
    }
  };
  return (
    <div className="first-run">
      <section className="intro">
        <div className="eyebrow">Welcome to Assieme</div>
        <h1>Move Assieme to Applications</h1>
        <p className="lede">
          Assieme is running from Downloads or a disk image, where macOS keeps it only until you restart. Its background
          service needs a lasting place, so Assieme moves itself to Applications and opens from there.
        </p>
        <div className="open-team">
          <button type="button" disabled={moving} onClick={move}>{moving ? "Moving…" : "Move to Applications"}</button>
        </div>
        {error && (
          <p className="start-error" role="alert">
            It didn’t move: {error}. Drag Assieme to Applications in Finder, then open it from there.
          </p>
        )}
      </section>
    </div>
  );
}

export default function App() {
  const [misplaced, setMisplaced] = useState(false);
  useEffect(() => { appMisplaced().then(setMisplaced, () => {}); }, []);
  return misplaced ? <MoveToApplications /> : <Shell />;
}
