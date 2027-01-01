import { useEffect, useState, type KeyboardEvent } from "react";
import PhoneGuide from "../PhoneGuide";
import { appIcon, assistantsInstall, assistantsRemove, assistantsStatus, cliInstall, cliRemove, cliStatus, keepAwake, openLink, serviceInstall, serviceRunning, setTeamDefaults, type AssistantApp, type Assistants, type CliStatus, type Settings as Values } from "../bridge";
import { readyCheck, type ReadyRow } from "../ReadyCheck";
import { limitOptions } from "../Schedules";
import { TEAM_LIMITS } from "../DailyLimits";
import { MoreMenu } from "../AgentPanelMenu";
import Musician from "../Musician";
import { clock, errorText, upperFirst } from "../format";
import { REPORT } from "../links";
import { CheckRow, Dropdown, Key, MenuItem, StatusMark, TextAction, Toggle } from "../ui";
import { setMusicianMode, useMusicianMode, type MusicianMode } from "../musicianMode";
import type { Instrument } from "../instruments";
import { openWhatsNew, updateCheck, updateRestart, useUpdateState } from "../updates";
import { Ask, Group, Head, Row, Section, WINDOW_ICON } from "./parts";

const TERMINAL_ICON = "m7 11 2-2-2-2M11 13h4M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z";
const PHONE_ICON = "M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zM12 18h.01";

