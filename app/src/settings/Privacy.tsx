import { useEffect, useRef, useState } from "react";
import { activityClear, activityList, getSettings, logsClear, reviewerChoose, reviewerPair, reviewerSources, type ReviewerSource,
  type Settings as Values } from "../bridge";
import { sourceText } from "../EvidenceNote";
import { errorText } from "../format";
import { Dropdown, InlineNote, Key, MenuItem, Sheet, TextField, Toggle } from "../ui";
import { Ask, Group, Head, MESSAGE_ICON, Row, Section, WINDOW_ICON } from "./parts";

const SUGGEST_ICON = "M22 17a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.7.7 0 0 1 2 21.286V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2zM16 14v-1a2 2 0 0 0-2-2H8M11 8l-3 3 3 3";
const HISTORY_ICON = "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5M12 7v5l4 2";
const LOGS_ICON = "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2zM14 2v5a1 1 0 0 0 1 1h5M10 9H8M16 13H8M16 17H8";
const REPORTS_ICON = "M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2M12 11h4M12 16h4M8 11h.01M8 16h.01";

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
        <p className="set-empty set-ink">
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

type Chosen = ReviewerSource | { kind: "none" };

/** Who lists the claims in an agent's last message. Saved by choosing, for this Mac. */
function ClaimCheck({ reviewer, chosen, setChosen }: { reviewer: Values["reviewer"]; chosen: Chosen; setChosen: (s: Chosen) => void }) {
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
      <Row title="Check what agents say" sub="A model compares an agent’s last message with its steps.">
        <Dropdown size="inline" align="end" label="Check what agents say" value={sourceKey(chosen)} onChange={(v) => void choose(v)}
          more={<MenuItem onSelect={() => setPairing(true)}>Pair a computer…</MenuItem>}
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

/** A row of "What Assieme keeps": for how long, or how much, and the key that removes it. */
function Kept({ title, sub, icon, help, until, children }: { title: string; sub: string; icon: string; help?: string[]; until: string; children?: React.ReactNode }) {
  return (
    <Row title={title} sub={sub} icon={icon} help={help}>
      <span className="set-kept">{until}</span>
      {children}
    </Row>
  );
}

export function Privacy({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const [clearing, setClearing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [checker, setChecker] = useState<Chosen>(values.reviewer?.source ?? { kind: "none" });
  return (
    <>
      <Head title="Privacy">Assieme has no server of its own. It reads the logs Claude Code and Codex already save on this Mac.</Head>
      <Group>
        <Row title="Show commands in full" sub="Commands can hold secrets. When off, you see only program and file names.">
          <Toggle label="Show commands in full" checked={values.show_commands} onChange={(on) => set("show_commands", on)} />
        </Row>
        <ClaimCheck reviewer={values.reviewer} chosen={checker} setChosen={setChecker} />
      </Group>
      <Section title="What leaves this Mac">
        <Group>
          <Row title="Suggested answers" icon={SUGGEST_ICON} sub="An agent’s question and its paragraph go through your own Claude Code or Codex." />
          <Row title="Other apps you connect" icon={WINDOW_ICON} sub="They can read your agents’ terminals when asked, and send it where they send your work." />
          {/* a model server is on this Mac */}
          {(checker.kind === "claude" || checker.kind === "paired") && (
            <Row title="Check what agents say" icon={MESSAGE_ICON} sub={checker.kind === "claude" ? "An agent’s last message goes to your Claude plan."
              : <>An agent’s last message goes to <code>{checker.model}</code> on the computer you paired.</>} />
          )}
        </Group>
      </Section>
      <Section title="What Assieme keeps on this Mac">
        <Group>
          <Kept title="Activity" icon={HISTORY_ICON} sub="What was done, your answers and task titles. Not what agents said." until="30 days">
            <Key size="sm" aria-label="Clear activity…" onClick={() => setClearing(true)}>Clear…</Key>
          </Kept>
          <Kept title="Agent logs" icon={LOGS_ICON} sub="What agents report as they work, to spot a stuck one." until="Up to 100 MB"
            help={["Commands, errors and closing messages of Claude Code and Codex agents.", "They stay in ~/.local/state/assieme. The oldest are removed first."]}>
            <Key size="sm" aria-label="Delete agent logs…" onClick={() => setDeleting(true)}>Delete…</Key>
          </Kept>
          <Kept title="Suggested answers" icon={SUGGEST_ICON} sub="In memory only. Claude Code or Codex logs the question as in any session." until="1 day" />
          <Kept title="Messages with no new work" icon={MESSAGE_ICON} sub="Held as written." until="Until delivered" />
          <Kept title="Agent reports and drafts" icon={REPORTS_ICON} sub="What a blocked agent reported, and teams drafted in another app." until="Until used" />
        </Group>
      </Section>
      {clearing && <ClearActivity onClose={() => setClearing(false)} />}
      {deleting && (
        <Ask title="Delete agent logs?" action="Delete logs" keep="Keep them" run={logsClear} onClose={() => setDeleting(false)}>
          <p className="set-empty">This removes what your agents reported to Assieme as they worked. It can’t be undone. The logs Claude Code and Codex save themselves stay.</p>
        </Ask>
      )}
    </>
  );
}
