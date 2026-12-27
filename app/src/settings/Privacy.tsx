import { useEffect, useRef, useState } from "react";
import { activityClear, activityList, getSettings, logsClear, reviewerChoose, reviewerPair, reviewerSources, type ReviewerSource,
  type Settings as Values } from "../bridge";
import { sourceText } from "../EvidenceNote";
import { errorText } from "../format";
import { Dropdown, InlineNote, Key, Sheet, TextAction, TextField, Toggle } from "../ui";
import { Head, Row } from "./parts";

/** A question before something is removed for good: a plain sheet, and the key that keeps it is the default. */
function Ask({ title, action, keep, run, onClose, children }:
  { title: string; action: string; keep: string; run: () => Promise<unknown>; onClose: () => void; children: React.ReactNode }) {
  const [error, setError] = useState("");
  const confirm = async () => {
    try {
      await run();
      onClose();
    } catch (e) {
      setError(errorText(e));
    }
  };
  return (
    <Sheet title={title} size="sm" onClose={onClose}
      actions={<><Key onClick={confirm}>{action}</Key><Key kind="primary" onClick={onClose}>{keep}</Key></>}>
      {children}
      {error && <p className="set-error">{error}</p>}
    </Sheet>
  );
}

/** Clearing keeps what can still be undone, so the sheet says how many entries stay. */
function ClearActivity({ onClose }: { onClose: () => void }) {
  const [undoable, setUndoable] = useState(0);
  useEffect(() => {
    void Promise.resolve(activityList(null, "all")).then((r) => r && setUndoable(r.rows.filter((x) => x.undo?.label === "Undo").length), () => {});
  }, []);
  return (
    <Ask title="Clear activity?" action="Clear activity" keep="Keep it" run={activityClear} onClose={onClose}>
      <p className="set-empty">This removes the entries in Activity for good: which agent did what, why, and the answers you gave.</p>
      {undoable > 0 && (
        <p className="set-empty">
          {undoable === 1 ? "1 action can still be undone. It stays" : `${undoable} actions can still be undone. Each one stays`} in Activity until its Undo ends.
        </p>
      )}
    </Ask>
  );
}

/** A server, or the paired computer, is listed once per model it serves. */
const sourceKey = (s: ReviewerSource | { kind: "none" }) =>
  s.kind === "server" ? `server ${s.base} ${s.model}` : s.kind === "paired" ? `paired ${s.model}` : s.kind;

/** Paper "Settings: pair a computer": its address and key, then which of its models to use. It is saved only then. */
function PairComputer({ onUsed, onClose }: { onUsed: (model: string) => void; onClose: () => void }) {
  const [address, setAddress] = useState("");
  const [key, setKey] = useState("");
  const [paired, setPaired] = useState<{ models: string[]; warning: string | null } | null>(null);
  const [model, setModel] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const form = useRef<HTMLDivElement>(null);
  useEffect(() => form.current?.querySelector("input")?.focus(), []);
  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError("");
    await fn().catch((e: unknown) => setError(errorText(e)));
    setBusy(false);
  };
  const ready = !busy && !!address.trim() && !!key.trim();
  const pair = () => run(async () => {
    const got = await reviewerPair(address, key);
    if (!got.models.length) throw new Error("The model server has no model. Load one there, then try again.");
    setModel(got.models[0]);
    setPaired(got);
  });
  const use = () => run(async () => {
    await reviewerPair(address, key, model);
    onUsed(model);
    onClose();
  });
  if (paired)
    return (
      <Sheet key="paired" title="Choose a model" onClose={onClose} actions={<><Key onClick={onClose}>Not now</Key>
        <Key kind="primary" disabled={busy} onClick={() => void use()}>Use this model</Key></>}>
        <div className="set-form">
          <Dropdown label="Model that checks what agents say" showLabel mono value={model} onChange={setModel}
            options={paired.models.map((m) => ({ value: m, label: m }))} />
          {paired.warning && <InlineNote tone="note" mark="note" text={paired.warning} />}
          {error && <p className="set-error" role="alert">{error}</p>}
        </div>
      </Sheet>
    );
  return (
    <Sheet title="Pair a computer" onClose={onClose} actions={<><Key onClick={onClose}>Cancel</Key>
      <Key kind="primary" disabled={!ready} onClick={() => void pair()}>{busy ? "Pairing…" : "Pair"}</Key></>}>
      <div className="set-form" ref={form} onKeyDown={(e) => { if (e.key === "Enter" && ready) void pair(); }}>
        <p>Use a model on another computer of yours to check what agents say. The computer runs a model server, such as LM Studio or llama.cpp, that asks for a key.</p>
        <TextField label="Address" mono placeholder="192.168.1.20:1234" value={address} onChange={setAddress} />
        <TextField label="Key" mono type="password" value={key} onChange={setKey} />
        {error && <p className="set-error" role="alert">{error}</p>}
      </div>
    </Sheet>
  );
}

