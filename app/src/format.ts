/** What a refused action says when the background service is older than the app and has no such method. */
export const NOT_YET = "This action isn’t available yet. Update Assieme to use it.";

/** The words of a caught error. The app's bridge rejects with a plain string, not an Error. */
export const errorText = (e: unknown): string => (e instanceof Error ? e.message : String(e));
