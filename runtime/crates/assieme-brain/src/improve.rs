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

/// A practice group that is on: its id, its title and the texts of its rules that are on.
type Group = (String, String, Vec<String>);

fn group_rules(practices: &Value, chosen: &Map<String, Value>) -> Vec<Group> {
    let on: BTreeSet<String> =
        crate::preset::rules_on(chosen).iter().filter_map(|r| r["id"].as_str().map(String::from)).collect();
    let mut out = vec![];
    for g in practices["groups"].as_array().into_iter().flatten() {
        let texts: Vec<String> = g["rules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["id"].as_str().is_some_and(|i| on.contains(i)))
            .filter_map(|r| r["text"].as_str().map(String::from))
            .collect();
        if !texts.is_empty() {
            out.push((
                g["id"].as_str().unwrap_or("").to_string(),
                g["title"].as_str().unwrap_or("").to_string(),
                texts,
            ));
        }
    }
    out
}

/// What an agent is sent: the rules of these groups, as one note.
fn note_text(groups: &[&Group]) -> String {
    let lines: Vec<String> = groups.iter().flat_map(|g| g.2.iter()).map(|t| format!("- {t}")).collect();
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
        _ => "Add the team rules…",
    }
}

fn finding(id: &str, title: &str, detail: &str, to: &[String], restart: bool) -> Value {
    json!({"id": id, "title": title, "detail": detail, "to": to, "restart": restart, "copy": null, "action": action(id, restart)})
}

/// A finding that some practice groups answer: nothing reaches an agent started outside Assieme, so it carries their rules.
fn rules_finding(id: &str, title: &str, detail: &str, to: &[String], groups: &[&Group]) -> Option<Value> {
    if groups.is_empty() || to.is_empty() {
        return None;
    }
    let one = to.len() == 1;
    let detail = format!(
        "{detail} Assieme can’t send {} messages, because {} in a terminal Assieme doesn’t control, so paste these rules into the next message.",
        if one { "it" } else { "them" },
        if one { "it runs" } else { "they run" }
    );
    let mut f = finding(id, title, &detail, to, false);
    f["copy"] = json!(note_text(groups));
    Some(f)
}

/// `on`: the practice groups that are on. `rows` and `agents`: the live agents of a team found outside Assieme.
fn findings(
    on: &[Group],
    rows: &[Value],
    agents: &[Agent],
    today: &[Session],
    now: Timestamp,
) -> (Vec<Value>, Vec<String>) {
    // Agents by the folder they work in: what a log shows is about everyone there.
    let group = |id: &str| on.iter().filter(|g| g.0 == id).collect::<Vec<&Group>>();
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
        let detail = format!(
            "{} work in the same folder, so they can edit the same files. Give each its own branch.",
            names(ns)
        );
        findings.push(finding(&format!("folder:{}", ns[0]), "Agents share one folder", &detail, &[], true));
    }
    if in_folder.len() > 1 && shared.is_empty() {
        in_place.push("each agent has its own folder".into());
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
        let share = (x["share"].as_f64().unwrap_or(0.0) * 100.0).round_ties_even();
        let detail = format!(
            "{from} woke {} {} times today and {} of those did no work ({share}% of today’s tokens). Give {from} the rules for fewer, cheaper messages.",
            x["to"].as_str().unwrap_or(""),
            x["wakes"],
            x["empty"]
        );
        let (id, title) = (format!("messages:{from}"), "Agents wake each other for nothing");
        findings.extend(rules_finding(&id, title, &detail, &names_of[from], &group("messages")));
    }
    if talk && wasted.is_empty() {
        in_place.push("no wasted wake-ups".into());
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
        let (title, fix) = if id == "stopping" {
            ("No stop rules", "Add the two-attempt limit and a notification when it stops.")
        } else {
            ("Heavy test runs", "Give it the rules that keep your Mac usable.")
        };
        let detail = format!("{}. {fix}", f["what"].as_str().unwrap_or(""));
        findings.extend(rules_finding(&format!("{id}:{who}"), title, &detail, &names_of[who], &group(id)));
    }
    for x in rep["refusals"].as_array().into_iter().flatten() {
        let agent = x["agent"].as_str().unwrap_or("");
        if roles.contains(&agent.to_string()) && x["count"].as_i64().unwrap_or(0) >= crate::report::REPEATED_REFUSALS {
            let (command, why) = (x["command"].as_str().unwrap_or(""), x["why"].as_str().unwrap_or(""));
            let detail = format!(
                "{agent} tried `{command}` {} times and {why} refused it each time. Check whether it should be allowed, or change the brief so it stops trying.",
                x["count"]
            );
            // never a one-click allow: widening a rule is the person's call
            findings.push(finding(
                &format!("refused:{agent}:{command}"),
                "A command keeps being refused",
                &detail,
                &[],
                false,
            ));
        }
    }

    // The practices themselves: a team started outside Assieme was given none.
    let everyone: Vec<String> = in_folder.into_iter().flat_map(|(_, ns)| ns).collect();
    let it = if everyone.len() == 1 { "it doesn’t" } else { "they don’t" };
    let detail = format!(
        "{} started outside Assieme, so {it} follow the {} practice group{} you have on.",
        names(&everyone),
        on.len(),
        if on.len() != 1 { "s" } else { "" }
    );
    let all_on: Vec<&Group> = on.iter().collect();
    findings.extend(rules_finding("practices", "Agents don’t have the team practices", &detail, &everyone, &all_on));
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
    let chosen = crate::settings::load(None)["practices"].as_object().cloned().unwrap_or_default();
    let on = group_rules(&crate::preset::practices(None), &chosen);
    let (findings, in_place) = findings(&on, &rows, &agents, &brain.today(), now);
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
        assert_eq!(got, ["Bring into Assieme…", "Review the rule", "Add stop rules", "Add the team rules…"]);
    }

    /// Two agents in one folder: bring them in for their own copies, and the rules that are on to send or copy.
    #[test]
    fn a_found_team_is_offered_its_own_folders_and_the_rules_that_are_on() {
        use serde_json::json;
        let row = |role: &str| json!({"address": format!("log:{role}"), "state": "live", "cwd": "/tmp", "labels": {super::ROLE: role}});
        let on = [("messages".to_string(), "Messages".to_string(), vec!["Send less.".to_string()])];
        let now = jiff::Timestamp::now();
        let (got, _) = super::findings(&on, &[row("a"), row("b")], &[], &[], now);
        assert_eq!(got.iter().map(|f| f["id"].as_str().unwrap()).collect::<Vec<_>>(), ["folder:a", "practices"]);
        assert_eq!((&got[0]["restart"], &got[0]["copy"]), (&json!(true), &json!(null)));
        assert_eq!(got[1]["to"], json!(["a", "b"]));
        assert!(got[1]["copy"].as_str().unwrap().ends_with("follow them:\n- Send less."), "{}", got[1]);
        // no rules on: only the folders are left to fix
        let (got, _) = super::findings(&[], &[row("a"), row("b")], &[], &[], now);
        assert_eq!(got.len(), 1);
    }
}
