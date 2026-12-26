import { useEffect, useState } from "react";
import { leaveWelcome, setReady } from "./eveningShow";
import ReadyCheck from "./ReadyCheck";
import Welcome from "./Welcome";

/** Setup before the first team: Welcome, then Ready check (Paper "Setup flow" 1, 2). The Task page, which is S4's,
 *  takes over through `onReady`. Cancel leaves setup for the empty main window. */
export default function SetupPages({ onReady, onCancel, onBringOver, initial = "welcome", active = true }: {
  onReady: () => void;
  onCancel?: () => void;
  onBringOver?: () => void;
  /** "ready" when the person comes back from New team. */
  initial?: "welcome" | "ready";
  /** false while another tab shows: Ready check stops asking about this Mac. */
  active?: boolean;
}) {
  const [page, setPage] = useState<"welcome" | "ready">(initial);
  const [first, setFirst] = useState(false); // Ready check follows Welcome: its rows are checked one by one
  useEffect(() => void setReady(), []); // the evening's pictures load while Welcome shows, so its sunset starts at once
  if (page === "welcome") return <Welcome onContinue={() => { leaveWelcome(); setFirst(true); setPage("ready"); }} onBringOver={onBringOver} />;
  return <ReadyCheck active={active} first={first} onBack={() => setPage("welcome")} onCancel={onCancel} onContinue={onReady} />;
}