/** One app that can use Assieme. The Claude and ChatGPT apps show their own icon once it is read from this Mac. */
function AppRow({ a, busy, onInstall, onRemove }: { a: AssistantApp; busy: boolean; onInstall: () => void; onRemove: () => void }) {
  const [icon, setIcon] = useState<string | null>(null);
  useEffect(() => {
    if (a.app !== "claude-code") void Promise.resolve(appIcon(a.app)).then((src) => setIcon(src ?? null), () => {});
  }, [a.app]);
  const install = (label: string) => <Key size="sm" disabled={busy} aria-label={label} onClick={onInstall}>Install</Key>;
  return (
    <Row title={a.label} picture={icon ? <img className="set-app-icon" src={icon} alt="" /> : undefined}
      icon={a.app === "claude-code" ? TERMINAL_ICON : WINDOW_ICON}
      sub={<>{upperFirst(a.kind)}{a.problem && <div className="set-needs">{a.problem}</div>}</>}>
      {!a.available ? <span>Not on this Mac</span>
        : !a.installed ? install(`Install Assieme in ${a.label}`)
          : (
            <>
              <span className="state"><StatusMark state="done" />Installed</span>
              {a.outdated && install(`Install Assieme in ${a.label} again`)}
              <MoreMenu label={`More for ${a.label}`} disabled={busy}>
                <MenuItem detail="The app can no longer see or steer your teams." onSelect={onRemove}>Remove…</MenuItem>
              </MoreMenu>
            </>
          )}
    </Row>
  );
}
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
  const [removing, setRemoving] = useState<AssistantApp | null>(null);
  const apps = got?.apps ?? [];
  return (
    <Section title="Use Assieme from other apps" id="set-apps" tabIndex={-1} role="group"
      sub="Spending, merging and permanent changes ask you first, unless Claude Code is in auto mode.">
      <Group>
        {outdated ? (
          <div className="set-row">
            <div className="set-text">The background service is out of date, so it can’t add Assieme to your assistants yet. Your agents keep running while it updates.</div>
            <div className="set-end"><Key kind="primary" size="sm" disabled={busy} onClick={update}>Update it</Key></div>
          </div>
        ) : (
          <>
            {apps.map((a) => <AppRow key={a.app} a={a} busy={busy} onInstall={() => run(() => assistantsInstall(a.app))} onRemove={() => setRemoving(a)} />)}
            <Row title="Your phone" icon={PHONE_ICON} sub="Continue a session while this Mac is awake and online.">
              <TextAction size="sm" align="end" onClick={() => setGuide(true)}>How it works…</TextAction>
            </Row>
          </>
        )}
      </Group>
      {error && <p className="set-error">{error}</p>}
      {removing && (
        <Ask title={`Remove Assieme from ${removing.label}?`} action="Remove" keep="Keep it" onClose={() => setRemoving(null)}
          run={async () => setGot(await assistantsRemove(removing.app))}>
          <p className="set-empty">The app can no longer see or steer your teams.</p>
        </Ask>
      )}
      {guide && <PhoneGuide apps={apps} onValues={onValues} onClose={() => setGuide(false)} />}
    </Section>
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
      <Row title={<><code>assieme</code> in Terminal</>} sub="For scripts and one-off commands.">
        {got?.state === "installed" ? (
          <>
            <span className="state"><StatusMark state="done" />Installed</span>
            <MoreMenu label="More for the command line tools" disabled={busy}>
              <MenuItem onSelect={() => run(cliRemove)}>Remove</MenuItem>
            </MoreMenu>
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
      <Row title="Ready check" sub="Which coding agents are installed and signed in.">
        <Key size="sm" disabled={busy} onClick={run}>{busy ? "Checking…" : "Check again"}</Key>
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

const MODES: [MusicianMode, string][] = [["animated", "Animated"], ["still", "Still"], ["off", "Off"]];
const PLAYERS: [Instrument, string, string][] = [["violin", "builder-1", "Working"], ["reviewer", "reviewer", "Reading"]];

/** Paper "Settings: General", Musicians: the three choices as pictures of what each looks like. */
function Musicians() {
  const mode = useMusicianMode();
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const [next] = MODES[(MODES.findIndex(([m]) => m === mode) + step + MODES.length) % MODES.length];
    setMusicianMode(next);
    e.currentTarget.querySelector<HTMLElement>(`[data-value="${next}"]`)?.focus();
  };
  return (
    <Section title="Musicians" sub="The band beside your agents and in the menu bar.">
      <div className="set-pictures" role="radiogroup" aria-label="Musicians" onKeyDown={onKeyDown}>
        {MODES.map(([value, label]) => (
          <button key={value} type="button" role="radio" data-value={value} aria-checked={mode === value} tabIndex={mode === value ? 0 : -1}
            className="set-picture" onClick={() => setMusicianMode(value)}>
            <span className="set-preview" aria-hidden="true">
              {PLAYERS.map(([instrument, role, word]) => (
                <span key={role} className="set-player">
                  {value !== "off" && <Musician instrument={instrument} state="working" role={role} mode={value} noDot />}
                  <span><code>{role}</code><span>{word}</span></span>
                </span>
              ))}
            </span>
            <span className="set-picture-name">{label}</span>
          </button>
        ))}
      </div>
    </Section>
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
          : `${checkedAt ? `Checked at ${checkedAt}. ` : ""}Updates download by themselves.`;
  const run = (call: () => Promise<unknown>) => call().then(() => setError(""), (e) => setError(errorText(e)));
  return (
    <>
      <Row title={`Assieme ${u.current}`} sub={sub}>
        {u.state === "ready" ? <Key size="sm" onClick={() => run(updateRestart)}>Restart to update</Key>
          : <Key size="sm" disabled={checking || u.state === "downloading"} onClick={() => run(updateCheck)}>Check for updates</Key>}
        <MoreMenu label="More for Assieme">
          <MenuItem onSelect={openWhatsNew}>What’s new</MenuItem>
          <MenuItem onSelect={() => void openLink(REPORT)}>Report a problem</MenuItem>
        </MoreMenu>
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
      <Head title="General">Agents keep working when you close this window. They stop when you quit Assieme.</Head>
      {running === false && (
        <Group tone="needs">
          <Row picture={<StatusMark state="failed" />} title={<span className="set-needs">The background service is stopped.</span>}
            sub="Your agents keep running, but no fixes or notifications reach you until it runs again.">
            <Key kind="primary" size="sm" onClick={start}>Start it</Key>
          </Row>
        </Group>
      )}
      <Group>
        <Row title="Keep this Mac awake while agents run" sub="The display can still sleep.">
          <Toggle label="Keep this Mac awake while agents run" checked={values?.keep_awake === true} disabled={!values} onChange={awake} />
        </Row>
        <Row title="Daily limit for each new team" sub="At the limit, its agents pause until midnight.">
          <Dropdown size="inline" align="end" label="Daily limit for each new team" value={limit} onChange={dailyLimit}
            options={limitOptions(limit, TEAM_LIMITS)} disabled={!values} />
        </Row>
      </Group>
      {error && <p className="set-error">{error}</p>}
      <Musicians />
      <YourAssistants onValues={onValues} />
      <Section title="This Mac">
        <Group>
          <Version />
          <ReadyCheckRow />
          <CommandLineTools />
        </Group>
      </Section>
    </>
  );
}
