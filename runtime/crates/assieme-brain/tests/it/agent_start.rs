//! Adding, starting and restarting one agent against a fake core (bug log of 8 December 2026, rows 12, 16, 17, 22,
//! 23 and 24). Its own file: each test points HOME, XDG_STATE_HOME and PATH at its own folder, one at a time.
use crate::testkit;
use assieme_brain::newteam::Starter;
use assieme_brain::runtime::Runtime;
use assieme_brain::{agenttools, preset, team, worktree};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use std::time::Duration;

pub(crate) struct Kit {
    _env: MutexGuard<'static, ()>,
    pub(crate) t: testkit::Temp,
    pub(crate) teams: PathBuf,
}

/// A team "shop" in a fresh repository, its roles as `roles` (TOML), and a `claude` and a `gemini` on PATH that do
/// nothing (no `codex`).
fn kit(roles: &str, briefs: &[(&str, &str)]) -> Kit {
    kit_with(roles, briefs, &["claude", "gemini"])
}

/// [`kit`] with these agents on PATH.
pub(crate) fn kit_with(roles: &str, briefs: &[(&str, &str)], clis: &[&str]) -> Kit {
    let env = testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = testkit::Temp::new();
    t.set_env();
    let bin = t.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for cli in clis {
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

pub(crate) fn answers(terminals: Vec<Value>) -> HashMap<&'static str, Value> {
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

pub(crate) fn core(k: &Kit, terminals: Vec<Value>, bad: &'static str) -> (testkit::FakeCore, Runtime) {
    let sock = k.t.0.join("core.sock");
    (testkit::FakeCore::start_failing(&sock, answers(terminals), bad), Runtime::new("t", Some(sock)))
}

pub(crate) fn load(teams: &Path) -> preset::Team {
    preset::load(&teams.join("shop"), true).unwrap()
}

pub(crate) fn texts_to(core: &testkit::FakeCore, address: &str) -> Vec<String> {
    core.calls("terminal.send")
        .iter()
        .filter(|p| p["terminal"] == address)
        .map(|p| p["text"].as_str().unwrap_or("").to_string())
        .collect()
}

const DRAFT: &str = "Not typed: a person's unsent text is in the prompt.";
const ONE: &str = "[[role]]\nname = \"planner\"\nagent = \"claude\"\njob = \"plans\"\n";

/// `planner` runs on, its brief kept until the person's text is gone.
fn waits_for_text(core: &testkit::FakeCore, rt: &Runtime, address: &str, got: &[team::Started]) {
    let line = "You have unsent text in planner's prompt. It gets its brief once you send or clear it.";
    assert_eq!((got[0].state.as_str(), got[0].note.as_str()), ("needs-you", line), "{got:?}");
    assert!(core.calls("terminal.kill").is_empty(), "stopped");
    assert_eq!(team::pending_brief(rt, address), Some(false), "no brief is kept");
    assert!(team::brief_waits(rt, address));
}

#[test]
fn text_in_a_new_agents_prompt_does_not_stop_it() {
    let k = kit(ONE, &[("planner", "Plan.")]);
    let (core, rt) = core(&k, vec![], "");
    core.refuse("terminal.send", "draft", DRAFT);
    let got = team::start(&load(&k.teams), None, &rt, &|_| true, None).unwrap();
    waits_for_text(&core, &rt, "t-new", &got);
}

#[test]
fn a_refused_key_at_a_first_run_prompt_does_not_stop_it() {
    let trust = "Do you trust the files in this folder?\n ❯ 1. Yes, I trust this folder\n 2. No, exit";
    for screen in ["Choose your color scheme:", trust] {
        let k = kit(ONE, &[("planner", "Plan.")]);
        let (core, rt) = core(&k, vec![], "");
        core.answer("terminal.read", json!({"text": screen}));
        core.refuse("terminal.keys", "draft", DRAFT);
        let got = team::start(&load(&k.teams), None, &rt, &|_| true, None).unwrap();
        waits_for_text(&core, &rt, "t-new", &got);
    }
}

/// The same for an agent started again in its conversation, whose message goes once the whole team is back.
#[test]
fn a_refused_key_does_not_stop_a_returning_agent() {
    let k = kit(ONE, &[("planner", "Plan.")]);
    let (core, rt) = core(&k, vec![], "");
    core.answer("terminal.read", json!({"text": "Choose your color scheme:"}));
    core.refuse("terminal.keys", "draft", DRAFT);
    let tm = load(&k.teams);
    let back =
        team::Back { role: tm.roles[0].clone(), cwd: tm.project.clone(), first: team::First::Say("Carry on.".into()) };
    let got = team::start_back(&tm, &rt, "1", 0, &[back], &|_| {});
    waits_for_text(&core, &rt, "t-new", &got);
    assert!(team::owes_message(&rt, "t-new"));
}

#[test]
fn text_in_a_live_agents_prompt_keeps_its_brief() {
    let k = kit(ONE, &[("planner", "Plan.")]);
    let (core, rt) = core(&k, vec![live("planner", "t7", false)], "");
    core.refuse("terminal.send", "draft", DRAFT);
    let got = team::start(&load(&k.teams), None, &rt, &|_| true, None).unwrap();
    waits_for_text(&core, &rt, "t7", &got);
}

#[test]
fn a_brief_behind_text_goes_in_once_it_is_gone() {
    let k = kit(ONE, &[("planner", "Plan.")]);
    let (core, rt) = core(&k, vec![], "");
    core.refuse("terminal.send", "draft", DRAFT);
    team::start(&load(&k.teams), None, &rt, &|_| true, None).unwrap();
    let sends = || texts_to(&core, "t-new");
    testkit::wait_until("a second try", Duration::from_secs(20), || sends().len() == 2);
    assert!(team::brief_waits(&rt, "t-new"));
    core.answer("terminal.send", json!({}));
    testkit::wait_until("its brief", Duration::from_secs(20), || team::pending_brief(&rt, "t-new").is_none());
    assert_eq!(core.calls("terminal.label")[0]["labels"]["assieme.briefed"], "1");
    assert!(!team::brief_waits(&rt, "t-new"));
    let tried = sends().len();
    std::thread::sleep(Duration::from_secs(3)); // longer than a watcher's round
    assert!(sends().len() == tried && sends().iter().all(|t| t.contains("Plan.")), "{:?}", sends());
}

#[test]
fn a_note_to_a_parent_is_held_behind_text() {
    use assieme_brain::quiet;
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    core.refuse("terminal.send", "draft", "Not typed: a person's unsent text is in the prompt.");
    let first = quiet::Sender { name: "you", caller: None };
    quiet::send_or_hold(&rt, "t-lead", "first", &first).unwrap();
    core.answer("terminal.send", json!({})); // the new agent's own prompt is empty
    team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap();
    let held = quiet::draft_notes("t", "t-lead");
    assert_eq!(held.len(), 2, "{held:?}");
    assert_eq!(held[1]["from"], "Assieme");
    assert!(held[1]["text"].as_str().unwrap().contains("builder-2 now reports to you"), "{held:?}");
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
    assert!(!brief.contains("end your turn now"), "the wait line came after its task: {brief}");
    assert_eq!(texts_to(&core, "t-lead"), Vec::<String>::new(), "the lead was told it waits for work");
}

/// 27 Dec: with a second reviewer the lead hands out the reviews again, which it and the builder are told.
#[test]
fn an_added_reviewer_changes_the_lines_of_the_running_agents() {
    let role = |name: &str, more: &str| {
        format!("[[role]]\nname = \"{name}\"\nagent = \"claude\"\nkind = \"{name}\"\n{more}\n")
    };
    let under = "parent = \"planner\"";
    let read = "checkout = \"read-only\"";
    let team = [role("planner", read), role("builder", under), role("reviewer", &format!("{under}\n{read}"))].concat();
    let k = kit(&team, &[("planner", "Plan."), ("builder", "Build."), ("reviewer", "Review.")]);
    let (_core, rt) = core(&k, vec![live("planner", "t1", true), live("builder", "t2", true)], "");
    let starter = assieme_brain::newteam::Starter::new(rt, k.teams, Box::new(std::collections::BTreeSet::new));
    let new = json!({"name": "second", "agent": "claude", "kind": "reviewer", "parent": "planner"});
    let (done, got) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(starter.add_agent("shop", &new).map(drop).map_err(|e| format!("{e:?}"))));
    got.recv_timeout(Duration::from_secs(20)).expect("adding an agent hangs").unwrap();
    assert_eq!(assieme_brain::agenttools::waiting(), 2, "the planner and the builder");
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

/// `add_agent_with`: what it prepares in the new copy is there when the agent starts; an error leaves no agent.
#[test]
fn an_agent_starts_with_what_was_prepared_in_its_copy() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    let starter = Starter::new(rt, k.teams.clone(), Box::new(BTreeSet::new));
    let role = json!({"name": "builder-3", "agent": "claude", "kind": "builder"});
    let copy = k.t.0.join("proj/.assieme/worktrees/builder-3");
    let no = starter.add_agent_with("shop", &role, &|path| {
        assert!(Path::new(path).join(".git").exists());
        std::fs::write(Path::new(path).join("half.txt"), "x").unwrap();
        let detail = Some("git revert\nfatal: x".into());
        Err(assieme_brain::server::BrainError { message: "Not now.".into(), detail })
    });
    let no = no.unwrap_err();
    assert_eq!((&*no.message, &*no.detail), ("Not now.", "git revert\nfatal: x"), "git's own words stay");
    assert!(!copy.exists() && load(&k.teams).roles.iter().all(|r| r.name != "builder-3"));
    assert!(core.calls("terminal.run").is_empty());
    starter
        .add_agent_with("shop", &role, &|path| {
            std::fs::write(Path::new(path).join("half.txt"), "x")
                .map_err(|e| assieme_brain::server::BrainError::new(e.to_string()))
        })
        .unwrap();
    wait_done(&starter);
    assert_eq!(starter.records()[0]["roles"][0]["state"], "running", "{:?}", starter.records());
    assert!(copy.join("half.txt").is_file());
}

pub(crate) fn wait_done(starter: &Starter) {
    testkit::wait_until("the start", Duration::from_secs(10), || starter.records().iter().all(|r| r["done"] == true));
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
    let mut old = live("builder-2", "t-old", true);
    old["parent"] = json!("t-lead");
    let (core, rt) = core(&k, vec![old], "");
    let tm = load(&k.teams);
    let mut role = tm.roles.iter().find(|r| r.name == "builder-2").unwrap().clone();
    (role.cont, role.keep_changes) = (true, true);
    assert!(worktree::ensure(&tm, &role).is_ok(), "a resuming agent's copy is used as it is");
    assert_eq!(agenttools::restart(&k.teams, &rt, "shop", "builder-2").unwrap()["ok"], true);
    assert_eq!(core.calls("terminal.kill"), vec![json!({"terminal": "t-old", "caller": "t-lead", "detached": true})]);
    restarted(&core);
}

/// The restart's own thread has listed the team's terminals: past that it only decides, so the test may end.
fn restarted(core: &testkit::FakeCore) {
    testkit::wait_until("starting the agent again", Duration::from_secs(5), || core.calls("terminal.list").len() >= 2);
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

pub(crate) const REVIEW: &str = "Hooks need review\n 3 hooks are new or changed.";

/// The briefs sent to `address`, once `want` texts have gone there (at most 20 s).
fn briefs_to(core: &testkit::FakeCore, address: &str, want: usize) -> Vec<String> {
    testkit::wait_until("the briefs", Duration::from_secs(20), || texts_to(core, address).len() >= want);
    texts_to(core, address).into_iter().filter(|t| t.contains("Your assieme tools")).collect()
}

/// A start of builder-2 that stops at Codex's hook review: needs-you, no brief yet.
fn at_review(k: &Kit, core: &testkit::FakeCore, rt: &Runtime) {
    core.answer("terminal.read", json!({"text": REVIEW}));
    let got = team::start(&load(&k.teams), None, rt, &|_| true, Some("builder-2")).unwrap();
    assert_eq!(got[0].state, "needs-you", "{got:?}");
    assert!(texts_to(core, "t-new").is_empty(), "no brief while the review is up");
}

/// Row 44 (11 Dec): a start that stops at Codex's hook review, which the person answers, still sends the brief once
/// the agent's prompt is clear.
#[test]
fn an_agent_gets_its_brief_after_the_person_answers_its_start_prompt() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    at_review(&k, &core, &rt);
    core.answer("terminal.read", json!({"text": "> "})); // the person chose: its prompt is empty
    assert_eq!(briefs_to(&core, "t-new", 1).len(), 1);
    let briefed = core.calls("terminal.label");
    assert!(briefed.iter().any(|p| p["terminal"] == "t-new" && p["labels"]["assieme.briefed"] == "1"), "{briefed:?}");
}

/// Review of row 44, 7: a terminal id repeats across cores; each core's agent is watched, and briefed.
#[test]
fn the_same_terminal_id_on_two_cores_gets_two_briefs() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (one, rt_one) = core(&k, vec![live("builder", "t-lead", true)], "");
    let sock = k.t.0.join("core2.sock");
    let two = testkit::FakeCore::start(&sock, answers(vec![live("builder", "t-lead", true)]));
    let rt_two = Runtime::new("other", Some(sock));
    at_review(&k, &one, &rt_one);
    at_review(&k, &two, &rt_two);
    one.answer("terminal.read", json!({"text": "> "}));
    two.answer("terminal.read", json!({"text": "> "}));
    assert_eq!(briefs_to(&one, "t-new", 1).len(), 1);
    assert_eq!(briefs_to(&two, "t-new", 1).len(), 1);
}

