//! Automatic holds and fixes: tips held straight away, and what the ladder and the fixes do without the person.
use super::*;
use crate::util::lock;

pub(super) fn hold_pair(
    team_name: &str,
    t: &Value,
    now: Option<Timestamp>,
    by: &str,
    mut extra: Map<String, Value>,
) -> Value {
    let label = format!("{} to {}", text(t, "from"), text(t, "to"));
    quiet::set_pair(text(t, "from_cwd"), text(t, "to_cwd"), &label, true);
    extra.insert("pair".into(), json!([t["from_cwd"], t["to_cwd"], label]));
    let reason =
        format!("{}% of today's tokens went on these wake-ups.", (t["share"].as_f64().unwrap_or(0.0) * 100.0).round());
    live::record(live::Record {
        action: "quiet",
        agent: &label,
        reason: &reason,
        team: Some(team_name),
        by,
        now,
        extra,
        ..Default::default()
    })
}

pub(super) fn apply_tip(team_name: &str, tip_id: &str, built: &Value) -> Value {
    match objects(built, "tips").iter().find(|x| x["id"] == tip_id) {
        Some(t) => {
            hold_pair(team_name, t, None, "", Map::new());
            json!({"ok": true, "detail": ""})
        }
        None => json!({"ok": false, "detail": "This tip has changed. Take another look."}),
    }
}

/// "Ask first" for what an agent has while it runs or rests: its card waits for the person as a stuck agent's does
/// (`asks_fix`). A stuck agent and one with work waiting need the person already, and Assieme can't act on an agent it
/// can't reach.
pub(super) fn ask_first(team: &str, panes: &mut [Value], tips: &[Value], st: &Value, now: Timestamp) {
    let asks = |action: &str| st["fixes"][action] == "ask";
    let mut rows: Option<Vec<Value>> = None; // the log is read only when a fix would ask
    for p in panes {
        if needs_you(p)
            || !p["fix"]["budget"].is_null()
            || [crate::panes::EXITED, crate::panes::AT_LIMIT].iter().any(|s| p["state"] == *s)
            || p["reachable"] == false
        {
            continue;
        }
        let role = text(p, "role").to_string();
        let action = p["fix"]["buttons"].as_array().into_iter().flatten().find_map(|b| b["action"].as_str());
        if let Some(action) = action.map(String::from) {
            // as `run_automatic`: a suggestion can come sooner, the question waits until memory really is full
            if !asks(&action) || (action == "compact" && p["memory_full"] != true) {
                continue;
            }
            let answered = rows.get_or_insert_with(|| live::recent_actions(None, 500)).iter().any(|e| {
                e["team"] == team
                    && e["agent"] == role.as_str()
                    && e["action"] == action.as_str()
                    && crate::model::parse_ts(&e["at"])
                        .is_some_and(|t| (now - t).as_secs_f64() <= live::REFUSAL_WINDOW as f64)
            });
            p["asks_fix"] = json!(!answered);
        } else if asks("quiet")
            && p["fix"].is_null()
            && let Some(t) = tips.iter().find(|t| t["from"] == role.as_str())
        {
            let key = format!("tip|{}", text(t, "id"));
            if crate::panes::is_dismissed(team, &role, &key) {
                continue;
            }
            let share = (t["share"].as_f64().unwrap_or(0.0) * 100.0).round();
            let said = format!(
                "{role}’s messages to {} bring no new work: {share}% of today’s tokens went on them",
                text(t, "to")
            );
            let mut f =
                crate::panes::fix(&role, vec![crate::panes::button(&role, "hold", "Hold them", None, "")], &said, None);
            f["id"] = json!(format!("tip:{}", text(t, "id"))); // `Brain::act` holds the pair
            f["ask"] = json!("assieme");
            (p["fix"], p["key"], p["asks_fix"]) = (f, json!(key), json!(true));
        }
    }
}

