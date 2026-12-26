import { IconButton, Key, PLAIN_TEXT, Sheet, TextAction } from "./ui";
import { isFullKind, kindName } from "./kinds";
import { useState } from "react";
import { fieldOf, ruleDraft, type Level, type PermissionTable, type RoleDraft, type Rule } from "./bridge";
import useModal from "./useModal";
import "./Editors.css";

export const defaultLevel = (r: Pick<RoleDraft, "checkout">): Level => (r.checkout === "read-only" ? "read-only" : "safe");
/** Under the menu of an agent whose role has no branch: the brain keeps it from editing whatever its level says. */
export const NO_BRANCH = "It has no branch, so its edits couldn’t be reviewed or merged. Add a builder to make changes.";
/** Whether other agents of the team report to this one. */
export const leads = (name: string, roles: Pick<RoleDraft, "name" | "parent">[]) => roles.some((r) => r.parent === name);
/** The level an agent runs with. One without a branch is Read only, whatever an older level says, or has Full control. */
export const levelOf = (r: Pick<RoleDraft, "checkout" | "level">): Level =>
  r.checkout === "read-only" ? (r.level === "full" ? "full" : "read-only") : r.level ?? "safe";
/** Whether the level can be chosen for it: without a branch it never edits, and Full control lets it merge its team's work. */
export const offered = (id: Level, r: Pick<RoleDraft, "name" | "checkout" | "level">, roles: Pick<RoleDraft, "name" | "parent">[]) =>
  r.checkout !== "read-only" || id === "read-only" || (id === "full" && (leads(r.name, roles) || r.level === "full"));

/** The level an agent gets when the whole team gets `to`: one without a branch never edits, so it stays Read only, except that the
 *  lead of the team needs Full control to merge. */
export const levelAt = (to: Level, r: Pick<RoleDraft, "name" | "checkout">, roles: Pick<RoleDraft, "name" | "parent">[]): Level =>
  r.checkout !== "read-only" || (to === "full" && leads(r.name, roles)) ? to : "read-only";
export const TEAM_LEVELS = ["safe", "trusted", "full"] as const;
/** The one level the whole team has; null: its agents differ. */
export const teamLevel = (roles: RoleDraft[]) => TEAM_LEVELS.find((l) => roles.every((r) => levelOf(r) === levelAt(l, r, roles))) ?? null;

/** Asks before an agent with Full control may read the folders every other agent is kept out of. */
export function SecretsSheet({ role, onAllow, onClose }: { role: string; onAllow: () => void; onClose: () => void }) {
  return (
    <Sheet title={<>Allow <code>{role}</code> to read folders with passwords and keys?</>} onClose={onClose} actions={<>
      <TextAction onClick={onClose}>Cancel</TextAction>
      <Key kind="primary" onClick={() => { onAllow(); onClose(); }}>Allow</Key>
    </>}>
      <p>These folders hold your SSH keys, cloud sign-ins and keychain. The agent could use them to sign in as you. Assieme’s own key stays closed.</p>
    </Sheet>
  );
}
const same = (a: Rule, b: Rule) => a.decision === b.decision && a.program.join(" ") === b.program.join(" ");

/** Who it may message: the agent it reports to and the agents that report to it. */
function messages(role: RoleDraft, roles: RoleDraft[]) {
  const names = [role.parent, ...roles.filter((r) => r.parent === role.name).map((r) => r.name)].filter(Boolean) as string[];
  if (!names.length) return <>Message its team</>;
  return <>Message {names.map((n, i) => (
    <span key={n}>{i ? (i === names.length - 1 ? " and " : ", ") : ""}<code>{n}</code></span>
  ))}</>;
}

/** The Permissions editor (Paper "v2 — Permissions editor"): a level, its Allowed and Blocked lists, and the person's
 *  own rules, each shown as the program rule it becomes before it is added. Nothing is saved until Save. */
