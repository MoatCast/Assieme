import { useState } from "react";
import ReadyCheck from "./ReadyCheck";
import Welcome from "./Welcome";
import Why from "./Why";

/** Setup before the first team: Welcome, Why Assieme, Ready check (Paper "Setup flow" 1, 1b, 2). The Task page, which
 *  is S4's, takes over through `onReady`. Cancel leaves setup for the window. */
export default function SetupPages({ onReady, onCancel, onBringOver, privacy, initial = "welcome", active = true }: {
  onReady: () => void;
  onCancel?: () => void;
  onBringOver?: () => void;
  privacy: React.ReactNode;
  /** "ready" when the person comes back from New team. */
  initial?: "welcome" | "ready";
  /** false while another tab shows: Ready check stops asking about this Mac. */
  active?: boolean;
}) {
  const [page, setPage] = useState<"welcome" | "why" | "ready">(initial);
  if (page === "welcome") return <Welcome onContinue={() => setPage("why")} onBringOver={onBringOver} privacy={privacy} />;
  if (page === "why") return <Why onBack={() => setPage("welcome")} onContinue={() => setPage("ready")} />;
  return <ReadyCheck active={active} onBack={() => setPage("why")} onCancel={onCancel} onContinue={onReady} />;
}