/// Review of row 44, 3: a core that fails to answer once doesn't end the watch.
#[test]
fn a_brief_still_goes_after_the_core_failed_to_answer() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    at_review(&k, &core, &rt);
    core.forget("terminal.get"); // an error, as a core timing out
    let before = core.calls("terminal.get").len();
    // at the second look in the outage, the first has failed
    testkit::wait_until("two looks", Duration::from_secs(20), || core.calls("terminal.get").len() >= before + 2);
    core.answer("terminal.get", json!({"state": "live", "status": {"state": "idle"}, "labels": {}}));
    core.answer("terminal.read", json!({"text": "> "}));
    assert_eq!(briefs_to(&core, "t-new", 1).len(), 1);
}

/// Review of row 44: briefed by something else (Start again in another process), the watcher sends nothing.
#[test]
fn an_agent_briefed_elsewhere_gets_no_second_brief() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    at_review(&k, &core, &rt);
    core.answer(
        "terminal.get",
        json!({"state": "live", "status": {"state": "idle"}, "labels": {"assieme.briefed": "1"}}),
    );
    core.answer("terminal.read", json!({"text": "> "}));
    // a brief would be typed before its entry goes, so none has gone once the entry has
    testkit::wait_until("dropping the entry", Duration::from_secs(20), || team::pending_brief(&rt, "t-new").is_none());
    assert!(texts_to(&core, "t-new").is_empty());
}