export default function PermissionsEditor({ role, roles, project, table, asker, onSave, onCancel }: {
  role: RoleDraft;
  roles: RoleDraft[];
  project: string;
  table: PermissionTable;
  /** The person's own agent that turns words into a rule: "Claude Code" or "Codex". */
  asker: string;
  onSave: (change: { level: Level; rules: Rule[] }) => void;
  onCancel: () => void;
}) {
  const [level, setLevel] = useState<Level>(levelOf(role));
  const levels = table.levels.filter((l) => offered(l.id, role, roles));
  const [rules, setRules] = useState<Rule[]>(role.rules ?? []);
  const [words, setWords] = useState("");
  const [draft, setDraft] = useState<Rule | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState("");
  const { ref, onKeyDown } = useModal(onCancel, []);
  const info = levels.find((l) => l.id === level) ?? levels[0];
  const recommended = defaultLevel(role);
  const projectName = project.split("/").filter(Boolean).pop() ?? "";

  const ready = !!draft && draft.words === words.trim();
  const add = async () => {
    if (ready) {
      if (!rules.some((r) => same(r, draft!))) setRules([...rules, draft!]);
      setWords("");
      setDraft(null);
      return;
    }
    if (!words.trim() || checking) return;
    setChecking(true);
    setError("");
    setDraft(null);
    try {
      setDraft(await ruleDraft(project, words.trim()));
    } catch (e) {
      setError(fieldOf(e).message);
    } finally {
      setChecking(false);
    }
  };

  const item = (key: string) => {
    if (key === "message") return messages(role, roles);
    if (key === "edit_owned" && !role.owns?.length) return <>Edit any file in its own copy</>;
    return <>{table.items[key]?.words ?? key}</>;
  };
  const ruleRow = (r: Rule) => (
    <li key={`${r.decision} ${r.program.join(" ")}`} className="perm-rule">
      <span className="grow">{r.words || "Your rule"} <code>{r.program.join(" ")}</code></span>
      <IconButton icon="close" className="perm-remove" aria-label={`Remove the rule ${r.words || r.program.join(" ")}`}
        onClick={() => setRules(rules.filter((x) => x !== r))} />
    </li>
  );
  const list = (keys: string[], decision: Rule["decision"]) => (
    <ul className="perm-list">
      {keys.map((k) => {
        const note = decision === "block" && (table.items[k]?.notes?.[role.agent] ?? table.items[k]?.note);
        return (
          <li key={k}>
            <span className="grow">{item(k)}</span>
            {note && <span className="perm-note">{note}</span>}
          </li>
        );
      })}
      {rules.filter((r) => r.decision === decision).map(ruleRow)}
    </ul>
  );

  return (
    <div className="modal-dim">
      <div className="editor perms" role="dialog" aria-modal="true" aria-label={`What ${role.name} may do`} tabIndex={-1}
        ref={ref} onKeyDown={onKeyDown}>
        <div className="editor-head stacked">
          <div className="editor-title">
            <span className="editor-where">{projectName} · {role.name} · {kindName(role.agent)}</span>
            <h2>What <code>{role.name}</code> may do</h2>
          </div>
          <div className="levels" role="radiogroup" aria-label="Permission level">
            {levels.map((l) => (
              <button key={l.id} type="button" role="radio" aria-checked={l.id === level}
                aria-label={`${l.title}${l.id === recommended ? ", recommended" : ""}: ${l.about}`}
                className={l.id === level ? "level on" : "level"} onClick={() => setLevel(l.id)}>
                <b>{l.title}{l.id === recommended && <span className="rec"> · recommended</span>}</b>
                <span>{l.about}</span>
              </button>
            ))}
          </div>
        </div>
        <div className="perm-body">
          <div className="perm-lists">
            <section>
              <h3 className="allowed">Allowed</h3>
              {list(info.allowed, "allow")}
            </section>
            <section>
              <h3 className="blocked">Blocked</h3>
              {list(info.blocked.filter((k) => k !== "secrets" || level !== "full" || !role.secrets), "block")}
            </section>
          </div>
          <div className="perm-add">
            <label htmlFor="perm-words" className="editor-label">Add a rule</label>
            <div className="perm-add-row">
              <input {...PLAIN_TEXT} id="perm-words" className="editor-input" value={words} placeholder="Don’t run the cloud launcher"
                onChange={(e) => setWords(e.target.value)}
                onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); void add(); } }} />
              <Key size="sm" disabled={!words.trim() || checking} onClick={() => void add()}>Add</Key>
            </div>
            {(checking || ready) && (
              <div className="perm-becomes" role="status">
                {checking ? <span>Asking {asker} what this means in your project…</span> : <>
                  <span>Becomes</span>
                  <code>{draft!.decision} program: {draft!.program.join(" ")}</code>
                  <span className="grow" />
                  <span>Matches the program run, not text that mentions it</span>
                </>}
              </div>
            )}
            {error && <p className="editor-error">{error}</p>}
            <div className="perm-else">
              <span className="dot" aria-hidden="true" />
              {isFullKind(role.agent) ? <span><b>Anything else is checked by the agent’s auto mode.</b> <span className="soft">Claude Code’s auto mode and Codex’s reviewer allow routine actions and refuse risky ones, so the agent doesn’t stop to ask you about each command.</span></span>
                : <span><b>Anything else asks you first.</b> <span className="soft">{`${kindName(role.agent)} stops and shows you each command that no rule names.`}</span></span>}
            </div>
          </div>
        </div>
        <div className="editor-foot">
          <span className="grow editor-small">Codex gets these as program rules, and Read only as its sandbox; Claude Code as allow and deny settings.</span>
          <TextAction onClick={onCancel}>Cancel</TextAction>
          <Key kind="primary" onClick={() => onSave({ level, rules })}>Save</Key>
        </div>
      </div>
    </div>
  );
}