/// The first tip of each team, held at once: it works from the next note, so it is judged fixed straight away.
pub(super) fn hold_automatically(views: &BTreeMap<String, Value>, now: Timestamp) -> Vec<Value> {
    let mut out = vec![];
    for (name, built) in views.iter().filter(|(_, v)| v["found"] != true) {
        // a pair the person un-held is never held again by itself (quiet::opted_out)
        let Some(t) = objects(built, "tips").into_iter().find(|x| {
            !quiet::is_quiet(text(x, "from_cwd"), text(x, "to_cwd"))
                && !quiet::opted_out(text(x, "from_cwd"), text(x, "to_cwd"))
        }) else {
            continue;
        };
        let edge = objects(built, "edges")
            .into_iter()
            .find(|e| e["from"] == t["from"] && e["to"] == t["to"])
            .unwrap_or(Value::Null);
        let what = match edge["noisy"]["per_hour"].as_i64() {
            Some(n) => format!("{n} wake-ups an hour with no work"),
            None => "Repeated wake-ups with no work".into(),
        };
        let extra = Map::from_iter([
            (
                "title".into(),
                json!(format!("Held {}'s routine notes until {} was free", text(&t, "from"), text(&t, "to"))),
            ),
            ("measured".into(), json!({"what": what, "minutes": null, "tokens": null})),
        ]);
        let e = hold_pair(name, &t, Some(now), "auto", extra);
        let of = Map::from_iter([("of".into(), e["id"].clone()), ("result".into(), json!("fixed"))]);
        let outcome = live::record(live::Record {
            action: "outcome",
            agent: text(&e, "agent"),
            team: Some(name),
            by: "auto",
            now: Some(now),
            extra: of,
            ..Default::default()
        });
        out.extend([e, outcome]);
    }
    out
}

pub(super) fn wakers(a: &Agent, alias: &BTreeMap<String, String>, now: Timestamp) -> Vec<Value> {
    let mut counts: BTreeMap<&str, i64> = BTreeMap::new();
    for (ts, sender) in &a.wakes {
        if (now - *ts).as_secs_f64() <= 3600.0 && sender != crate::model::HUMAN {
            *counts.entry(alias.get(sender).map_or(sender.as_str(), String::as_str)).or_default() += 1;
        }
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|(r, n)| (-n, *r));
    counts.into_iter().map(|(r, n)| json!({"role": r, "count": n})).collect()
}

pub(super) fn named(text: &str, alias: &BTreeMap<String, String>) -> String {
    match text.rsplit_once("Took a note from ") {
        Some((head, who)) => format!("{head}Took a note from {}", alias.get(who).map_or(who, String::as_str)),
        None => text.into(),
    }
}

pub(super) fn detail_of(
    role: &str,
    built: &Value,
    agents: &[Agent],
    roster: &BTreeMap<String, Value>,
    now: Timestamp,
    rows: &[Value],
    show_commands: bool,
) -> Value {
    let Some(p) = objects(built, "panes").into_iter().find(|x| x["role"] == role) else { return Value::Null };
    let alias = aliases(rows);
    let here = rows.iter().find(|r| r["address"] == p["address"]).and_then(|r| real(r["cwd"].as_str()));
    let matched = panes::matching(rows, agents);
    let a = matched.get(p["address"].as_str().unwrap_or_default()).or_else(|| {
        agents.iter().filter(|a| here.is_none() && a.cwd.is_some() && a.name == role).max_by_key(|a| a.last)
    });
    let memory = a.and_then(panes::memory_pct).map(|pct| json!({"pct": pct, "amber": pct > 75}));
    let asking = p["fix"]["ask"] == "permission";
    let recent = a.map_or(vec![], |a| status::recent_actions(&a.path, &a.source, show_commands, 4, asking));
    let empty_wakes: i64 =
        objects(built, "edges").iter().filter(|e| e["to"] == role).filter_map(|e| e["empty"].as_i64()).sum();
    json!({"role": role, "cli": p["agent"], "job": roster.get(role).map_or("", |r| text(r, "job")), "state": p["state"],
           "since_s": p["since_s"], "detail": p["detail"], "fix": p["fix"], "address": p["address"],
           "reachable": p["reachable"], "session": p["session"], "command": p["command"], "memory": memory,
           "recent": recent.iter().map(|(ts, t)| json!({"at": local(*ts).strftime("%H:%M").to_string(), "text": named(t, &alias)})).collect::<Vec<_>>(),
           "wakers": a.map_or(vec![], |a| wakers(a, &alias, now)), "empty_wakes": empty_wakes})
}