/// Review of row 44, 5: the brief is the one saved when it goes, not when the start stopped.
#[test]
fn an_edit_while_the_prompt_is_up_is_in_the_brief() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    at_review(&k, &core, &rt);
    std::fs::write(k.teams.join("shop/builder-2.md"), "Build the new way.\n").unwrap();
    core.answer("terminal.read", json!({"text": "> "}));
    let sent = briefs_to(&core, "t-new", 1);
    assert!(sent.len() == 1 && sent[0].contains("Build the new way."), "{} briefs", sent.len());
}

/// Where the brain keeps briefs still to send.
fn pending_file() -> PathBuf {
    assieme_brain::quiet::state_dir().join("briefs/.pending/pending.json")
}

/// A brief a brain left unsent: builder-2 at `sock`'s t-new, `extra` over the usual fields.
pub(crate) fn leave_pending(sock: &Path, folder: &Path, extra: Value) {
    let mut entry = json!({"session": "t", "sock": sock, "address": "t-new", "folder": folder, "role": "builder-2",
        "task": null, "goal": false, "cont": false, "trusted": false, "since_ms": jiff::Timestamp::now().as_millisecond(),
        "sent": false});
    entry.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    std::fs::create_dir_all(pending_file().parent().unwrap()).unwrap();
    std::fs::write(pending_file(), json!({format!("t|{}|t-new", sock.display()): entry}).to_string()).unwrap();
}

