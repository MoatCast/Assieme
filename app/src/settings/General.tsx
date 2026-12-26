import { useEffect, useState } from "react";
import PhoneGuide from "../PhoneGuide";
import { assistantsInstall, assistantsRemove, assistantsStatus, cliInstall, cliRemove, cliStatus, keepAwake, openLink, serviceInstall, serviceRunning, setTeamDefaults, type AssistantApp, type Assistants, type CliStatus, type Settings as Values } from "../bridge";
import { readyCheck, type ReadyRow } from "../ReadyCheck";
import { limitOptions } from "../Schedules";
import { clock, errorText } from "../format";
import { REPORT } from "../links";
import { CheckRow, Dropdown, Key, Segmented, StatusMark, TextAction, Toggle } from "../ui";
import { setMusicianMode, useMusicianMode, type MusicianMode } from "../musicianMode";
import { openWhatsNew, updateCheck, updateRestart, useUpdateState } from "../updates";
import { Head, Row } from "./parts";

function YourAssistants({ onValues }: { onValues: (v: Values) => void }) {
  const [got, setGot] = useState<Assistants | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [outdated, setOutdated] = useState(false); // the app is newer than the background service
  const run = async (call: () => Promise<Assistants>) => {
    setBusy(true);
    try {
      const a = await call();
      setGot(a);
      setOutdated(false);
      setError("");
    } catch (e) {
      if (/no method/.test(String(e))) setOutdated(true);
      else setError(String(e));
    }
    setBusy(false);
  };
  useEffect(() => { void run(assistantsStatus); }, []);
  const update = async () => {
    setBusy(true);
    setError("");
    try {
      await serviceInstall();
      for (let tries = 0; tries < 20; tries++) { // the service takes a moment to come back
        try {
          setGot(await assistantsStatus());
          setOutdated(false);
          setBusy(false);
          return;
        } catch {
          await new Promise((done) => setTimeout(done, 500));
        }
      }
      setError("The background service didn’t come back. Try again in a moment.");
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };
  const [guide, setGuide] = useState(false);
  const apps = got?.apps ?? [];
  const sub = outdated ? "The background service is out of date, so it can’t add Assieme to your assistants yet. Your agents keep running while it updates."
    : "Assieme in the apps you already use: they see your teams, design new ones and run them. Steering needs no approval. Spending, merging and permanent changes ask you first, unless Claude Code is in auto mode.";
  return (
    <div className="assistants" id="set-apps" tabIndex={-1} role="group" aria-label="Use Assieme from other apps">
      <Row title="Use Assieme from other apps" sub={sub}>
        {outdated && <Key kind="primary" size="sm" disabled={busy} onClick={update}>Update it</Key>}
      </Row>
      {!outdated && apps.length > 0 && (
        <ul className="assistant-apps">
          {apps.map((a: AssistantApp) => (
            <li key={a.app}>
              <div className="assistant-app">
                <span>{a.label} <span className="kind">{a.kind}</span></span>
                {a.problem && <span className="problem">{a.problem}</span>}
              </div>
              {!a.available ? <span className="absent">Not on this Mac</span>
                : a.installed ? (
                  <>
                    <span className="state"><StatusMark state="done" />Installed</span>
                    {a.outdated && (
                      <Key size="sm" disabled={busy} aria-label={`Install Assieme in ${a.label} again`}
                        onClick={() => run(() => assistantsInstall(a.app))}>Install</Key>
                    )}
                    <TextAction size="sm" disabled={busy} aria-label={`Remove Assieme from ${a.label}`}
                      onClick={() => run(() => assistantsRemove(a.app))}>Remove</TextAction>
                  </>
                ) : (
                  <Key size="sm" disabled={busy} aria-label={`Install Assieme in ${a.label}`} onClick={() => run(() => assistantsInstall(a.app))}>Install</Key>
                )}
            </li>
          ))}
        </ul>
      )}
      {!outdated && (
        <div className="assistant-phone">
          <span>Use your session from your phone, while this Mac is awake and online.</span>
          <TextAction size="sm" onClick={() => setGuide(true)}>How it works…</TextAction>
        </div>
      )}
      {error && <p className="set-error">{error}</p>}
      {guide && <PhoneGuide apps={apps} onValues={onValues} onClose={() => setGuide(false)} />}
    </div>
  );
}

/** Paper "Settings: General", row "Command line tools". */
function CommandLineTools() {
  const [got, setGot] = useState<CliStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = async (call: () => Promise<CliStatus>) => {
    setBusy(true);
    try {
      setGot(await call());
      setError("");
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };
  useEffect(() => { void run(cliStatus); }, []);
  return (
    <>
      <Row title="Command line tools" sub={<>Run <span className="set-code">assieme</span> in Terminal, for scripts and one-off commands. Installing adds it to your PATH.</>}>
        {got?.state === "installed" ? (
          <>
            <span className="state"><StatusMark state="done" />Installed</span>
            <TextAction size="sm" disabled={busy} aria-label="Remove the command line tools" onClick={() => run(cliRemove)}>Remove</TextAction>
          </>
        ) : got && (
          <Key size="sm" disabled={busy} onClick={() => run(cliInstall)}>{got.state === "moved" ? "Reinstall" : "Install"}</Key>
        )}
      </Row>
      {error && <p className="set-error">{error}</p>}
    </>
  );
}

/** Ready check: look again at the developer tools, the coding agents and the projects. */
function ReadyCheckRow() {
  const [rows, setRows] = useState<ReadyRow[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = async () => {
    setBusy(true);
    setError("");
    try {
      setRows((await readyCheck()).rows);
    } catch (e) {
      setError(errorText(e));
    }
    setBusy(false);
  };
  return (
    <>
      <Row title="Ready check" sub="Check again which coding agents are installed and signed in on this Mac.">
        <Key size="sm" disabled={busy} onClick={run}>{busy ? "Checking…" : "Run ready check"}</Key>
      </Row>
      {rows && (
        <div className="ready-rows">
          {rows.map((r) => <CheckRow key={r.id} state={r.state === "ok" ? "done" : r.state === "bad" ? "failed" : r.id === "projects" ? "pending" : "warn"} detail={r.detail || undefined}>{r.text}</CheckRow>)}
        </div>
      )}
      {error && <p className="set-error">{error}</p>}
    </>
  );
}

/** Paper "Settings: General", Appearance: the look (Dark only for now) and the pixel musicians. */
function Appearance() {
  const musicians = useMusicianMode();
  return (
    <div className="appearance">
      <Row title="Appearance" sub="How Assieme looks on this Mac. Changes show at once." />
      <div className="set-choice">
        <div className="set-text"><span>Look</span><span>Dark is the only look for now. Light comes in a later release.</span></div>
        <Segmented size="sm" label="Look" value="dark" onChange={() => {}}
          options={[{ value: "dark", label: "Dark" }, { value: "light", label: "Light", disabled: true }]} />
      </div>
      <div className="set-choice">
        <div className="set-text"><span>Musicians</span><span>The pixel musicians beside each agent and in the menu bar panel.</span></div>
        <Segmented<MusicianMode> size="sm" label="Musicians" value={musicians} onChange={setMusicianMode}
          options={[{ value: "animated", label: "Animated" }, { value: "still", label: "Still" }, { value: "off", label: "Off" }]} />
      </div>
    </div>
  );
}

/** Paper "Settings: General", the version row: checks by itself every hour, so the key only asks sooner. */
function Version() {
  const u = useUpdateState();
  const [error, setError] = useState("");
  if (!u) return null;
  const checking = u.state === "checking";
  const checkedAt = u.checked_at ? clock(new Date(u.checked_at)) : "";
  const sub = checking ? "Checking for updates…"
    : u.state === "ready" ? `${u.version} is downloaded. Your agents keep running while Assieme restarts.`
      : u.state === "downloading" ? `Downloading ${u.version}…`
        : u.state === "failed" ? (u.error || "Couldn’t check for updates. Assieme tries again within the hour.")
          : `Updates download by themselves.${checkedAt ? ` Checked at ${checkedAt}.` : ""}`;
  const run = (call: () => Promise<unknown>) => call().then(() => setError(""), (e) => setError(errorText(e)));
  return (
    <>
      <Row title={`Assieme ${u.current}`} sub={sub}>
        <TextAction size="sm" onClick={() => void openLink(REPORT)}>Report a problem</TextAction>
        <TextAction size="sm" onClick={openWhatsNew}>What’s new</TextAction>
        {u.state === "ready" ? <Key size="sm" onClick={() => run(updateRestart)}>Restart to update</Key>
          : <Key size="sm" disabled={checking || u.state === "downloading"} onClick={() => run(updateCheck)}>Check for updates</Key>}
      </Row>
      {error && <p className="set-error">{error}</p>}
    </>
  );
}

export function General({ values, onValues }: { values: Values | null; onValues: (v: Values) => void }) {
  const [running, setRunning] = useState<boolean | null>(null);
  const [error, setError] = useState("");
  const check = () => serviceRunning().then(setRunning).catch(() => setRunning(false));
  useEffect(() => { void check(); }, []);
  const start = async () => {
    try {
      await serviceInstall();
      setError("");
    } catch (e) {
      setError(String(e));
    }
    void check();
  };
  const awake = async (on: boolean) => {
    try {
      onValues(await keepAwake(on));
      setError("");
    } catch (e) {
      setError(errorText(e));
    }
  };
  const dailyLimit = async (limit: string) => {
    try {
      onValues(await setTeamDefaults({ agent: null, model: null, level: null, container: false, ...values?.defaults, daily_limit: limit ? Number(limit) : null }));
      setError("");
    } catch (e) {
      setError(errorText(e));
    }
  };
  const limit = String(values?.defaults?.daily_limit || "");
  return (
    <>
      <Head title="General">How Assieme runs on this Mac. Agents and scheduled runs keep working when you close this window, while Assieme stays in the menu bar. They stop only when you quit Assieme.</Head>
      <div className="set-list">
        <Row title="Background service" sub={running === false ? "Your agents keep running, but no fixes or notifications reach you until it runs again." : "Watches your agents and carries out fixes while Assieme is open, menu bar included."}>
          {running !== null && <span className={running ? "state" : "state bad"}><StatusMark state={running ? "done" : "failed"} />{running ? "Running" : "Stopped"}</span>}
          {running === false && <Key kind="primary" size="sm" onClick={start}>Start it</Key>}
        </Row>
        <ReadyCheckRow />
        <CommandLineTools />
        <Row title="Keep this Mac awake while agents run" sub="So agents and your phone session keep going on power. The display can still sleep.">
          <Toggle label="Keep this Mac awake while agents run" checked={values?.keep_awake === true} disabled={!values} onChange={awake} />
        </Row>
        <Row title="Daily limit" sub="How many tokens each new team can use in a day. At the limit, its agents pause until midnight.">
          <Dropdown size="inline" label="Daily limit" value={limit} onChange={dailyLimit} options={limitOptions(limit)} disabled={!values} />
        </Row>
        <Appearance />
        <YourAssistants onValues={onValues} />
        <Version />
      </div>
      {error && <p className="set-error">{error}</p>}
    </>
  );
}
