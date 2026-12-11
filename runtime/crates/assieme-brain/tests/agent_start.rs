//! Adding, starting and restarting one agent against a fake core (bug log of 8 December 2026, rows 12, 16, 17, 22,
//! 23 and 24). Its own file: each test points HOME, XDG_STATE_HOME and PATH at its own folder, one at a time.
#![cfg(unix)]
mod testkit;
use assieme_brain::newteam::Starter;
use assieme_brain::runtime::Runtime;
use assieme_brain::{agenttools, preset, team, worktree};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;

struct Kit {
    _env: MutexGuard<'static, ()>,
    t: testkit::Temp,
    teams: PathBuf,
}

/// A team "shop" in a fresh repository, its roles as `roles` (TOML), and a `claude` and a `gemini` on PATH that do
/// nothing (no `codex`).
fn kit(roles: &str, briefs: &[(&str, &str)]) -> Kit {
    let env = testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = testkit::Temp::new();
    t.set_env();
    let bin = t.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for cli in ["claude", "gemini"] {
        std::fs::write(bin.join(cli), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(bin.join(cli), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    unsafe { std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin.display())) };
    let repo = t.git_repo("proj");
    let teams = t.0.join("teams");
    std::fs::create_dir_all(teams.join("shop")).unwrap();
    std::fs::write(teams.join("shop/team.toml"), format!("name = \"shop\"\nproject = {:?}\n\n{roles}", repo.display()))
        .unwrap();
    for (name, brief) in briefs {
        std::fs::write(teams.join(format!("shop/{name}.md")), format!("{brief}\n")).unwrap();
    }
    Kit { _env: env, t, teams }
}

const LEAD_AND_ADDED: &str = "[[role]]\nname = \"builder\"\nagent = \"claude\"\njob = \"builds\"\n\n\
                              [[role]]\nname = \"builder-2\"\nagent = \"claude\"\njob = \"builds\"\nparent = \"builder\"\n";

fn live(role: &str, address: &str, briefed: bool) -> Value {
    json!({"address": address, "state": "live", "status": {"state": "idle"},
           "labels": {"assieme.team": "shop", "assieme.role": role, "assieme.briefed": if briefed { "1" } else { "" }}})
}

fn answers(terminals: Vec<Value>) -> HashMap<&'static str, Value> {
    HashMap::from([
        ("terminal.list", json!({"terminals": terminals})),
        ("terminal.run", json!({"address": "t-new"})),
        ("terminal.get", json!({"state": "live", "status": {"state": "idle"}})),
        ("terminal.read", json!({"text": "> "})),
        ("terminal.send", json!({})),
        ("terminal.label", json!({})),
        ("terminal.keys", json!({})),
        ("terminal.kill", json!({})),
    ])
}

fn core(k: &Kit, terminals: Vec<Value>, bad: &'static str) -> (testkit::FakeCore, Runtime) {
    let sock = k.t.0.join("core.sock");
    (testkit::FakeCore::start_failing(&sock, answers(terminals), bad), Runtime::new("t", Some(sock)))
}

fn load(teams: &Path) -> preset::Team {
    preset::load(&teams.join("shop"), true).unwrap()
}

fn texts_to(core: &testkit::FakeCore, address: &str) -> Vec<String> {
    core.calls("terminal.send")
        .iter()
        .filter(|p| p["terminal"] == address)
        .map(|p| p["text"].as_str().unwrap_or("").to_string())
        .collect()
}

/// Rows 12, 23, 24: an agent added with a first task starts on it, and its lead isn't told it waits for work.
#[test]
fn an_agent_added_with_a_first_task_starts_on_it_and_its_lead_is_not_told_it_waits() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.\n\nYour first task: fix the login")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    let got = team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap();
    assert_eq!(got[0].state, "running", "{got:?}");
    let brief = texts_to(&core, "t-new").join("\n");
    assert!(brief.contains("Your first task: fix the login"), "{brief}");
    assert!(!brief.contains("wait and do nothing"), "the wait line came after its task: {brief}");
    assert_eq!(texts_to(&core, "t-lead"), Vec::<String>::new(), "the lead was told it waits for work");
}

/// Row 17: the lead hears that an agent with its own task reports to it, not that it waits to be sent work.
#[test]
fn a_lead_is_not_told_an_agent_with_its_own_task_waits_for_its_work() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.\n\nYour first task: fix the login")]);
    let (core, rt) = core(&k, vec![], "");
    team::start(&load(&k.teams), Some("Ship it"), &rt, &|_| true, Some("builder")).unwrap();
    let brief = texts_to(&core, "t-new").join("\n");
    assert!(brief.contains("work on a task of their own:\n- builder-2"), "{brief}");
    assert!(!brief.contains("wait for you to send them work"), "{brief}");
}