/// Review of row 44, 4: a brain started again carries on with the briefs the last one had not sent.
#[test]
fn a_brain_started_again_sends_the_brief_the_last_one_could_not() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    core.answer("terminal.read", json!({"text": "> "}));
    leave_pending(&rt.sock, &k.teams.join("shop"), json!({}));
    assert_eq!(team::pending_brief(&rt, "t-new"), Some(false));
    team::rearm();
    assert_eq!(briefs_to(&core, "t-new", 1).len(), 1);
}

/// Second review of row 44, 2: a terminal id given again (a core that lost its state) is another agent; the brief
/// left for the first one is not typed into it.
#[test]
fn a_brief_left_for_an_earlier_terminal_of_that_id_is_not_sent_to_a_new_one() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    core.answer("terminal.get", json!({"state": "live", "status": {"state": "idle"}, "labels": {}, "created_ms": 2}));
    core.answer("terminal.read", json!({"text": "> "}));
    leave_pending(&rt.sock, &k.teams.join("shop"), json!({"created_ms": 1}));
    team::rearm();
    // a brief would be typed before its entry goes, so none has gone once the entry has
    testkit::wait_until("dropping the entry", Duration::from_secs(20), || team::pending_brief(&rt, "t-new").is_none());
    assert!(texts_to(&core, "t-new").is_empty());
}

