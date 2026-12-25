//! Agents that wait for a sign-in or Docker start by themselves (21 Dec): once, when their condition holds; never once
//! removed from the team; and while the condition never holds, they wait with no start, retry or notification.
use crate::agent_start::{answers, kit_with};
use assieme_brain::live;
use assieme_brain::newteam::{Starter, waiting};
use assieme_brain::runtime::Runtime;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::BTreeSet;

const TEAM: &str = "[[role]]\nname = \"builder\"\nagent = \"claude\"\njob = \"builds\"\n\n\
                    [[role]]\nname = \"reviewer\"\nagent = \"codex\"\njob = \"reviews\"\nparent = \"builder\"\n";

fn builder_running() -> Vec<Value> {
    vec![json!({"address": "t1", "state": "live", "status": {"state": "idle"},
                "labels": {"assieme.team": "shop", "assieme.role": "builder", "assieme.briefed": "1"}})]
}

fn started_rows() -> Vec<Value> {
    live::recent_actions(None, 100).into_iter().filter(|r| r["action"] == "start_waiting").collect()
}

#[test]
fn a_waiting_agent_starts_once_its_sign_in_is_done() {
    let k = kit_with(TEAM, &[("builder", "Build."), ("reviewer", "Review.")], &["claude", "codex"]);
    let folder = k.teams.join("shop");
    let wait = json!([{"role": "reviewer", "for": {"kind": "signin", "agent": "codex"}}]);
    std::fs::write(folder.join("waiting.json"), wait.to_string()).unwrap();
    let sock = k.t.0.join("core.sock");
    let core = crate::testkit::FakeCore::start(&sock, answers(builder_running()));
    let starter = Starter::new(Runtime::new("t", Some(sock)), k.teams, Box::new(BTreeSet::new));
    let signed_in = Cell::new(false);
    let met = |w: &Value, agent: &str| {
        assert_eq!((w["kind"].as_str(), agent), (Some("signin"), "codex"));
        signed_in.get()
    };

    for _ in 0..3 {
        assert!(starter.start_waiting(&met).is_empty());
    }
    assert!(core.calls("terminal.run").is_empty(), "nobody started while Codex is signed out");
    assert!(started_rows().is_empty(), "no row, so no notification, while it waits");
    assert_eq!(waiting(&folder).len(), 1, "it still waits");

    signed_in.set(true);
    assert_eq!(starter.start_waiting(&met), ["shop/reviewer"]);
    let runs = core.calls("terminal.run");
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0]["labels"]["assieme.role"], "reviewer");
    let rows = started_rows();
    assert_eq!((rows.len(), &rows[0]["reason"]), (1, &json!("Codex is signed in now.")));
    assert!(starter.start_waiting(&met).is_empty(), "started once");
    assert_eq!(core.calls("terminal.run").len(), 1);
    assert!(!folder.join("waiting.json").exists());
}

#[test]
fn a_waiting_agent_removed_from_the_team_never_starts_and_a_stopped_team_starts_nobody() {
    let k = kit_with(TEAM, &[("builder", "Build."), ("reviewer", "Review.")], &["claude", "codex"]);
    let folder = k.teams.join("shop");
    let wait = json!([{"role": "tester", "for": {"kind": "docker"}}, {"role": "reviewer", "for": {"kind": "docker"}}]);
    std::fs::write(folder.join("waiting.json"), wait.to_string()).unwrap();
    let sock = k.t.0.join("core.sock");
    // no agent of the team runs: nothing starts, and both still wait
    let core = crate::testkit::FakeCore::start(&sock, answers(vec![]));
    let starter = Starter::new(Runtime::new("t", Some(sock)), k.teams.clone(), Box::new(BTreeSet::new));
    assert!(starter.start_waiting(&|_, _| true).is_empty());
    assert_eq!(waiting(&folder).len(), 2);
    drop(core);

    let sock = k.t.0.join("core2.sock");
    let core = crate::testkit::FakeCore::start(&sock, answers(builder_running()));
    let starter = Starter::new(Runtime::new("t", Some(sock)), k.teams, Box::new(BTreeSet::new));
    // tester is not in team.toml (removed meanwhile): forgotten; reviewer's Docker is ready
    assert_eq!(starter.start_waiting(&|w, _| w["kind"] == "docker"), ["shop/reviewer"]);
    let roles: Vec<Value> = core.calls("terminal.run").iter().map(|p| p["labels"]["assieme.role"].clone()).collect();
    assert_eq!(roles, [json!("reviewer")]);
    assert!(waiting(&folder).is_empty());
}

