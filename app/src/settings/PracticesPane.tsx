import { useEffect, useState } from "react";
import ImproveTeam from "../ImproveTeam";
import { ruleCount } from "../Practices";
import { teamPresets, type Practices, type Settings as Values } from "../bridge";
import { errorText } from "../format";
import { Key, Spinner, TextAction, Toggle } from "../ui";
import { useKept } from "../useKept";
import { Head, Row } from "./parts";

/** Team rules: a switch per group and per rule, the Always on card beside them, the presets for bigger teams. */
export function PracticesPane({ values, set, onValues }: { values: Values; set: (k: string, v: unknown) => void; onValues: (v: Values) => void }) {
  const [practices, setPractices] = useKept<Practices>("practices");
  const [open, setOpen] = useState<string | null>(practices?.groups[0]?.id ?? null);
  const [improving, setImproving] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    void teamPresets().then((p) => { setPractices(p.practices); if (!practices) setOpen(p.practices.groups[0]?.id ?? null); }).catch((e) => setError(errorText(e)));
  }, []);
  const waiting = values.practices_pending ?? 0;
  const change = (key: string, on: boolean) => set(`practices.${key}`, on);
  return (
    <>
      <Head title="Team rules" extra={waiting > 0 && (
        <div className="set-waiting"><Spinner kind="pending" label={null} />
          <span>Waiting: {waiting === 1 ? "1 agent gets" : `${waiting} agents get`} your latest change at {waiting === 1 ? "its" : "their"} next task</span></div>
      )}>Rules from teams that ran for weeks. New teams start with all of them; turn any off here. Changes reach each agent at its next task.</Head>
      {error && <p className="set-error">{error}</p>}
      {!practices && !error && <p className="set-empty">Loading the rules…</p>}
      {practices && (
        <>
          <div className="settings-rules-layout">
            <div className="set-list">
              {practices.groups.map((g) => {
                const isOpen = open === g.id;
                const groupOn = values.practices[g.id] !== false;
                return (
                  <div key={g.id} className={`rule-group${isOpen ? "" : " closed"}`}>
                    <Row title={<span className="group-title">{g.title}{!isOpen && <TextAction size="sm" aria-label={`${g.title}: each rule`} aria-expanded={false} onClick={() => setOpen(g.id)}>{`Show ${ruleCount(g.rules.length)}`}</TextAction>}</span>}
                      sub={isOpen ? <>{g.detail}<span className="set-note">Each rule below turns on or off on its own.</span></> : g.summary}>
                      <Toggle label={g.title} checked={groupOn} onChange={(on) => change(g.id, on)} />
                    </Row>
                    {isOpen && g.rules.map((r) => (
                      <div className="rule-nested" key={r.id}>
                        <div className="set-text">
                          <b>{r.title}</b>
                          <div>{r.detail}</div>
                          {r.note && <div className="set-note">{r.note}</div>}
                        </div>
                        <Toggle label={r.title} checked={groupOn && values.practices[r.id] !== false} disabled={!groupOn} onChange={(on) => change(r.id, on)} />
                      </div>
                    ))}
                  </div>
                );
              })}
            </div>
            <aside className="always-card" aria-label="Always on">
              <h2>Always on</h2>
              <p>Built into how Assieme runs every team. They can’t be turned off.</p>
              <ul>{practices.basics.map((b) => <li key={b.title}>{b.title.endsWith(".") ? b.title : `${b.title}.`}</li>)}</ul>
            </aside>
          </div>
          {practices.bigger.length > 0 && (
            <div className="set-block">
              <span className="set-small-label">For bigger teams: these add agents to the next team you start</span>
              <div className="set-list">
                {practices.bigger.map((b) => (
                  <Row key={b.id} title={b.title} sub={b.summary}>
                    <Toggle label={b.title} checked={values.practices[b.id] === true} onChange={(on) => change(b.id, on)} />
                  </Row>
                ))}
              </div>
            </div>
          )}
          <div className="set-foot">
            <span className="grow">To check a team you started outside Assieme, compare it with these rules and apply what’s missing.</span>
            <Key size="sm" onClick={() => setImproving(true)}>Improve a team…</Key>
          </div>
        </>
      )}
      {improving && <ImproveTeam onClose={() => setImproving(false)} outside={values.show_found_teams === true} onValues={onValues} />}
    </>
  );
}