/// Second review of row 44, 2: a new start of that id replaces the earlier terminal's entry, and gets its brief.
#[test]
fn a_new_terminal_of_a_reused_id_replaces_the_earlier_entry() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    core.answer("terminal.get", json!({"state": "live", "status": {"state": "idle"}, "labels": {}, "created_ms": 2}));
    leave_pending(&rt.sock, &k.teams.join("shop"), json!({"created_ms": 1, "since_ms": 0}));
    at_review(&k, &core, &rt);
    core.answer("terminal.read", json!({"text": "> "}));
    assert_eq!(briefs_to(&core, "t-new", 1).len(), 1);
}

/// Third review of row 44, 1: a core starting again (an update) has no socket for a moment; its agents live on,
/// and still get their brief.
#[test]
fn a_brief_still_goes_after_its_core_started_again() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    at_review(&k, &core, &rt);
    std::fs::remove_file(&rt.sock).unwrap(); // the core stops
    std::thread::sleep(Duration::from_secs(5)); // the outage: the watcher looks every 2 s and finds no socket
    let again = testkit::FakeCore::start(&rt.sock, answers(vec![live("builder", "t-lead", true)]));
    assert_eq!(briefs_to(&again, "t-new", 1).len(), 1);
    drop(core);
}

/// Third review of row 44, 2: an entry made when the core couldn't say which terminal it was still briefs it.
#[test]
fn a_brief_whose_terminal_was_not_known_still_goes() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    core.answer("terminal.get", json!({"state": "live", "status": {"state": "idle"}, "labels": {}, "created_ms": 5}));
    core.answer("terminal.read", json!({"text": "> "}));
    leave_pending(&rt.sock, &k.teams.join("shop"), json!({"created_ms": null}));
    team::rearm();
    assert_eq!(briefs_to(&core, "t-new", 1).len(), 1);
}

