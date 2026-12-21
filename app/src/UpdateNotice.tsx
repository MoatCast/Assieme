import { useEffect } from "react";
import { MenuButton, MenuHeading, MenuItem, TextAction } from "./ui";
import { openWhatsNew, updateRestart, updateSeen, useUpdateState } from "./updates";
import "./UpdateNotice.css";

/** Paper "Update ready: notice in the top bar": "Assieme 0.5.0 is ready" opens Restart to update and What's new. The
 *  window that places it (the top bar's one notice slot) decides when it shows; it renders nothing without a download. */
export function UpdateNotice() {
  const update = useUpdateState();
  if (update?.phase !== "ready" || !update.version) return null;
  return (
    <MenuButton className="update-pill" ariaLabel={`Assieme ${update.version} is ready`} label={<>
      <span>Assieme {update.version} is ready</span>
      <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"><path d="M3 4.5l3 3 3-3" fill="none" stroke="var(--color-text-mute)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" /></svg>
    </>}>
      <MenuHeading>Assieme {update.version}</MenuHeading>
      <MenuItem onSelect={() => void updateRestart()}>
        <span className="update-item">Restart to update<span className="detail">Your agents keep running. Assieme is back in a few seconds.</span></span>
      </MenuItem>
      <MenuItem onSelect={openWhatsNew}>What’s new in {update.version}</MenuItem>
    </MenuButton>
  );
}

/** An hour with the window open. */
export const UPDATED_NOTICE_MS = 3600 * 1000;

/** Paper "After an update: top bar notice": once after the restart. It goes for good when What's new or × is pressed, or
 *  after the window has been open an hour. It opens no window by itself. */
export function UpdatedNotice() {
  const update = useUpdateState();
  const version = update?.updated;
  useEffect(() => {
    if (!version) return;
    const t = setTimeout(() => void updateSeen(), UPDATED_NOTICE_MS);
    return () => clearTimeout(t);
  }, [version]);
  if (!version) return null;
  return (
    <div className="update-pill" role="status">
      <strong>Updated to {version}</strong>
      <TextAction onClick={() => { openWhatsNew(); void updateSeen(); }}>What’s new</TextAction>
      {/* shortcut: the shared close class until Foundation's IconButton lands */}
      <button type="button" className="ui-close" aria-label="Close" onClick={() => void updateSeen()}>×</button>
    </div>
  );
}
