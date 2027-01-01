import { useEffect, useState } from "react";
import { notificationSettingsOpen, notificationsOff, type Settings as Values } from "../bridge";
import { guessSeat } from "../band";
import Musician from "../Musician";
import { Key, StatusMark, Toggle, Tooltip } from "../ui";
import { Group, Head, Row } from "./parts";

/** Who stands for each moment: a raised hand, two agents at rest, a reader with the score (Paper "Settings: notifications"). */
const players = (roles: string[], state: string) => (
  <span className="set-scene" aria-hidden="true">
    {roles.map((role) => <Musician key={role} instrument={guessSeat(role).musician} state={state} role={role} noDot />)}
  </span>
);

export function Notifications({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const [off, setOff] = useState(false); // macOS has Assieme's notifications off
  useEffect(() => {
    // asked again when the window comes back, such as from System Settings
    const check = () => void Promise.resolve(notificationsOff()).then((v) => setOff(v === true), () => {});
    check();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, []);
  const minutes = values.thresholds?.quiet_minutes ?? 10;
  const rows = [
    ["needs_you", "When you are needed", "Questions, permissions, plans, stopped agents and runs that didn’t start.", players(["planner"], "asking")],
    ["stalls", "When a team stalls", "Agents wait on each other and none is moving.", players(["builder", "builder-2"], "idle")],
    ["finished", "When work finishes", "An agent’s work is ready to review.", players(["reviewer"], "working")],
  ] as const;
  return (
    <>
      <Head title="Notifications">Routine progress and fixes that worked never notify.</Head>
      {off && (
        <div role="status">
          <Group tone="needs">
            <div className="set-row set-off">
              <StatusMark state="needs" />
              <span className="set-needs">Mac notifications are off for Assieme.</span>
              <Key kind="primary" size="sm" onClick={() => void notificationSettingsOpen()}>Turn on</Key>
            </div>
          </Group>
        </div>
      )}
      <Group>
        {rows.map(([key, title, sub, picture]) => (
          <Row key={key} title={title} picture={picture}
            sub={key === "needs_you" ? (
              <Tooltip text={`Also no progress for ${minutes} minutes, unless Assieme fixes that on its own.`}><span tabIndex={0}>{sub}</span></Tooltip>
            ) : sub}>
            <Toggle label={title} checked={values.notify[key]} onChange={(on) => set(`notify.${key}`, on)} />
          </Row>
        ))}
      </Group>
    </>
  );
}
