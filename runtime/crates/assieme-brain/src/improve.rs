//! Improve this team: a team started outside Assieme, compared with the recommended setup.
//!
//! Nothing new is detected here. Findings come from what already runs: the found agents' folders, and
//! `report::aggregate` / `detect` on the team's sessions today. A check changes nothing. What a finding offers is up to the
//! app: the rules to send or copy (`copy`), or bringing the team into Assieme (`restart`).
use crate::prelude::*;
use serde_json::json;

/// The team's roles, as the rows label them.
const ROLE: &str = crate::team::ROLE;

use crate::quiet::real_opt as real;

fn names(roles: &[String]) -> String {
    match roles {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// Agent names as the app sets them, in its code font.
fn code(roles: &[String]) -> Vec<String> {
    roles.iter().map(|r| format!("`{r}`")).collect()
}

/// The id of a rule, empty for a line of the person, and what it tells an agent started outside Assieme.
type Rule = (String, String);

/// For a team outside Assieme; its own agents read the same in the description of message_agent.
const SHORT_MESSAGES: &str = "Put anything longer than a few lines in a file and send a short note that says \"Read \
                              <file> and do it\". Send a message only when there is new work, a result or a question.";

/// What an agent is sent: these rules, as one note.
fn note_text(rules: &[&str]) -> String {
    let lines: Vec<String> = rules.iter().map(|t| format!("- {t}")).collect();
    format!("assieme: your owner added these team practices. From your next task, follow them:\n{}", lines.join("\n"))
}

/// The finding's key, labelled by what it does ("Improve this team", 20 Dec): a restart brings the team into Assieme.
fn action(id: &str, restart: bool) -> &'static str {
    match id.split(':').next().unwrap_or("") {
        _ if restart => "Bring into Assieme…",
        "refused" => "Review the rule",
        "stopping" => "Add stop rules",
        "machine" => "Add the Mac rules",
        "messages" => "Add the message rules",
        _ => "Add the instructions…",
    }
}

/// The share of today's tokens a pair of `report`'s `send_less` used, as a whole percent.
fn share(x: &Value) -> f64 {
    (x["share"].as_f64().unwrap_or(0.0) * 100.0).round_ties_even()
}

/// `x`: a pair of `report`'s `send_less`.
fn no_new_work(x: &Value) -> String {
    let from = x["from"].as_str().unwrap_or("");
    let share = share(x);
    format!(
        "{from} messaged {} {} times today and {} of those messages did no work ({share}% of today’s tokens). Give {from} the rules for fewer, cheaper messages.",
        x["to"].as_str().unwrap_or(""),
        x["wakes"],
        x["empty"]
    )
}

fn finding(id: &str, title: &str, detail: &str, to: &[String], restart: bool) -> Value {
    json!({"id": id, "title": title, "detail": detail, "to": to, "restart": restart, "copy": null, "action": action(id, restart)})
}

// What a finding's row shows in short, beside its full `detail` (Paper "Improve this team"): whose face it wears, one
// line, what to draw as marks and what they count.

fn messages_shown(x: &Value) -> Value {
    let (from, to) = (x["from"].as_str().unwrap_or(""), x["to"].as_str().unwrap_or(""));
    let (wakes, empty) = (x["wakes"].as_i64().unwrap_or(0), x["empty"].as_i64().unwrap_or(0));
    json!({
        "agent": from,
        "short": format!("`{from}` could send `{to}` fewer, cheaper ones"),
        "after": format!("`{from}` now sends `{to}` fewer, cheaper ones"),
        "marks": {"kind": "messages", "count": wakes - empty, "total": wakes},
        "evidence": format!("{empty} of {wakes} today, {}% of tokens", share(x)),
    })
}

fn refused_shown(x: &Value) -> Value {
    let (agent, command) = (x["agent"].as_str().unwrap_or(""), x["command"].as_str().unwrap_or(""));
    json!({
        "agent": agent,
        "short": format!("`{agent}` tried `{command}`"),
        "marks": {"kind": "refused", "count": x["count"]},
        "evidence": format!("{} times, blocked by a rule", x["count"]),
    })
}

/// `f`: a loop or review finding of `detect`.
fn stopping_shown(f: &Value, who: &str) -> Value {
    let mut shown = json!({"agent": who, "short": format!("With them, `{who}` asks you after five fixes")});
    let n = &f["count"];
    if f["kind"] == "loop" {
        // the command is only inside `what`, between backticks
        let failed = f["what"].as_str().and_then(|w| w.split('`').nth(1)).unwrap_or("");
        let failed = if failed.contains("test") { "test" } else { "command" };
        shown["marks"] = json!({"kind": "failed", "count": n});
        shown["evidence"] = json!(format!("the same failing {failed}, {n} times"));
    } else {
        shown["evidence"] = json!(format!("{n} review rounds"));
    }
    shown
}

fn machine_shown(who: &str) -> Value {
    json!({"agent": who, "short": format!("With them, `{who}` runs fewer heavy tests at once")})
}

fn with(mut finding: Value, shown: Value) -> Value {
    if let (Some(f), Value::Object(shown)) = (finding.as_object_mut(), shown) {
        f.extend(shown);
    }
    finding
}

/// A finding that some rules answer: nothing reaches an agent started outside Assieme, so it carries their rules.
fn rules_finding(id: &str, title: &str, detail: &str, to: &[String], rules: &[&str]) -> Option<Value> {
    if rules.is_empty() || to.is_empty() {
        return None;
    }
    let one = to.len() == 1;
    let detail = format!(
        "{detail} Assieme can’t send {} messages, because {} in a terminal Assieme doesn’t control, so paste these rules into the next message.",
        if one { "it" } else { "them" },
        if one { "it runs" } else { "they run" }
    );
    let mut f = finding(id, title, &detail, to, false);
    f["copy"] = json!(note_text(rules));
    Some(f)
}

/// `on`: the rules it lacks. `rows` and `agents`: the live agents of a team found outside Assieme.
fn findings(
    on: &[Rule],
    rows: &[Value],
    agents: &[Agent],
    today: &[Session],
    now: Timestamp,
) -> (Vec<Value>, Vec<String>) {
    // Agents by the folder they work in: what a log shows is about everyone there.
    let some = |ids: &[&str]| -> Vec<&str> {
        on.iter().filter(|r| ids.contains(&r.0.as_str())).map(|r| r.1.as_str()).collect()
    };
    let mut in_folder: Vec<(Option<String>, Vec<String>)> = vec![];
    let role_of = |r: &Value| r["labels"][ROLE].as_str().unwrap_or("").to_string();
    for r in rows {
        let cwd = real(r["cwd"].as_str());
        match in_folder.iter_mut().find(|(c, _)| *c == cwd) {
            Some((_, ns)) if ns.contains(&role_of(r)) => {}
            Some((_, ns)) => ns.push(role_of(r)),
            None => in_folder.push((cwd, vec![role_of(r)])),
        }
    }
    let names_of: BTreeMap<String, Vec<String>> = rows
        .iter()
        .map(|r| {
            let folder = real(r["cwd"].as_str());
            let at = in_folder.iter().find(|(c, _)| *c == folder).map(|(_, ns)| ns.clone());
            (role_of(r), at.unwrap_or_else(|| vec![role_of(r)]))
        })
        .collect();
    let (mut findings, mut in_place): (Vec<Value>, Vec<String>) = (vec![], vec![]);

    // Each agent its own folder (rule 2): needs a restart.
    let shared: Vec<&Vec<String>> =
        in_folder.iter().filter(|(c, ns)| c.is_some() && ns.len() > 1).map(|(_, ns)| ns).collect();
    for ns in &shared {
        let detail =
            format!("{} work in the same copy, so they can edit the same files. Give each its own copy.", names(ns));
        let short = format!(
            "{} can edit the same files. In Assieme each gets its own copy. {} restart.",
            names(&code(ns)),
            if ns.len() == 2 { "Both" } else { "All" }
        );
        let f = finding(&format!("folder:{}", ns[0]), "Agents share one copy", &detail, &[], true);
        findings.push(with(f, json!({"agent": ns[0], "agents": ns, "short": short})));
    }
    if in_folder.len() > 1 && shared.is_empty() {
        in_place.push("each agent has its own copy".into());
    }

    // What today's sessions show: wake-ups for nothing, loops, review rounds, heavy runs, refusals.
    let rep = crate::teammap::team_report(rows, today, now);
    let roles: BTreeSet<&String> = names_of.keys().collect();
    let has = |v: &Value, k: &str| v[k].as_str().is_some_and(|s| roles.contains(&s.to_string()));
    let talk =
        rep["edges"].as_array().into_iter().flatten().any(|e| has(e, "from") && has(e, "to") && e["from"] != e["to"]);
    let wasted: Vec<&Value> =
        rep["send_less"].as_array().into_iter().flatten().filter(|x| has(x, "from") && has(x, "to")).collect();
    for x in &wasted {
        let from = x["from"].as_str().unwrap_or("");
        let (id, title) = (format!("messages:{from}"), "Messages with no new work");
        let f = rules_finding(&id, title, &no_new_work(x), &names_of[from], &[SHORT_MESSAGES]);
        findings.extend(f.map(|f| with(f, messages_shown(x))));
    }
    if talk && wasted.is_empty() {
        in_place.push("no messages without new work".into());
    }
    let mine: Vec<Agent> = agents.iter().filter(|a| roles.contains(&a.name)).cloned().collect();
    let mut seen: BTreeSet<(&str, String)> = BTreeSet::new();
    let all: Vec<Value> = rep["findings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .chain(crate::detect::live_findings(&mine, now))
        .collect();
    for f in &all {
        let id = match f["kind"].as_str().unwrap_or("") {
            "loop" | "review" => "stopping",
            "repeats" | "overlap" => "machine",
            _ => continue,
        };
        let who = f["agent"].as_str().unwrap_or("");
        if !roles.contains(&who.to_string()) || !seen.insert((id, who.to_string())) {
            continue;
        }
        let (title, fix, ids): (_, _, &[&str]) = if id == "stopping" {
            ("No stop rules", "Add the rule that makes it ask after five fixes.", &["no-weakening"])
        } else {
            ("Heavy test runs", "Give it the rules that keep your Mac usable.", &["relevant-tests", "cores"])
        };
        let detail = format!("{}. {fix}", f["what"].as_str().unwrap_or(""));
        let shown = if id == "stopping" { stopping_shown(f, who) } else { machine_shown(who) };
        let row = rules_finding(&format!("{id}:{who}"), title, &detail, &names_of[who], &some(ids));
        findings.extend(row.map(|row| with(row, shown)));
    }
    for x in rep["refusals"].as_array().into_iter().flatten() {
        let agent = x["agent"].as_str().unwrap_or("");
        if roles.contains(&agent.to_string()) && x["count"].as_i64().unwrap_or(0) >= crate::report::REPEATED_REFUSALS {
            let (command, why) = (x["command"].as_str().unwrap_or(""), x["why"].as_str().unwrap_or(""));
            let detail = format!(
                "{agent} tried `{command}` {} times and {why} refused it each time. Check whether it should be allowed, or change the team brief so it stops trying.",
                x["count"]
            );
            // never a one-click allow: widening a rule is the person's call
            let f =
                finding(&format!("refused:{agent}:{command}"), "A command keeps being refused", &detail, &[], false);
            findings.push(with(f, refused_shown(x)));
        }
    }

    // The practices themselves: a team started outside Assieme was given none.
    let everyone: Vec<String> = in_folder.into_iter().flat_map(|(_, ns)| ns).collect();
    let (title, verb) = match everyone.len() {
        1 => ("An agent lacks Assieme’s instructions", "lacks"),
        _ => ("Some agents lack Assieme’s instructions", "lack"),
    };
    let detail = format!("{} started outside Assieme and {verb} Assieme’s instructions.", names(&everyone));
    let all_on: Vec<&str> = on.iter().map(|r| r.1.as_str()).collect();
    let dont = if everyone.len() == 1 { "doesn’t" } else { "don’t" };
    let short = format!("{} {dont} have the rules your own teams follow", names(&code(&everyone)));
    let f = rules_finding("practices", title, &detail, &everyone, &all_on);
    findings.extend(f.map(|f| with(f, json!({"agent": everyone.first(), "agents": &everyone, "short": short}))));
    (findings, in_place)
}

/// `{team, found, findings, in_place}`: only a running team found outside Assieme is checked.
pub fn check(brain: &Brain, team_name: &str) -> Value {
    let now = Timestamp::now();
    let (rows, agents, found) = brain.resolve(team_name, now);
    let rows: Vec<Value> = rows.into_iter().filter(|r| r["state"] == "live").collect();
    if !found || rows.is_empty() {
        return json!({"team": team_name, "found": false, "findings": [], "in_place": []});
    }
    let lines = crate::preset::Lines::read(&crate::settings::load(None)["lines"]["builder"]).unwrap_or_default();
    let (findings, in_place) = findings(&crate::preset::lines_outside(&lines), &rows, &agents, &brain.today(), now);
    json!({"team": team_name, "found": true, "findings": findings, "in_place": in_place})
}

#[cfg(test)]
mod tests {
    /// Each finding's key says what it does.
    #[test]
    fn a_finding_is_labelled_by_its_consequence() {
        let got: Vec<&str> = [("folder:a", true), ("refused:a:rm", false), ("stopping:a", false), ("practices", false)]
            .iter()
            .map(|(id, restart)| super::action(id, *restart))
            .collect();
        assert_eq!(got, ["Bring into Assieme…", "Review the rule", "Add stop rules", "Add the instructions…"]);
    }

    /// Two agents in one folder: bring them in for their own copies, and the rules that are on to send or copy.
    #[test]
    fn a_found_team_is_offered_its_own_folders_and_the_rules_that_are_on() {
        use serde_json::json;
        let row = |role: &str| json!({"address": format!("log:{role}"), "state": "live", "cwd": "/tmp", "labels": {super::ROLE: role}});
        let on = [("report-line".to_string(), "Send less.".to_string())];
        let now = jiff::Timestamp::now();
        let (got, _) = super::findings(&on, &[row("a"), row("b")], &[], &[], now);
        assert_eq!(got.iter().map(|f| f["id"].as_str().unwrap()).collect::<Vec<_>>(), ["folder:a", "practices"]);
        assert_eq!((&got[0]["restart"], &got[0]["copy"]), (&json!(true), &json!(null)));
        assert_eq!(got[0]["title"], "Agents share one copy");
        let detail = "a and b work in the same copy, so they can edit the same files. Give each its own copy.";
        assert_eq!(got[0]["detail"], detail);
        assert_eq!(got[1]["to"], json!(["a", "b"]));
        assert_eq!(got[1]["title"], "Some agents lack Assieme’s instructions");
        let detail = got[1]["detail"].as_str().unwrap();
        assert!(detail.starts_with("a and b started outside Assieme and lack Assieme’s instructions. "), "{detail}");
        assert!(got[1]["copy"].as_str().unwrap().ends_with("follow them:\n- Send less."), "{}", got[1]);
        // what the rows show in short
        assert_eq!((&got[0]["agent"], &got[0]["agents"]), (&json!("a"), &json!(["a", "b"])));
        let short = "`a` and `b` can edit the same files. In Assieme each gets its own copy. Both restart.";
        assert_eq!(got[0]["short"], short);
        assert_eq!(got[1]["agents"], json!(["a", "b"]));
        assert_eq!(got[1]["short"], "`a` and `b` don’t have the rules your own teams follow");
        let (three, _) = super::findings(&[], &[row("a"), row("b"), row("c")], &[], &[], now);
        assert!(three[0]["short"].as_str().unwrap().ends_with("its own copy. All restart."), "{}", three[0]);
        // no rules on: only the folders are left to fix
        let (got, _) = super::findings(&[], &[row("a"), row("b")], &[], &[], now);
        assert_eq!(got.len(), 1);
        // one agent, and what is in place already
        let (got, _) = super::findings(&on, &[row("a")], &[], &[], now);
        assert_eq!(got[0]["title"], "An agent lacks Assieme’s instructions");
        assert_eq!(got[0]["short"], "`a` doesn’t have the rules your own teams follow");
        let mut other = row("b");
        other["cwd"] = json!("/usr");
        let (_, in_place) = super::findings(&on, &[row("a"), other], &[], &[], now);
        assert_eq!(in_place, ["each agent has its own copy"]);
    }

    /// An agent outside Assieme has no `report` or `message_agent`, no lead that Assieme knows and no place in the queue.
    #[test]
    fn rules_for_a_found_team_name_no_tool_it_does_not_have() {
        let all = crate::preset::lines_outside(&Default::default());
        assert_eq!(all.len(), 6, "{all:?}");
        for (id, text) in &all {
            assert!(
                !text.contains('{') && !text.contains("`report`") && !text.contains("message_agent"),
                "{id}: {text}"
            );
        }
    }

    /// "message", never "wake": what the person reads about messages between agents.
    #[test]
    fn messages_without_new_work_are_told_as_messages() {
        let x = serde_json::json!({"from": "reviewer", "to": "builder", "wakes": 14, "empty": 11, "share": 0.18});
        assert_eq!(
            super::no_new_work(&x),
            "reviewer messaged builder 14 times today and 11 of those messages did no work (18% of today’s tokens). \
             Give reviewer the rules for fewer, cheaper messages."
        );
        assert_eq!(
            super::messages_shown(&x),
            serde_json::json!({
                "agent": "reviewer",
                "short": "`reviewer` could send `builder` fewer, cheaper ones",
                "after": "`reviewer` now sends `builder` fewer, cheaper ones",
                "marks": {"kind": "messages", "count": 3, "total": 14},
                "evidence": "11 of 14 today, 18% of tokens",
            })
        );
    }

    /// A row's short line, its marks and what they count, for the findings a session's log makes.
    #[test]
    fn a_row_shows_what_the_log_counted() {
        use serde_json::json;
        let x = json!({"agent": "builder", "command": "npm run deploy-check", "count": 6});
        assert_eq!(
            super::refused_shown(&x),
            json!({
                "agent": "builder",
                "short": "`builder` tried `npm run deploy-check`",
                "marks": {"kind": "refused", "count": 6},
                "evidence": "6 times, blocked by a rule",
            })
        );
        let ask = "With them, `tester` asks you after five fixes";
        let lost = |label: &str| {
            let what = format!("tester may be going in circles: `{label}` failed 4 times with similar output (11:02)");
            super::stopping_shown(&json!({"kind": "loop", "what": what, "count": 4}), "tester")
        };
        assert_eq!(
            lost("cargo test"),
            json!({
                "agent": "tester",
                "short": ask,
                "marks": {"kind": "failed", "count": 4},
                "evidence": "the same failing test, 4 times",
            })
        );
        // the command says what failed, not the agent's name
        assert_eq!(lost("make")["evidence"], "the same failing command, 4 times");
        let rounds = json!({"kind": "review", "what": "tester: 4 review rounds on main", "count": 4});
        assert_eq!(
            super::stopping_shown(&rounds, "tester"),
            json!({"agent": "tester", "short": ask, "evidence": "4 review rounds"})
        );
        assert_eq!(
            super::machine_shown("builder"),
            json!({"agent": "builder", "short": "With them, `builder` runs fewer heavy tests at once"})
        );
    }
}