/** Who lists the claims in an agent's last message. Saved by choosing, for this Mac. */
function ClaimCheck({ reviewer }: { reviewer: Values["reviewer"] }) {
  const [chosen, setChosen] = useState<ReviewerSource | { kind: "none" }>(reviewer?.source ?? { kind: "none" });
  const [found, setFound] = useState<ReviewerSource[]>([]);
  const [cap, setCap] = useState(reviewer?.plan_cap ?? 0);
  const [error, setError] = useState("");
  const [pairing, setPairing] = useState(false);
  const picked = useRef(false);
  // probes the model servers, which can take a while: the saved choice shows before it answers
  const look = () => void Promise.resolve(reviewerSources("")).then((r) => r && setFound(r.sources), () => {});
  useEffect(() => {
    // Settings read its values once, so ask again: the choice may have changed since (here or in Review)
    void Promise.resolve(getSettings()).then((v) => {
      if (!v?.reviewer || picked.current) return;
      setChosen(v.reviewer.source);
      setCap(v.reviewer.plan_cap);
    }, () => {});
    look();
  }, []);
  // a saved source that isn't running now stays listed
  const listed = chosen.kind === "none" || found.some((s) => sourceKey(s) === sourceKey(chosen)) ? found : [chosen, ...found];
  const choose = async (value: string) => {
    const source = listed.find((s) => sourceKey(s) === value) ?? { kind: "none" as const };
    picked.current = true;
    setError("");
    try {
      await reviewerChoose("", source);
      setChosen(source);
    } catch (e) {
      setError(errorText(e));
    }
  };
  return (
    <>
      <Row title="Check what agents say" sub={<>
        A model lists each claim in an agent’s last message, and Assieme checks it against the agent’s steps.
        <div><TextAction size="sm" align="start" onClick={() => setPairing(true)}>Pair a computer…</TextAction></div></>}>
        <Dropdown size="inline" label="Check what agents say" value={sourceKey(chosen)} onChange={(v) => void choose(v)}
          options={[...listed.map((s) => {
            const [label, detail] = sourceText(s, cap);
            const twice = listed.filter((x) => sourceText(x, cap)[0] === label).length > 1; // only then is the model needed
            return { value: sourceKey(s), label, detail: twice ? detail : undefined };
          }), { value: "none", label: "Off" }]} />
      </Row>
      {error && <p className="set-error">{error}</p>}
      {pairing && <PairComputer onClose={() => setPairing(false)}
        onUsed={(model) => { picked.current = true; setError(""); setChosen({ kind: "paired", model }); look(); }} />}
    </>
  );
}

export function Privacy({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const [clearing, setClearing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const keeps: [string, string, React.ReactNode?][] = [
    ["Activity: last 30 days", "Which agent, what was done and why, your answers to agents’ questions and the titles of their tasks. Not what your agents said or asked. Older entries are removed.",
      <Key key="clear" size="sm" onClick={() => setClearing(true)}>Clear activity…</Key>],
    ["Agent logs", "What Claude Code and Codex agents report as they work: commands, errors and closing messages, used to spot a stuck agent. They stay on this Mac, in ~/.local/state/assieme. Up to 100 MB; the oldest are removed first.",
      <Key key="logs" size="sm" onClick={() => setDeleting(true)}>Delete logs…</Key>],
    ["Messages with no new work", "Held as written until delivered, then removed."],
    ["Suggested answers", "Assieme keeps them in memory for 1 day. Claude Code or Codex logs the question and its paragraph as it logs any session."],
    ["Agent reports and drafts", "What an agent reported when it was blocked, until it continues. A team drafted in another app (Claude, ChatGPT or a Claude Code session), until it opens in New team."],
    ["Use Assieme from other apps", "Once connected, those apps can read your agents’ terminals when asked. What they read goes wherever they normally send your work."],
  ];
  return (
    <>
      <Head title="Privacy">Assieme runs on this Mac and has no server of its own. It reads the logs Claude Code and Codex already save. Suggested answers go through your own Claude Code or Codex, so your agent’s question and the paragraph around it go wherever those normally send your work.</Head>
      <div className="set-list">
        <Row title="Show commands in full" sub="When off, you see only program and file names. Commands can hold secrets.">
          <Toggle label="Show commands in full" checked={values.show_commands} onChange={(on) => set("show_commands", on)} />
        </Row>
        <ClaimCheck reviewer={values.reviewer} />
      </div>
      <div className="set-block flush">
        <div className="set-sub small"><h2>What Assieme keeps</h2></div>
        <div className="set-list">
          {keeps.map(([title, sub, action]) => <Row key={title} title={title} sub={sub}>{action}</Row>)}
        </div>
      </div>
      {clearing && <ClearActivity onClose={() => setClearing(false)} />}
      {deleting && (
        <Ask title="Delete agent logs?" action="Delete logs" keep="Keep them" run={logsClear} onClose={() => setDeleting(false)}>
          <p className="set-empty">This removes what your agents reported to Assieme as they worked. It can’t be undone. The logs Claude Code and Codex save themselves stay.</p>
        </Ask>
      )}
    </>
  );
}
