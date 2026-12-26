import { useEffect, useState } from "react";
import { savedMusicianMode } from "./musicianMode";

/** Whether a media query matches, kept up to date. */
export function useMedia(media: string) {
  const query = typeof window.matchMedia === "function" ? window.matchMedia(media) : null;
  const [matches, setMatches] = useState(!!query?.matches);
  useEffect(() => {
    if (!query?.addEventListener) return;
    const on = (e: MediaQueryListEvent) => setMatches(e.matches);
    query.addEventListener("change", on);
    return () => query.removeEventListener("change", on);
  }, [query]);
  return matches;
}

/** The person asked macOS for less motion: the art stands still. */
export const useReducedMotion = () => useMedia("(prefers-reduced-motion: reduce)");

/** The setup pages may move: no Reduce Motion, and the musicians are animated. */
export const motionOn = () => typeof window.matchMedia === "function" && !window.matchMedia("(prefers-reduced-motion: reduce)").matches
  && typeof Element.prototype.animate === "function" && savedMusicianMode() === "animated";

/** The window is in front: the art moves only then. */
export function useInFront() {
  const get = () => typeof document === "undefined" || (!document.hidden && (typeof document.hasFocus !== "function" || document.hasFocus()));
  const [front, setFront] = useState(get);
  useEffect(() => {
    const on = () => setFront(get());
    ["focus", "blur", "visibilitychange"].forEach((e) => window.addEventListener(e, on));
    return () => ["focus", "blur", "visibilitychange"].forEach((e) => window.removeEventListener(e, on));
  }, []);
  return front;
}