/// A late agent is briefed like the ones that started with the team: the team's rules, and the task when it leads.
#[test]
fn a_waiting_lead_keeps_its_task_in_to_do_and_gets_it_with_the_rules_when_it_starts() {
    let k = kit_with("", &[], &["claude", "codex"]);
    let sock = k.t.0.join("core.sock");
    let core = crate::testkit::FakeCore::start(&sock, answers(vec![]));
    let starter = Starter::new(Runtime::new("t", Some(sock)), k.teams.clone(), Box::new(BTreeSet::new));
    let roles = [
        json!({"name": "lead", "agent": "codex", "job": "plans", "brief": "Plan.", "wait_for": {"kind": "signin", "agent": "codex"}}),
        json!({"name": "builder", "agent": "claude", "job": "builds", "brief": "Build.", "parent": "lead"}),
    ];
    let project = k.t.0.join("proj");
    starter.start(project.to_str().unwrap(), "Ship the export", &roles, &json!({}), Some("crew"), None, &[]).unwrap();
    let card = &assieme_brain::tasks::board("crew")["cards"][0];
    assert_eq!(
        (&card["title"], &card["role"]),
        (&json!("Ship the export"), &json!("lead")),
        "its task's card is its own"
    );
    assert_eq!(card["status"], "todo", "a lead that waits keeps it in To do");
    for _ in 0..200 {
        if starter.records().iter().any(|r| r["team"] == "crew" && r["done"] == true) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let running = json!({"address": "t1", "state": "live", "status": {"state": "idle"},
        "labels": {"assieme.team": "crew", "assieme.role": "builder", "assieme.briefed": "1"}});
    core.answer("terminal.list", json!({"terminals": [running]}));
    let before = core.calls("terminal.send").len();
    assert_eq!(starter.start_waiting(&|_, _| true), ["crew/lead"]);
    let sent = core.calls("terminal.send")[before..].iter().map(Value::to_string).collect::<String>();
    assert!(sent.contains("## Team practices"), "{sent}");
    assert!(sent.contains("Ship the export"), "{sent}");
}

/// team.start saves a waiting agent with the team but starts only the others; its row says what it waits for.
#[test]
fn team_start_keeps_a_waiting_agent_for_later() {
    let k = kit_with("", &[], &["claude", "codex"]);
    let sock = k.t.0.join("core.sock");
    let core = crate::testkit::FakeCore::start(&sock, answers(vec![]));
    let starter = Starter::new(Runtime::new("t", Some(sock)), k.teams.clone(), Box::new(BTreeSet::new));
    let roles = [
        json!({"name": "builder", "agent": "claude", "job": "builds", "brief": "Build."}),
        json!({"name": "reviewer", "agent": "codex", "job": "reviews", "parent": "builder", "brief": "Review.",
               "wait_for": {"kind": "signin", "agent": "codex"}}),
    ];
    let project = k.t.0.join("proj");
    let got = starter.start(project.to_str().unwrap(), "", &roles, &json!({}), Some("crew"), None, &[]).unwrap();
    assert_eq!(got["team"], "crew");
    let wait = waiting(&k.teams.join("crew"));
    assert_eq!(wait, [json!({"role": "reviewer", "for": {"kind": "signin", "agent": "codex"}})]);
    let rec = starter.records().into_iter().find(|r| r["team"] == "crew").unwrap();
    let reviewer = rec["roles"].as_array().unwrap().iter().find(|r| r["role"] == "reviewer").unwrap().clone();
    assert_eq!(reviewer, json!({"role": "reviewer", "state": "waiting", "detail": "Starts once Codex is signed in"}));
    for _ in 0..100 {
        if starter.records().iter().any(|r| r["team"] == "crew" && r["done"] == true) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let roles: Vec<Value> = core.calls("terminal.run").iter().map(|p| p["labels"]["assieme.role"].clone()).collect();
    assert_eq!(roles, [json!("builder")]);
}

/// Settings › Teams' daily limit is a new team's limit; a team with its own limits keeps them.
#[test]
fn a_new_team_gets_the_default_daily_limit() {
    let _env = crate::testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = crate::testkit::Temp::new();
    t.set_env();
    let rt = Runtime::new("t", Some(t.0.join("no-core.sock")));
    let limit =
        |team: &str| assieme_brain::budget::view(team, &Default::default(), 0, jiff::Timestamp::now())["limit"].clone();
    assieme_brain::budget::apply_default("shop", &rt);
    assert_eq!(limit("shop"), Value::Null, "no default: no limit");
    assert!(assieme_brain::settings::set_value("defaults", &json!({"daily_limit": -1}), None).is_err());
    assieme_brain::settings::set_value("defaults", &json!({"daily_limit": 2_000_000}), None).unwrap();
    assieme_brain::budget::apply_default("shop", &rt);
    assert_eq!(limit("shop"), json!(2_000_000));
    let own = json!({"*": 5_000_000});
    assieme_brain::budget::set_limits("own", &own, "pause", &rt, &Default::default(), 0, None, None).unwrap();
    assieme_brain::budget::apply_default("own", &rt);
    assert_eq!(limit("own"), json!(5_000_000));
}