/// Row 12 at Start again: an agent added with Reports to "Nobody" is a top agent, but the team's task is the lead's.
#[test]
fn start_again_gives_the_teams_task_to_the_lead_only() {
    let roles = "[[role]]\nname = \"builder\"\nagent = \"claude\"\njob = \"builds\"\n\n\
                 [[role]]\nname = \"builder-2\"\nagent = \"claude\"\njob = \"builds\"\n";
    let k = kit(roles, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![], "");
    team::start(&load(&k.teams), Some("Ship the goal"), &rt, &|_| true, None).unwrap();
    let sent = texts_to(&core, "t-new");
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent.iter().filter(|s| s.contains("Ship the goal")).count(), 1, "{sent:?}");
}

/// Row 12: Add agent with Reports to "Nobody" saves no parent; a name already in the team is refused plainly.
#[test]
fn reports_to_nobody_saves_no_parent_and_a_taken_name_is_refused() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (_core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    let starter = Starter::new(rt, k.teams.clone(), Box::new(BTreeSet::new));
    let taken = starter.add_agent("shop", &json!({"name": "builder-2", "agent": "claude", "kind": "builder"}));
    assert_eq!(taken.unwrap_err().message, "builder-2 is already in this team. Choose another name.");
    starter
        .add_agent("shop", &json!({"name": "builder-3", "agent": "claude", "kind": "builder", "parent": null}))
        .unwrap();
    let added = load(&k.teams).roles.into_iter().find(|r| r.name == "builder-3").unwrap();
    assert_eq!(added.parent, None);
    wait_done(&starter);
}

fn wait_done(starter: &Starter) {
    for _ in 0..200 {
        if starter.records().iter().all(|r| r["done"] == true) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the start never finished: {:?}", starter.records());
}

/// Row 22: an added agent whose start fails stays in team.toml, so Try again has an agent to start.
#[test]
fn an_added_agent_that_did_not_start_stays_in_the_team() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (_core, rt) = core(&k, vec![live("builder", "t-lead", true)], "Your assieme tools");
    let starter = Starter::new(rt, k.teams.clone(), Box::new(BTreeSet::new));
    starter.add_agent("shop", &json!({"name": "codex-1", "agent": "claude", "kind": "builder"})).unwrap();
    wait_done(&starter);
    assert!(starter.records()[0]["roles"][0]["state"] == "failed", "{:?}", starter.records());
    assert!(load(&k.teams).roles.iter().any(|r| r.name == "codex-1"), "Try again would find no agent");
}

/// Row 22: a start that fails once the terminal exists (its brief not sent) stops that terminal.
#[test]
fn a_start_that_fails_after_its_terminal_exists_stops_the_terminal() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "Your assieme tools");
    let got = team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap();
    assert_eq!(got[0].state, "failed", "{got:?}");
    assert_eq!(core.calls("terminal.kill"), vec![json!({"terminal": "t-new"})]);
}

fn dirty_copy(k: &Kit) {
    let tm = load(&k.teams);
    let copy = worktree::ensure(&tm, tm.roles.iter().find(|r| r.name == "builder-2").unwrap()).unwrap();
    std::fs::write(Path::new(&copy).join("half-done.txt"), "work\n").unwrap();
}

/// Row 16: Restart resumes an agent in its copy as it is, unsaved changes and all.
#[test]
fn restart_resumes_an_agent_whose_copy_has_unsaved_changes() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    dirty_copy(&k);
    let (core, rt) = core(&k, vec![live("builder-2", "t-old", true)], "");
    let tm = load(&k.teams);
    let mut role = tm.roles.iter().find(|r| r.name == "builder-2").unwrap().clone();
    role.cont = true;
    assert!(worktree::ensure(&tm, &role).is_ok(), "a resuming agent's copy is used as it is");
    assert_eq!(agenttools::restart(&k.teams, &rt, "shop", "builder-2").unwrap()["ok"], true);
    assert_eq!(core.calls("terminal.kill"), vec![json!({"terminal": "t-old"})]);
    restarted(&core);
}

/// The restart's own thread has listed the team's terminals: past that it only decides, so the test may end.
fn restarted(core: &testkit::FakeCore) {
    for _ in 0..200 {
        if core.calls("terminal.list").len() >= 2 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("the restart never started the agent again");
}

/// Row 16: one that can't start in its copy (never briefed, so it starts fresh) is refused before it is stopped.
#[test]
fn restart_refuses_before_stopping_an_agent_it_could_not_start_again() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    dirty_copy(&k);
    let (core, rt) = core(&k, vec![live("builder-2", "t-old", false)], "");
    let err = agenttools::restart(&k.teams, &rt, "shop", "builder-2").unwrap_err();
    assert!(err.message.contains("builder-2's copy has changes that aren't saved yet"), "{err:?}");
    assert_eq!(core.calls("terminal.kill"), Vec::<Value>::new(), "it was stopped before the refusal");
}