/// Whether the ladder's nudges take over today's fix: while they reach an agent kind (stage arms or live, and not
/// switched back to today's rule), today's same-command nudge is the ladder's `repeat_same`. Its other nudges stay.
pub(super) fn ladder_takes(action: &str, sent: &str, kind: &str, st: &Value, stages: &Value) -> bool {
    use crate::ladder::nudge::{Stage, kind_of, stage_of};
    action == "nudge"
        && sent == live::SAME_COMMAND_NUDGE
        && settings::ladder_on(st, "nudges")
        && matches!(stage_of(stages, "nudges", Some(kind_of(kind))), Stage::Arms | Stage::Live)
}

/// Carry out the fixes switched to automatic on teams started in Assieme. Only buttons that are fixes: a question is
/// the person's to answer. One attempt per problem (`fixes::problem_key`), measured as it starts. `tokens` is
/// (team, role) -> (tokens now, tokens when the problem began).
pub(super) fn run_automatic(
    views: &BTreeMap<String, Value>,
    st: &Value,
    rt: &Runtime,
    now: Timestamp,
    tokens: &Tokens,
) -> Vec<Value> {
    let mut out = vec![];
    let _one = lock(&fixes::LOCK); // a failed try counts as the attempt too
    let mut entries = live::recent_actions(None, 500);
    let stages = crate::ladder::nudge::load_stages(&quiet::state_dir());
    for (name, built) in views {
        for p in objects(built, "panes") {
            for b in p["fix"]["buttons"].as_array().into_iter().flatten() {
                let action = text(b, "action");
                if b["kind"] != "action"
                    || b["ask"] == true // a second hang of a rerun command: the person's to decide
                    || st["fixes"][action] != "auto"
                    || (action == "compact" && p["memory_full"] != true)
                {
                    continue; // asking can come sooner; doing it without asking waits until memory really is full
                }
                if ladder_takes(action, text(b, "send"), text(&p, "agent"), st, &stages) {
                    continue;
                }
                let role = text(&p, "role");
                let started = status::parse_ts(&b["since"])
                    .unwrap_or_else(|| now - jiff::SignedDuration::from_secs(p["since_s"].as_i64().unwrap_or(0)));
                let key = fixes::problem_key(name, role, action, started);
                // since_s jitters by seconds between ticks, so a start near a minute edge may key a minute off
                if (-1..=1).any(|k| {
                    fixes::attempted(
                        &fixes::problem_key(name, role, action, started + jiff::SignedDuration::from_mins(k)),
                        &entries,
                    )
                }) {
                    continue;
                }
                let sent = text(b, "send");
                let (ok, detail) = match rt.send(text(&p, "address"), sent, 30.0) {
                    Ok(_) => (true, "sent".to_string()),
                    Err(e) if e.kind == "draft" => continue, // no try: the next tick looks again
                    Err(e) => (false, e.message.chars().take(120).collect()), // a failed fix is a row in Activity, and the others still run
                };
                let (now_t, start_t) = tokens.get(&(name.clone(), role.to_string())).copied().unwrap_or_default();
                let mut measured = fixes::measure(&p, now_t, start_t);
                if let Some(pct) = p["memory_pct"].as_i64().filter(|_| action == "compact") {
                    measured["memory_pct"] = json!(pct);
                }
                if let Some(times) = fixes::refused_times(sent) {
                    measured["times"] = json!(times);
                }
                let mut extra = Map::from_iter([
                    ("problem".into(), json!(key)),
                    ("refused".into(), json!(fixes::refused_command(sent))),
                    ("measured".into(), measured),
                    ("check_until".into(), json!(fixes::check_until(now))),
                ]);
                if action == "nudge" {
                    extra.insert("sent".into(), json!(sent)); // a nudge's words are the same for every agent; a tell's can name a refused command
                }
                if let Some(t) = b["title"].as_str() {
                    extra.insert("title".into(), json!(t)); // the Activity line: "Told builder-2 to stop and rerun …"
                }
                extra.extend(b["extra"].as_object().cloned().unwrap_or_default());
                let reason = text(&p["fix"], "text");
                let entry = live::record(live::Record {
                    action,
                    agent: role,
                    reason,
                    failed: !ok,
                    detail: &detail,
                    team: Some(name),
                    by: "auto",
                    address: p["address"].as_str(),
                    now: Some(now),
                    extra,
                    ..Default::default()
                });
                entries.push(entry.clone());
                out.push(entry);
            }
        }
    }
    out
}

