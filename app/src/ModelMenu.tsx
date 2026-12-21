const EFFORT: Record<string, string> = {
  low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max", ultra: "Ultra",
};
/** A thinking effort as the menus name it; Model and Effort sit in the coding agent's menu (Paper "Add agent"). */
export const effortLabel = (e: string) => EFFORT[e] ?? e;