/// Row 18: an agent added to a running team joins its run, so the list keeps the team's stopped agents beside it;
/// a start with no agent live begins a new run.
#[test]
fn an_added_agent_joins_the_running_teams_run() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let mut lead = live("builder", "t-lead", true);
    lead["labels"][team::RUN] = json!("12345");
    let (first, rt) = core(&k, vec![lead], "");
    team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap();
    let runs = |c: &testkit::FakeCore| -> Vec<Value> {
        c.calls("terminal.run").iter().map(|p| p["labels"][team::RUN].clone()).collect()
    };
    assert_eq!(runs(&first), [json!("12345")]);

    std::fs::remove_file(k.t.0.join("core.sock")).unwrap(); // the second fake core listens there
    let (second, rt) = core(&k, vec![], "");
    team::start(&load(&k.teams), None, &rt, &|_| true, None).unwrap();
    let fresh = runs(&second);
    assert_eq!(fresh.len(), 2);
    assert!(fresh.iter().all(|r| r == &fresh[0] && r.as_str().is_some_and(|s| s.parse::<i64>().is_ok())), "{fresh:?}");
}

/// Review: a brief the core refuses because the agent began asking leaves it running, as the person's question.
#[test]
fn an_agent_that_asks_before_its_brief_keeps_running_for_the_person() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let sock = k.t.0.join("core.sock");
    let core = testkit::FakeCore::start_refusing(
        &sock,
        answers(vec![live("builder", "t-lead", true)]),
        "Your assieme tools",
        "t-new is blocked (permission)",
    );
    let got = team::start(&load(&k.teams), None, &Runtime::new("t", Some(sock)), &|_| true, Some("builder-2")).unwrap();
    assert_eq!(got[0].state, "needs-you", "{got:?}");
    assert!(got[0].note.contains("is asking something before it starts"), "{got:?}");
    assert_eq!(core.calls("terminal.kill"), Vec::<Value>::new(), "its question was stopped with it");
}

/// Row 44 (11 Dec): a start that stops at Codex's hook review, which the person answers, still sends the brief once
/// the agent's prompt is clear.
#[test]
fn an_agent_gets_its_brief_after_the_person_answers_its_start_prompt() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    core.answer("terminal.read", json!({"text": "Hooks need review\n 3 hooks are new or changed."}));
    let got = team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap();
    assert_eq!(got[0].state, "needs-you", "{got:?}");
    assert!(texts_to(&core, "t-new").is_empty(), "no brief while the review is up");
    core.answer("terminal.read", json!({"text": "> "})); // the person chose: its prompt is empty
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while texts_to(&core, "t-new").is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let sent = texts_to(&core, "t-new");
    assert_eq!(sent.len(), 1, "{} briefs", sent.len());
    assert!(sent[0].contains("Your assieme tools"));
    let briefed = core.calls("terminal.label");
    assert!(briefed.iter().any(|p| p["terminal"] == "t-new" && p["labels"]["assieme.briefed"] == "1"), "{briefed:?}");
}

/// Review: the first task is given once; the next start of that agent waits for its lead's work.
#[test]
fn the_first_task_is_given_once() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.\n\nYour first task: fix the login")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap();
    let saved = std::fs::read_to_string(k.teams.join("shop/builder-2.md")).unwrap();
    assert_eq!(saved, "Build.\n");
    team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap(); // Start again
    let again = texts_to(&core, "t-new").pop().unwrap();
    assert!(!again.contains("fix the login") && again.contains("wait and do nothing"), "{again}");
}

/// Review: a worker restarted into its own conversation goes on with its work: its lead isn't told it waits.
#[test]
fn a_resumed_worker_is_not_announced_to_its_lead() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    let mut tm = load(&k.teams);
    tm.roles.iter_mut().filter(|r| r.name == "builder-2").for_each(|r| r.cont = true);
    assert_eq!(team::start(&tm, None, &rt, &|_| true, Some("builder-2")).unwrap()[0].state, "running");
    assert_eq!(texts_to(&core, "t-lead"), Vec::<String>::new());
}

const GEMINI_WORKER: &str = "[[role]]\nname = \"builder\"\nagent = \"claude\"\njob = \"builds\"\n\n\
                             [[role]]\nname = \"builder-2\"\nagent = \"gemini\"\njob = \"builds\"\nparent = \"builder\"\n";

/// Review: only Claude Code and Codex pick up their conversation, so only they restart in a copy with unsaved changes.
#[test]
fn restart_resumes_only_the_kinds_that_can() {
    let k = kit(GEMINI_WORKER, &[("builder", "Build."), ("builder-2", "Build.")]);
    dirty_copy(&k);
    let (core, rt) = core(&k, vec![live("builder-2", "t-old", true)], "");
    let err = agenttools::restart(&k.teams, &rt, "shop", "builder-2").unwrap_err();
    assert!(err.message.contains("has changes that aren't saved yet"), "{err:?}");
    assert_eq!(core.calls("terminal.kill"), Vec::<Value>::new());
}

/// Review: a coding agent no longer on this Mac is refused before the agent stops.
#[test]
fn restart_refuses_a_missing_coding_agent_before_stopping() {
    let roles =
        LEAD_AND_ADDED.replace("name = \"builder-2\"\nagent = \"claude\"", "name = \"builder-2\"\nagent = \"codex\"");
    let k = kit(&roles, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder-2", "t-old", true)], "");
    let err = agenttools::restart(&k.teams, &rt, "shop", "builder-2").unwrap_err();
    assert!(err.message.starts_with("not installed: codex."), "{err:?}");
    assert_eq!(core.calls("terminal.kill"), Vec::<Value>::new());
}
