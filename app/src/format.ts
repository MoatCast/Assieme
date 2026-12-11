/** The words of a caught error. The app's bridge rejects with a plain string, not an Error. */
export const errorText = (e: unknown): string => (e instanceof Error ? e.message : String(e));
