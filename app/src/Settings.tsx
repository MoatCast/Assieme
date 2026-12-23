import { useEffect, useState } from "react";
import ChangeGroups from "./ChangeGroups";
import Schedules from "./Schedules";
import { getSettings, setSetting, type Settings as Values, type TeamDraft } from "./bridge";
import { Fixes } from "./settings/Fixes";
import { General } from "./settings/General";
import { Notifications } from "./settings/Notifications";
import { PracticesPane } from "./settings/PracticesPane";
import { Privacy } from "./settings/Privacy";
import { Teams } from "./settings/Teams";
import "./Settings.css";

const SECTIONS = [
  ["general", "General"], ["fixes", "Fixes"], ["practices", "Team rules"],
  ["notifications", "Notifications"], ["teams", "Teams"], ["schedules", "Scheduled runs"], ["privacy", "Privacy"],
] as const;
type Section = (typeof SECTIONS)[number][0];

/** Settings: the whole window, from the gear. */
export default function Settings({ team, section: first, onClose, onOpenTeam = () => {}, onDraft = () => {} }: {
  team: string | null; section?: string; onClose: () => void;
  /** Improve this team's "Open in New team": the same agents as a New team draft. */
  onDraft?: (d: TeamDraft) => void;
  /** A scheduled run's Open (its terminals) or Review (role's branch). */
  onOpenTeam?: (team: string, role: string | null) => void;
}) {
  const [section, setSection] = useState<Section>(SECTIONS.find(([id]) => id === first)?.[0] ?? "general");
  const [values, setValues] = useState<Values | null>(null);
  const [grouping, setGrouping] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => { void getSettings().then(setValues).catch((e) => setError(String(e))); }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // A sheet, panel or menu over Settings takes the Escape; Settings closes on the next one.
      if (e.key === "Escape" && !grouping && !document.querySelector('.ui-sheet, .ui-side, .ui-menu, .modal, [role="dialog"][aria-modal="true"]')) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, grouping]);

  // "+ New instruction" opens General at the other apps; focus scrolls there.
  useEffect(() => { if (first === "apps") document.getElementById("set-apps")?.focus(); }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const set = (key: string, value: unknown) => {
    void setSetting(key, value).then((v) => { setValues(v); setError(""); }).catch((e) => setError(String(e)));
  };

  return (
    <div className="settings" role="dialog" aria-label="Settings">
      <div className="settings-bar" data-tauri-drag-region>
        <button type="button" className="settings-back" onClick={onClose}>Back <span className="hint">Esc</span></button>
      </div>
      <div className="settings-body">
        <nav className="settings-nav" aria-label="Settings sections">
          <div className="settings-label">Settings</div>
          {SECTIONS.map(([id, label]) => (
            <button key={id} type="button" className={section === id ? "on" : ""} aria-current={section === id} onClick={() => setSection(id)}>{label}</button>
          ))}
        </nav>
        <div className="settings-sheet" key={section}>{/* each page opens at its top */}
          {error && <p className="set-error">{error}</p>}
          {section === "general" && <General values={values} onValues={setValues} />}
          {section === "fixes" && values && <Fixes values={values} set={set} team={team} />}
          {section === "practices" && values && <PracticesPane values={values} set={set} onValues={setValues} onDraft={onDraft} />}
          {section === "notifications" && values && <Notifications values={values} set={set} />}
          {section === "teams" && <Teams values={values} onValues={setValues} onChangeGroups={() => setGrouping(true)} />}
          {section === "schedules" && <Schedules onOpen={onOpenTeam} />}
          {section === "privacy" && values && <Privacy values={values} set={set} />}
        </div>
      </div>
      {grouping && <ChangeGroups onClose={() => setGrouping(false)} />}
    </div>
  );
}
