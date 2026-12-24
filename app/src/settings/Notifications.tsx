import { useEffect, useState } from "react";
import { notificationSettingsOpen, notificationsOff, type Settings as Values } from "../bridge";
import { Key, StatusMark, Toggle } from "../ui";
import { Head, Row } from "./parts";

export function Notifications({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const [off, setOff] = useState(false); // macOS has Assieme's notifications off
  useEffect(() => {
    // asked again when the window comes back, such as from System Settings
    const check = () => void Promise.resolve(notificationsOff()).then((v) => setOff(v === true), () => {});
    check();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, []);
  const rows = [
    ["needs_you", "When you are needed", `A question, a permission prompt, a plan to approve, an agent that stopped or was paused, or a scheduled run that didn’t start. Also no progress for ${values.thresholds?.quiet_minutes ?? 10} min, unless Assieme fixes that on its own (Settings › Fixes).`],
    ["stalls", "When a team stalls", "Agents are waiting on each other and no agent is moving."],
    ["finished", "When work finishes", "An agent’s work is ready to review."],
  ] as const;
  return (
    <>
      <Head title="Notifications" extra={off && (
        <div className="set-off" role="status">
          <StatusMark state="needs" />
          <span>Mac notifications are off for Assieme.</span>
          <Key size="sm" onClick={() => void notificationSettingsOpen()}>Turn on</Key>
        </div>
      )}>A Mac notification when you are needed, when a team stalls or when work finishes. Routine progress and fixes that worked never notify.</Head>
      <div className="set-list">
        {rows.map(([key, title, sub]) => (
          <Row key={key} title={title} sub={sub}>
            <Toggle label={title} checked={values.notify[key]} onChange={(on) => set(`notify.${key}`, on)} />
          </Row>
        ))}
      </div>
    </>
  );
}
