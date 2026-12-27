// What the app's own service says about roles and permissions, word for word: its briefs, and the table in
// runtime/crates/assieme-brain/src/permissions.rs. Copy the table again when it changes.
const briefs = import.meta.glob<string>("../../runtime/crates/assieme-brain/assets/presets/briefs/{planner,builder,tester,reviewer}.md", { eager: true, query: "?raw", import: "default" });
const brief = (kind: string) => briefs[`../../runtime/crates/assieme-brain/assets/presets/briefs/${kind}.md`];

export const JOBS: Record<string, string> = { planner: "Splits the work and hands it out", builder: "Builds one piece at a time", tester: "Writes tests and runs the full suite", reviewer: "Reads the builders’ changes and reports what it finds. It can’t edit" };
export const KINDS = Object.fromEntries(Object.entries(JOBS).map(([kind, job]) => [kind, { brief: brief(kind), job, checkout: kind === "planner" || kind === "reviewer" ? "read-only" : "branch" }]));

const soon = "its file tools only, for now";
const item = (words: string, note = "", notes = {}) => ({ words, note, notes });
export const TABLE = {
  levels: [
    { id: "safe", title: "Safe", about: "Edit its files, test, commit locally", summary: "Safe: edit its files, run tests, commit locally.",
      allowed: ["edit_owned", "tests", "commit", "message"], blocked: ["push", "kill", "install", "download", "secrets", "network"] },
    { id: "read-only", title: "Read only", about: "For reviewers and researchers", summary: "Read only: read and run tests, never edit.",
      allowed: ["read", "tests", "message"], blocked: ["push", "edit", "kill", "install", "download", "secrets", "network"] },
    { id: "trusted", title: "Trusted", about: "Also install packages and go online", summary: "Trusted: also install packages and go online. Never push.",
      allowed: ["edit_owned", "tests", "commit", "message", "install", "download", "network"], blocked: ["push", "kill", "secrets"] },
    { id: "full", title: "Full control", about: "Also push, release and close programs", summary: "Full control: also push, release and close programs. If it leads the team, it merges approved work.",
      allowed: ["edit_owned", "tests", "commit", "message", "install", "download", "network", "push", "kill"], blocked: ["secrets"] },
  ],
  items: {
    edit_owned: item("Edit files it owns"), tests: item("Run tests, 2 CPU cores kept free"), commit: item("Commit to its own branch"), message: item("Message its team"),
    read: item("Read the project and its history"), edit: item("Edit files or commit"), push: item("Push, tags, merge", "you merge in Review"),
    install: item("Install packages or new dependencies"), download: item("Download models or datasets"), kill: item("Close programs by name (pkill, killall)", "it can still stop one by its process ID"),
    secrets: item("Read secrets (~/.ssh, cloud keys, keychain)", "its file tools and commands that name them", { codex: "only the keychain command, for now", opencode: soon, cursor: soon, antigravity: soon }),
    network: item("Direct network calls"),
  },
};
