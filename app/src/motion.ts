import { useEffect, useState } from "react";

/** The person asked macOS for less motion: the art stands still. */
export function useReducedMotion() {
  const query = typeof window.matchMedia === "function" ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;
  const [reduced, setReduced] = useState(!!query?.matches);
  useEffect(() => {
    if (!query?.addEventListener) return;
    const on = (e: MediaQueryListEvent) => setReduced(e.matches);
    query.addEventListener("change", on);
    return () => query.removeEventListener("change", on);
  }, [query]);
  return reduced;
}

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