/// A row in Activity for a problem whose fix is Off (Settings › Fixes), unless it was listed since `after`.
fn left_alone(
    team_name: &str,
    agent: &str,
    fix: &str,
    title: String,
    problem: &str,
    after: Timestamp,
    now: Timestamp,
) -> Option<Value> {
    let listed = live::recent_actions(None, 500).iter().any(|e| {
        e["action"] == "off"
            && e["team"] == team_name
            && e["agent"] == agent
            && e["fix"] == fix
            && status::parse_ts(&e["at"]).is_some_and(|t| t >= after)
    });
    (!listed).then(|| {
        live::record(live::Record {
            action: "off",
            agent,
            reason: &format!("{problem}. This fix is Off in Settings › Fixes."),
            team: Some(team_name),
            by: "auto",
            now: Some(now),
            extra: Map::from_iter([("title".into(), json!(title)), ("fix".into(), json!(fix))]),
            ..Default::default()
        })
    })
}

/// Lists each problem whose fix is Off: once while it lasts, and at most once an hour for each agent and fix.
pub(super) fn list_off(views: &BTreeMap<String, Value>, now: Timestamp) -> Vec<Value> {
    let mut out = vec![];
    for (name, built) in views {
        for p in objects(built, "panes") {
            let started = now - jiff::SignedDuration::from_secs(p["since_s"].as_i64().unwrap_or(0) + 60); // it jitters
            let after = started.min(now - jiff::SignedDuration::from_hours(1));
            for x in objects(&p, "off") {
                let (fix, role) = (text(&x, "action"), text(&p, "role"));
                if fix == "compact" && p["memory_full"] != true {
                    continue; // as for the automatic fix
                }
                let what = match fix {
                    "compact" => "memory full",
                    "tell" => "a refused command",
                    _ => "no progress",
                };
                let title = format!("Left {role} as it was: {what}");
                out.extend(left_alone(name, role, fix, title, text(&x, "text"), after, now));
            }
        }
    }
    out
}

/// Lists each pair whose messages `hold_automatically` would hold, once a day, while that fix is Off.
pub(super) fn list_off_pairs(views: &BTreeMap<String, Value>, now: Timestamp) -> Vec<Value> {
    let mut out = vec![];
    for (name, built) in views.iter().filter(|(_, v)| v["found"] != true) {
        for t in objects(built, "tips") {
            let (from, to) = (text(&t, "from"), text(&t, "to"));
            if quiet::is_quiet(text(&t, "from_cwd"), text(&t, "to_cwd")) {
                continue;
            }
            let title = format!("Left {from}’s messages to {to} as they were: no new work");
            let problem = format!("{from} keeps waking {to}, which then has no work to do");
            let day = now - jiff::SignedDuration::from_hours(24);
            out.extend(left_alone(name, &format!("{from} to {to}"), "quiet", title, &problem, day, now));
        }
    }
    out
}