/// Second review of row 44, 3: a brief typed a day ago whose label never took stays recorded: Start again types
/// nothing, and the window counts it as briefed.
#[test]
fn a_typed_brief_stays_recorded_however_long_its_label_fails() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let sock = k.t.0.join("core.sock");
    let terminals = vec![live("builder", "t-lead", true), live("builder-2", "t-new", false)];
    let core = testkit::FakeCore::start_failing(&sock, answers(terminals), "assieme.briefed");
    let rt = Runtime::new("t", Some(sock.clone()));
    leave_pending(&sock, &k.teams.join("shop"), json!({"sent": true, "since_ms": 0}));
    team::rearm();
    // nothing to wait for: a day-old entry's first look is 5 minutes away, and a wrong drop would come at once
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(team::pending_brief(&rt, "t-new"), Some(true));
    team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap();
    assert!(texts_to(&core, "t-new").is_empty());
}

/// Second review of row 44, 4: a team named "pending" keeps its brief beside the briefs still to send.
#[test]
fn a_team_named_pending_keeps_its_brief() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    assieme_brain::brief::save("pending", Some("Ship it."), None).unwrap();
    at_review(&k, &core, &rt);
    assert_eq!(assieme_brain::brief::load("pending")["goal"], "Ship it.");
}

/// Review of row 44, 2: a brief typed whose label could not be set is not typed again by the next start.
#[test]
fn a_typed_brief_is_not_typed_again_when_its_label_failed() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let sock = k.t.0.join("core.sock");
    let terminals = vec![live("builder", "t-lead", true), live("builder-2", "t-new", false)];
    let core = testkit::FakeCore::start_failing(&sock, answers(terminals), "assieme.briefed");
    let rt = Runtime::new("t", Some(sock));
    for _ in 0..2 {
        let got = team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap();
        assert_eq!(got[0].state, "running", "{got:?}");
    }
    assert_eq!(texts_to(&core, "t-new").len(), 1);
    assert_eq!(core.calls("terminal.kill"), Vec::<Value>::new());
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
    assert!(!again.contains("fix the login") && again.contains("end your turn now"), "{again}");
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

/// §16: "Move remaining work to Claude Code" turns each running Codex agent into Claude Code in its own copy, and
/// leaves the others alone.
#[test]
fn moving_codex_work_to_claude_code_restarts_only_the_codex_agents() {
    let roles = "[[role]]\nname = \"builder\"\nagent = \"claude\"\njob = \"builds\"\n\n\
                 [[role]]\nname = \"codex-1\"\nagent = \"codex\"\nmodel = \"gpt-5-codex\"\njob = \"builds\"\nparent = \"builder\"\n";
    let k = kit(roles, &[("builder", "Build."), ("codex-1", "Build.")]);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true), live("codex-1", "t-codex", true)], "");
    assert_eq!(agenttools::move_kind(&k.teams, &rt, "shop", "codex").unwrap()["ok"], true);
    assert_eq!(core.calls("terminal.kill"), vec![json!({"terminal": "t-codex", "detached": true})]);
    let moved = load(&k.teams).roles.into_iter().find(|r| r.name == "codex-1").unwrap();
    assert_eq!((moved.agent.as_str(), moved.model), ("claude", None));
    restarted(&core);
    assert_eq!(agenttools::move_kind(&k.teams, &rt, "shop", "gemini").unwrap()["ok"], false, "none of that kind runs");
}

/// F83: the new agent carries on with unsaved changes, and one whose copy can't be used stops nobody.
#[test]
fn moving_work_keeps_unsaved_changes_and_refuses_before_stopping() {
    let roles = "[[role]]\nname = \"builder\"\nagent = \"claude\"\njob = \"builds\"\n\n\
                 [[role]]\nname = \"builder-2\"\nagent = \"codex\"\njob = \"builds\"\nparent = \"builder\"\n";
    let k = kit(roles, &[("builder", "Build."), ("builder-2", "Build.")]);
    dirty_copy(&k);
    let (core, rt) = core(&k, vec![live("builder", "t-lead", true), live("builder-2", "t-codex", true)], "");
    let copy = worktree::folder(&load(&k.teams), &load(&k.teams).roles[1]);
    let git = |args: &[&str]| assert!(worktree::run(&copy, args).ok, "{args:?}");
    git(&["switch", "-qc", "elsewhere"]); // its copy is on other work: no start can use it
    let err = agenttools::move_kind(&k.teams, &rt, "shop", "codex").unwrap_err();
    assert!(err.message.contains("builder-2's copy is on elsewhere"), "{err:?}");
    assert_eq!(core.calls("terminal.kill"), Vec::<Value>::new());
    assert_eq!(load(&k.teams).roles[1].agent, "codex");
    git(&["switch", "-q", "assieme/shop/builder-2"]);
    // it is gone from the list once it has been stopped
    core.answer_each("terminal.list", |n, _| {
        let codex = (n == 1).then(|| live("builder-2", "t-codex", true));
        json!({"terminals": codex.into_iter().chain([live("builder", "t-lead", true)]).collect::<Vec<_>>()})
    });
    assert_eq!(agenttools::move_kind(&k.teams, &rt, "shop", "codex").unwrap()["ok"], true);
    testkit::wait_until("it starts as Claude Code", Duration::from_secs(5), || core.calls("terminal.run").len() == 1);
    assert!(Path::new(&copy).join("half-done.txt").exists());
}

