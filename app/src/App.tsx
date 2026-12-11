import { useEffect, useState } from "react";
import Shell from "./Shell";
import { appMisplaced, appMove, quitApp } from "./bridge";
import StageSlot from "./StageSlot";
import { Key } from "./ui";
import "./tokens.css";
import "./Sheets.css";
import "./FirstRun.css";
import "./Setup.css";
import { errorText } from "./format";

/** Run from Downloads or a disk image, macOS gives the app a temporary place that its service can't outlive: it moves
 *  to Applications first, before the service is installed (Paper 0c). */
function MoveToApplications() {
  const [moving, setMoving] = useState(false);
  const [error, setError] = useState("");
  const move = async () => {
    setMoving(true);
    setError("");
    try {
      await appMove(); // the copy in Applications opens and this one quits
    } catch (e) {
      setError(errorText(e));
      setMoving(false);
    }
  };
  return (
    <div className="setup service standalone" data-tauri-drag-region>
      <StageSlot step="service" service="move" git={false} tools={{}} />
      <div className="service-col">
        <h1 className="setup-title">Move Assieme to Applications</h1>
        <p className="setup-lede">Assieme is running from the disk image. Move it to Applications so it keeps working after a restart.</p>
        <div className="service-keys">
          <Key onClick={() => void quitApp(false)}>Quit</Key>
          <Key kind="primary" disabled={moving} onClick={move}>{moving ? "Moving…" : "Move to Applications"}</Key>
        </div>
        {error && (
          <p className="ready-error" role="alert">
            It didn’t move: {error}. Drag Assieme to Applications in Finder, then open it from there.
          </p>
        )}
      </div>
    </div>
  );
}

export default function App() {
  const [misplaced, setMisplaced] = useState(false);
  useEffect(() => { appMisplaced().then(setMisplaced, () => {}); }, []);
  return misplaced ? <MoveToApplications /> : <Shell />;
}