impl Brain {
    /// Each tick: tells the ladder which terminals are Assieme agents, then acts on what it decided. Every act names
    /// a session; it is resolved to the terminal whose gate hook ran with that session, never to a folder's guess. An
    /// act with no Assieme terminal is refused back to the ladder, which logs why.
    pub(super) fn act_on_nudges(&self, st: &Value, now: Timestamp) {
        use crate::gate::Pending;
        use crate::ladder::nudge::Act;
        let Some((gate, outbox)) = &self.nudges else { return };
        let terminals: BTreeMap<String, (String, String)> = self
            .assieme_rows(None)
            .iter()
            .filter(|r| r["state"] == "live")
            .map(|r| {
                (
                    text(r, "address").to_string(),
                    (text(&r["labels"], team::TEAM).into(), text(&r["labels"], team::ROLE).into()),
                )
            })
            .collect();
        outbox.set_terminals(terminals.clone());
        let on = settings::ladder_on(st, "nudges");
        gate.set_off(!on);
        let mut hinted = lock(&self.hinted);
        for act in outbox.take() {
            let (session, id) = match &act {
                Act::Hint { session, id, .. }
                | Act::Hold { session, id, .. }
                | Act::Deny { session, id, .. }
                | Act::Lift { session, id }
                | Act::Failed { session, id, .. } => (session.clone(), id.clone()),
            };
            // a lift only clears the gate: applied with the switch off too, or an old deny answers once it is back on
            if let Act::Lift { .. } = act {
                gate.remove(&session, &id);
                continue;
            }
            if !on {
                outbox.refuse(&id, "today");
                continue;
            }
            let found = gate.terminal_of(&session).and_then(|t| Some((terminals.get(&t)?.clone(), t)));
            let Some(((team_name, role), terminal)) = found else {
                outbox.refuse(&id, "not ours");
                continue;
            };
            match act {
                Act::Hint { text, detector, arm, .. } => {
                    if fixes::nudged(&team_name, &role, &detector) {
                        outbox.refuse(&id, "nudged_before");
                        continue;
                    }
                    let arm =
                        serde_json::to_value(arm).ok().and_then(|a| a.as_str().map(String::from)).unwrap_or_default();
                    hinted.insert(id.clone(), [team_name, role, terminal.clone(), arm, detector, text.clone()]);
                    gate.put(&session, Pending::Hint { text, id, terminal });
                }
                Act::Hold { detector, .. } if fixes::nudged(&team_name, &role, &detector) => {
                    outbox.refuse(&id, "nudged_before");
                }
                Act::Deny { commands, reason, shadow, .. } => {
                    gate.put(&session, Pending::Deny { commands, reason, id, terminal, shadow });
                }
                Act::Failed { detector, .. } => {
                    if fixes::keep_failed_nudge(&team_name, &role, &detector, &id, now) {
                        let measured = json!({"pattern": detector});
                        fixes::request_pause(&team_name, &role, &terminal, Some(&session), &id, &measured, now, None);
                    }
                }
                Act::Hold { .. } | Act::Lift { .. } => {}
            }
        }
        for (id, at) in gate.to_record() {
            let Some([team_name, role, address, arm, detector, text]) = hinted.remove(&id) else { continue };
            let extra = Map::from_iter([
                ("route".into(), json!("hook")),
                ("arm".into(), json!(arm)),
                ("pattern".into(), json!(detector)),
                ("sent".into(), json!(text)),
                ("nudge_id".into(), json!(id)),
            ]);
            // no `problem` or `check_until`: `fixes::check_outcomes` never judges a ladder nudge, the ladder does
            live::record(live::Record {
                action: "nudge",
                agent: &role,
                reason: crate::ladder::nudge::reason(&detector),
                team: Some(&team_name),
                by: "auto",
                address: Some(&address),
                now: Some(at),
                extra,
                ..Default::default()
            });
        }
        // a hint no longer waiting at the gate was dropped undelivered: its row is never written
        hinted.retain(|id, _| gate.waiting(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{ENV, FakeCore, Temp};

    #[test]
    fn an_automatic_nudge_is_dropped_and_not_counted() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let sock = tmp.0.join("core.sock");
        let core = FakeCore::start(&sock, Default::default());
        let rt = Runtime::new("t", Some(sock));
        let pane = json!({"role": "dev", "agent": "claude", "address": "t7", "since_s": 600, "fix": {"text": "Stuck.",
            "buttons": [{"id": "b", "kind": "action", "action": "tell", "send": "Try another way"}]}});
        let views = BTreeMap::from([("shop".to_string(), json!({"panes": [pane]}))]);
        let tick =
            || run_automatic(&views, &json!({"fixes": {"tell": "auto"}}), &rt, status::now_utc(), &Tokens::new());

        core.refuse("terminal.send", "draft", assieme_core::input::DRAFT);
        assert!(tick().is_empty());
        assert!(live::recent_actions(None, 9).is_empty(), "no row in Activity");
        assert!(quiet::draft_notes("t", "t7").is_empty(), "never held: the problem may be over by then");
        core.answer("terminal.send", json!({}));
        assert_eq!(tick().len(), 1, "the next tick tries again");
        assert_eq!(core.calls("terminal.send").len(), 2);

        // a working agent's `since_s` starts again at each line of its log: the finding's own start names the problem
        let later = |since_s: i64| {
            let pane = json!({"role": "qa", "agent": "claude", "address": "t8", "since_s": since_s, "fix": {"text": "Loop.",
                "buttons": [{"id": "b", "kind": "action", "action": "tell", "send": "Try another way",
                             "since": "2026-12-22T00:00:30Z"}]}});
            let views = BTreeMap::from([("shop".to_string(), json!({"panes": [pane]}))]);
            run_automatic(&views, &json!({"fixes": {"tell": "auto"}}), &rt, status::now_utc(), &Tokens::new()).len()
        };
        assert_eq!((later(600), later(5)), (1, 0), "said once");
    }

    /// One automatic fix by `action`, with `extra` on the pane: its row's `measured`.
    fn measured(action: &str, send: &str, extra: Value) -> Value {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let sock = tmp.0.join("core.sock");
        let core = FakeCore::start(&sock, Default::default());
        core.answer("terminal.send", json!({}));
        let mut pane = json!({"role": "dev", "agent": "claude", "address": "t7", "since_s": 600, "fix": {"text": "x",
            "buttons": [{"id": "b", "kind": "action", "action": action, "send": send}]}});
        pane.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let views = BTreeMap::from([("shop".to_string(), json!({"panes": [pane]}))]);
        let st = json!({"fixes": {action: "auto"}});
        run_automatic(&views, &st, &Runtime::new("t", Some(sock)), status::now_utc(), &Tokens::new());
        crate::activity::list_rows(Some("shop"), "auto", None, None)["rows"][0]["measured"].clone()
    }

    #[test]
    fn a_compact_row_keeps_the_memory_share() {
        let full = json!({"memory_full": true, "memory_pct": 88});
        assert_eq!(measured("compact", "/compact", full.clone())["memory_pct"], 88);
        assert!(measured("tell", "Try another way", full).get("memory_pct").is_none(), "not what this fix is about");
    }

    #[test]
    fn a_refused_command_row_keeps_its_count() {
        let sent = "assieme: `git push` has been refused 3 times by a rule. Do not retry it.";
        assert_eq!(measured("tell", sent, json!({}))["times"], 3);
        assert!(measured("tell", "Try another way", json!({})).get("times").is_none());
    }

    /// Settings › Fixes › Ask first: "Assieme asks you before it acts". What an agent that still runs has is asked too,
    /// until the person answered; a fix that runs by itself never asks.
    #[test]
    fn a_fix_that_asks_first_needs_the_person() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let now = status::now_utc();
        let pane = |state: &str, action: &str, full: bool| {
            let mut b = crate::panes::button("dev", "action", "Do it", Some("x"), "");
            b["action"] = json!(action);
            json!({"role": "dev", "state": state, "key": format!("{state}|1"), "memory_full": full,
                   "fix": crate::panes::fix("dev", vec![b], "dev needs it", None)})
        };
        let quiet_one = json!({"role": "dev", "state": "idle", "key": "idle|1", "fix": null});
        let tips =
            [json!({"id": "dev>lead", "from": "dev", "to": "lead", "share": 0.4, "from_cwd": "/a", "to_cwd": "/b"})];
        let ask = |p: Value, mode: &str| {
            let st = json!({"fixes": {"compact": mode, "tell": mode, "quiet": mode}});
            let mut panes = [p];
            ask_first("shop", &mut panes, &tips, &st, now);
            let [p] = panes;
            (needs_you(&p), p)
        };
        assert!(ask(pane("working", "tell", false), "ask").0);
        assert!(ask(pane("idle", "compact", true), "ask").0);
        assert!(!ask(pane("idle", "compact", false), "ask").0, "its memory isn't full yet");
        assert!(!ask(pane("working", "tell", false), "auto").0 && !ask(quiet_one.clone(), "auto").0);
        let mut far = pane("working", "tell", false);
        far["reachable"] = json!(false);
        assert!(!ask(far, "ask").0, "Assieme can't act on it");

        let (needs, held) = ask(quiet_one.clone(), "ask");
        assert!(needs, "{held}");
        assert_eq!(
            (&held["fix"]["id"], &held["fix"]["buttons"][0]["label"]),
            (&json!("tip:dev>lead"), &json!("Hold them"))
        );
        assert_eq!(held["fix"]["text"], "dev’s messages to lead bring no new work: 40% of today’s tokens went on them");

        // "Not a problem" closes it, and so does the answer
        crate::panes::dismiss("shop", "dev", text(&held, "key"), None, None);
        assert!(!ask(quiet_one, "ask").0);
        live::record(live::Record { action: "tell", agent: "dev", team: Some("shop"), ..Default::default() });
        assert!(!ask(pane("working", "tell", false), "ask").0, "told a moment ago");
        assert!(ask(pane("idle", "compact", true), "ask").0, "another problem");
    }

    /// Settings › Fixes › Off: "Assieme does not act; it lists the problem in Activity".
    #[test]
    fn a_problem_whose_fix_is_off_is_listed_once() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let now = status::now_utc();
        let pane = |since: i64, full: bool| {
            json!({"role": "dev", "address": "t7", "since_s": since, "fix": null, "memory_full": full, "off": [
                {"action": "nudge", "text": "dev is stuck: silent 25 min"}, {"action": "compact", "text": "dev holds 160K tokens"}]})
        };
        let look = |since: i64, full: bool, min: i64| {
            let views = BTreeMap::from([("shop".to_string(), json!({"panes": [pane(since, full)]}))]);
            list_off(&views, now + jiff::SignedDuration::from_mins(min))
        };
        let rows = look(1500, false, 0);
        assert_eq!(rows.len(), 1, "memory isn't full yet");
        assert_eq!(
            (&rows[0]["action"], &rows[0]["by"], &rows[0]["agent"]),
            (&json!("off"), &json!("auto"), &json!("dev"))
        );
        assert_eq!(rows[0]["title"], "Left dev as it was: no progress");
        assert_eq!(rows[0]["reason"], "dev is stuck: silent 25 min. This fix is Off in Settings › Fixes.");
        assert_eq!(look(1500, true, 1).len(), 1, "memory is another problem");
        assert!(look(1500 + 90 * 60, true, 90).is_empty(), "the same problems, still there");
        assert!(look(60, true, 30).is_empty(), "a new one within the hour adds no row");
        assert_eq!(look(60, true, 120).len(), 2, "a new problem later");
        let shown = crate::activity::list_rows(Some("shop"), "auto", None, Some(now));
        assert_eq!(shown["rows"].as_array().unwrap().len(), 4, "{shown}");
        assert!(shown["rows"][0]["undo"].is_null());
    }

    #[test]
    fn a_held_pair_whose_fix_is_off_is_listed_once_a_day() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let tip = json!({"id": "a>b", "from": "a", "to": "b", "share": 0.2, "from_cwd": "/w/a", "to_cwd": "/w/b"});
        let views = BTreeMap::from([("shop".to_string(), json!({"panes": [], "tips": [tip]}))]);
        let now = status::now_utc();
        let rows = list_off_pairs(&views, now);
        assert_eq!((rows.len(), &rows[0]["title"]), (1, &json!("Left a’s messages to b as they were: no new work")));
        assert!(list_off_pairs(&views, now).is_empty());
        assert!(!quiet::is_quiet("/w/a", "/w/b"), "nothing is held");
    }
}