/// Row 80: an agent whose program was away for a moment (Claude Code replacing itself) is started once more; one that
/// ends for another reason isn't.
#[test]
fn an_agent_whose_program_was_being_replaced_is_started_once_more() {
    for (screen, starts) in [("env: claude: No such file or dir\nectory", 2), ("Invalid API key", 1)] {
        let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
        let (core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
        core.answer("terminal.get", json!({"state": "finished"}));
        core.answer("terminal.read", json!({"text": screen}));
        let got = team::start(&load(&k.teams), None, &rt, &|_| true, Some("builder-2")).unwrap();
        assert_eq!(got[0].state, "exited", "{got:?}");
        assert_eq!(core.calls("terminal.run").len(), starts, "{screen}");
    }
}

/// Row 81: Activity offers Stop on an added agent only while it runs.
#[test]
fn activity_offers_stop_only_on_an_added_agent_that_still_runs() {
    let k = kit(LEAD_AND_ADDED, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (_core, rt) = core(&k, vec![live("builder-2", "t-2", true)], "");
    let row = |agent: &str| json!({"team": "shop", "agent": agent, "action": "add_agent", "undo": {"label": "Stop"}});
    let rows = json!({"rows": [row("builder-2"), row("builder-3")]});
    let got = assieme_brain::activity::without_stopped(rows.clone(), &rt);
    assert_eq!(got["rows"][0]["undo"]["label"], "Stop");
    assert!(got["rows"][1]["undo"].is_null(), "{got}");
    let gone = Runtime::new("t", Some(k.t.0.join("gone.sock")));
    assert_eq!(assieme_brain::activity::without_stopped(rows.clone(), &gone), rows, "no answer changes no row");
}

/// "Gave 2 agents their own copy", "Gave each agent the instructions for its role": the rows keep the numbers.
#[test]
fn a_start_keeps_how_many_agents_it_was_about() {
    let k = kit("", &[]);
    let (_core, rt) = core(&k, vec![], "");
    let starter = Starter::new(rt, k.teams.clone(), Box::new(BTreeSet::new));
    let role = |name: &str| json!({"name": name, "agent": "claude", "job": "builds", "brief": "Build."});
    let project = k.t.0.join("proj");
    let practices = json!({});
    let roles = [role("builder"), role("builder-2")];
    starter.start(project.to_str().unwrap(), "", &roles, &practices, Some("fresh"), None, &[]).unwrap();
    testkit::wait_until("the start", Duration::from_secs(20), || starter.records()[0]["done"] == true);
    let rows = assieme_brain::activity::list_rows(Some("fresh"), "auto", None, None);
    let count = |action: &str| {
        rows["rows"].as_array().unwrap().iter().find(|r| r["action"] == action).map(|r| r["count"].clone())
    };
    assert_eq!(count("start_copies"), Some(json!(2)), "{rows}");
    assert_eq!(count("start_rules"), Some(json!(2)), "{rows}");
}

/// What the team's setup script writes in the copies this start made doesn't stop the start; the same files found in
/// a copy at a later start could be anyone's, so that start is refused.
#[test]
fn a_setup_script_that_writes_a_file_does_not_stop_the_start() {
    let k = kit("", &[]);
    let (core, rt) = core(&k, vec![], "");
    let starter = Starter::new(rt, k.teams.clone(), Box::new(BTreeSet::new));
    let project = k.t.0.join("proj");
    let roles = [json!({"name": "builder", "agent": "claude", "job": "builds", "brief": "Build."})];
    let scripts = [("setup".to_string(), "echo made > made.txt".to_string())].into();
    let start = || {
        let project = project.to_str().unwrap();
        starter.start(project, "", &roles, &json!({}), Some("fresh"), Some(&scripts), &["setup".into()])
    };
    start().unwrap();
    testkit::wait_until("the start", Duration::from_secs(20), || starter.records()[0]["done"] == true);
    let rec = starter.records()[0].clone();
    assert_eq!((&rec["error"], core.calls("terminal.run").len()), (&Value::Null, 1), "{rec}");
    assert!(project.join(".assieme/worktrees/builder/made.txt").is_file());
    let again = start().unwrap_err();
    assert!(again.message.contains("builder's copy has changes that aren't saved yet"), "{}", again.message);
}

/// The private files the person ticked are kept with the team: an agent added later and the next start get them. Any
/// other way to start a team brings none, whatever its agents say.
#[test]
fn ticked_private_files_stay_with_the_team() {
    let k = kit("", &[]);
    let (_core, rt) = core(&k, vec![], "");
    let starter = Starter::new(rt, k.teams.clone(), Box::new(BTreeSet::new));
    let project = k.t.0.join("proj");
    std::fs::write(project.join(".env"), "KEY=1").unwrap();
    let roles = [json!({"name": "lead", "agent": "claude", "job": "", "brief": "Build.", "private_files": ["a.txt"]})];
    let done = |team: &str| {
        testkit::wait_until("the start", Duration::from_secs(20), || {
            starter.records().iter().any(|r| r["team"] == team && r["done"] == true)
        });
        let tm = assieme_brain::preset::load(&k.teams.join(team), true).unwrap();
        tm.roles.iter().map(|r| r.private_files.clone()).collect::<Vec<_>>()
    };
    let p = project.to_str().unwrap();
    starter.start(p, "", &roles, &json!({}), Some("crew"), None, &[]).unwrap();
    assert_eq!(done("crew"), [vec![] as Vec<String>], "only the person's tick counts");
    let env = [".env".to_string()];
    starter.start_with_private(p, "", &roles, &json!({}), Some("crew"), None, &[], &env).unwrap();
    assert_eq!(done("crew"), [env.to_vec()]);
    assert_eq!(std::fs::read_to_string(project.join(".assieme/worktrees/lead/.env")).unwrap(), "KEY=1");
    starter.start_again("crew", "").unwrap();
    assert_eq!(done("crew"), [env.to_vec()]);
}

#[test]
fn an_agent_added_later_gets_the_teams_private_files_and_no_others() {
    let roles = LEAD_AND_ADDED.replacen("job =", "private_files = [\".env\"]\njob =", 1);
    let k = kit(&roles, &[("builder", "Build."), ("builder-2", "Build.")]);
    let (_core, rt) = core(&k, vec![live("builder", "t-lead", true)], "");
    let starter = Starter::new(rt, k.teams.clone(), Box::new(BTreeSet::new));
    let project = k.t.0.join("proj");
    std::fs::write(project.join(".env"), "KEY=1").unwrap();
    std::fs::write(project.join("id_rsa"), "key").unwrap();
    let asked = json!({"name": "builder-3", "agent": "claude", "kind": "builder", "private_files": ["id_rsa"]});
    starter.add_agent("shop", &asked).unwrap();
    wait_done(&starter);
    let copy = project.join(".assieme/worktrees/builder-3");
    assert_eq!((copy.join(".env").exists(), copy.join("id_rsa").exists()), (true, false));
    let of = |name: &str| load(&k.teams).roles.into_iter().find(|r| r.name == name).unwrap().private_files;
    assert_eq!(of("builder-3"), [".env"]);
}
