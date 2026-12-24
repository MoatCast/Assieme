//! The person's board changes: Edit…, Remove and their Undo; and what a card keeps while its agent and its branch move
//! it. Each test sets the process environment.
use crate::testkit;
use assieme_brain::answers::Answers;
use assieme_brain::newteam::Starter;
use assieme_brain::runtime::Runtime;
use assieme_brain::{review::Review, tasks, teammap::Brain};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::sync::Arc;

/// A board whose agent at any address is `builder` of team "t"; no core answers it.
fn board(t: &testkit::Temp) -> tasks::Board {
    t.set_env();
    let rt = Runtime::new("t", Some(t.0.join("core.sock")));
    let teams = assieme_brain::newteam::teams_dir();
    let starter = Arc::new(Starter::new(rt.clone(), teams.clone(), Box::new(Default::default)));
    let (claude, codex) = (t.0.join("claude"), t.0.join("codex"));
    let brain = Arc::new(Brain::new(claude, codex, rt.clone(), starter, Arc::new(Answers::new())));
    let me = |_: &str| Some(("t".to_string(), "builder".to_string(), json!({})));
    tasks::Board::new(brain, Arc::new(Review::new(rt, teams)), Box::new(me))
}

fn card(id: &str) -> Value {
    let all = tasks::board("t")["cards"].as_array().unwrap().clone();
    all.into_iter().find(|c| c["id"] == id).unwrap()
}

fn at(ms: i64) -> Option<Timestamp> {
    Some(Timestamp::from_millisecond(ms).unwrap())
}

/// A card for builder, in Doing, with the person's note "Cap at 6 s".
fn noted(b: &tasks::Board) -> String {
    let c = b.add("t", "Retry backoff", None, "Cap at 6 s").unwrap();
    let id = c["card"]["id"].as_str().unwrap().to_string();
    b.assign("t", &id, Some("builder")).unwrap();
    b.task_set("t3", &id, "doing", "Reading the client", false).unwrap();
    id
}

#[test]
fn a_card_keeps_the_persons_note_beside_what_is_said() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let id = noted(&b);
    let said = |want: &str| {
        let c = card(&id);
        assert_eq!((&c["note"], &c["said"]), (&json!("Cap at 6 s"), &json!(want)), "{c}");
    };
    said("Reading the client");
    let later = Timestamp::now().as_millisecond() + 5000;
    assert!(tasks::committed("t", "builder", later, at(later)));
    said("Committed. Ready to review.");
    tasks::merged("t", "builder", "main", "m1", None);
    said("merged into main");
    tasks::unmerged("t", "m1", None);
    said("Committed. Ready to review.");
    tasks::discarded("t", "builder", None, &[], None);
    said("Its work was discarded.");
    let listed = b.tasks("t3").unwrap();
    assert_eq!(listed["tasks"][0]["note"], "Cap at 6 s", "an agent reads the notes too: {listed}");
    assert_eq!(listed["tasks"][0]["said"], "Its work was discarded.");
}

#[test]
fn notes_are_kept_whole_or_refused() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let long = format!("Place: src/pay.rs:40\n\n{}", "word ".repeat(180)).trim().chars().take(900).collect::<String>();
    let c = b.add("t", "Retry backoff", None, &long).unwrap()["card"].clone();
    assert_eq!(card(c["id"].as_str().unwrap())["note"], long.trim(), "with its line breaks");
    let too_long = "x".repeat(2001);
    let refused = "Notes can have up to 2,000 characters.";
    assert_eq!(b.add("t", "Another", None, &too_long).unwrap_err().message, refused);
    assert_eq!(tasks::board("t")["cards"].as_array().unwrap().len(), 1, "a refused task adds no card");
    let id = c["id"].as_str().unwrap();
    assert_eq!(tasks::change("t", id, None, Some(&too_long)).unwrap_err().message, refused);
    assert_eq!(card(id)["note"], long.trim());
    assert_eq!(tasks::change("t", id, None, Some(&"x".repeat(2000))).unwrap()["note"], "x".repeat(2000));
}

#[test]
fn a_card_knows_when_its_work_was_finished() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let id = noted(&b);
    let later = Timestamp::now().as_millisecond() + 5000;
    assert!(card(&id)["finished_ms"].is_null());
    tasks::committed("t", "builder", later, at(later));
    assert_eq!(card(&id)["finished_ms"], later);
    tasks::merged("t", "builder", "main", "m1", at(later + 1000));
    assert_eq!(card(&id)["finished_ms"], later, "kept from Review to Done");
    tasks::unmerged("t", "m1", None);
    tasks::discarded("t", "builder", None, &[], None);
    assert!(card(&id).get("finished_ms").is_none(), "{}", card(&id));
    tasks::r#move("t", &id, "done", None, false, at(later)).unwrap();
    assert_eq!(card(&id)["finished_ms"], later);
}

/// Only the person's own move to Done closes a card.
#[test]
fn closed_is_the_persons_move_to_done() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let id = noted(&b);
    let closed = || card(&id)["closed_ms"].is_i64();
    tasks::merged("t", "builder", "main", "m1", None);
    assert!(!closed(), "a merge isn't the person's move");
    b.r#move("t", &id, "done").unwrap();
    assert!(!closed(), "it was in Done already");
    b.r#move("t", &id, "doing").unwrap();
    b.task_set("t3", &id, "done", "", false).unwrap();
    assert_eq!((card(&id)["status"].as_str(), closed()), (Some("done"), false), "nor is its agent's word");
    b.r#move("t", &id, "todo").unwrap();
    b.r#move("t", &id, "done").unwrap();
    assert!(closed());
    b.r#move("t", &id, "review").unwrap();
    assert!(card(&id).get("closed_ms").is_none(), "{}", card(&id));
    b.r#move("t", &id, "done").unwrap();
    b.undo("t", &id).unwrap();
    assert!(!closed(), "Undo takes the move back");
}

#[test]
fn one_commit_finishes_one_card() {
    let t = testkit::Temp::new();
    t.set_env();
    let ids: Vec<String> = (0..3)
        .map(|n| tasks::add("t", &format!("Fix {n}"), Some("builder"), "you", at(1_000_000)).unwrap())
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect();
    let now = |s: i64| at(s * 1000);
    let columns = || ids.iter().map(|id| card(id)["status"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert!(!tasks::committed("t", "builder", 2_000_999, now(2001)));
    assert_eq!(columns(), ["todo", "todo", "todo"], "no card is meant more than another");
    tasks::r#move("t", &ids[1], "doing", None, false, now(2002)).unwrap();
    assert!(tasks::committed("t", "builder", 2_010_999, now(2011)));
    assert_eq!(columns(), ["todo", "review", "todo"]);
    // one card is left open: the commit that finished the other doesn't finish it too, at any later look
    tasks::r#move("t", &ids[2], "done", None, false, now(2012)).unwrap();
    assert!(!tasks::committed("t", "builder", 2_010_999, now(2013)));
    assert_eq!(columns(), ["todo", "review", "done"]);
    assert!(tasks::committed("t", "builder", 2_020_999, now(2021)), "a later commit does");
    assert_eq!(columns(), ["review", "review", "done"]);
}

#[test]
fn edit_and_remove_can_be_undone_once() {
    let t = testkit::Temp::new();
    let dir = t.0.clone();
    unsafe { std::env::set_var("XDG_STATE_HOME", &dir) };
    let c = tasks::add("t", "Retry backoff", None, "you", None).unwrap();
    let id = c["id"].as_str().unwrap();
    let edited = tasks::change("t", id, Some("Retry backoff for payments"), Some("Cap at 6 s")).unwrap();
    assert_eq!((&edited["title"], &edited["note"]), (&"Retry backoff for payments".into(), &"Cap at 6 s".into()));
    assert!(tasks::change("t", id, Some("  "), None).is_err(), "a card needs a title");
    assert_eq!(tasks::undo("t", id, None).unwrap()["title"], "Retry backoff");
    assert!(tasks::undo("t", id, None).is_err(), "only the last change");
    tasks::change("t", id, None, Some("later")).unwrap();
    let late = jiff::Timestamp::now() + jiff::SignedDuration::from_secs(31);
    assert!(tasks::undo("t", id, Some(late)).is_err(), "the toast has gone");
    assert!(tasks::change("t", "99", Some("x"), None).is_err());
    assert!(tasks::undo("t", "99", None).is_err(), "a failed change keeps nothing to undo");

    tasks::remove("t", id).unwrap();
    assert!(tasks::board("t")["cards"].as_array().unwrap().is_empty());
    tasks::undo("t", id, None).unwrap();
    assert_eq!(tasks::board("t")["cards"][0]["title"], "Retry backoff");

    // From this project's Board: open cards of teams that worked in that project only
    let teams = dir.join("teams");
    for (team, project) in [("t", "/p/shop"), ("other", "/p/docs")] {
        std::fs::create_dir_all(teams.join(team)).unwrap();
        std::fs::write(teams.join(team).join("team.toml"), format!("project = {project:?}\n")).unwrap();
    }
    tasks::add("other", "Docs", None, "you", None).unwrap();
    let done = tasks::add("t", "Shipped", None, "you", None).unwrap();
    tasks::r#move("t", done["id"].as_str().unwrap(), "done", None, false, None).unwrap();
    let got = tasks::for_project("/p/shop", &teams);
    assert_eq!(got["cards"], serde_json::json!([{"id": id, "title": "Retry backoff", "team": "t"}]));

    // A started team's task: one card for its lead, kept when the team starts again with the same task
    let once = || tasks::add_once("new", "Add a subtract function", Some("builder"), true).unwrap();
    let first = once();
    assert_eq!(first["role"], "builder");
    assert_eq!(once()["id"], first["id"]);
    assert_eq!(tasks::board("new")["cards"].as_array().unwrap().len(), 1);

    // Row 63: Add agent with one first task for several agents: each card holds that agent's own part
    let shared = "Implement your module in src/ by your name: builder-1 wrap.js, builder-12 csv.js, builder-2 lru.js.";
    let two = tasks::add_for("row63", shared, "builder-2").unwrap();
    assert_eq!(
        (&two["title"], &two["role"]),
        (&"Implement your module in src/ by your name: builder-2 lru.js".into(), &"builder-2".into())
    );
    let one = tasks::add_for("row63", shared, "builder-1").unwrap();
    assert_eq!(one["title"], "Implement your module in src/ by your name: builder-1 wrap.js", "not builder-12's");
    // a text that names none of them is one card they share; given to one agent alone, it is that agent's
    let alone = tasks::add_for("row63", "Make every test pass", "builder-1").unwrap();
    assert_eq!(alone["role"], "builder-1");
    let again = tasks::add_for("row63", "Make every test pass", "builder-2").unwrap();
    assert_eq!((&again["id"], &again["role"]), (&alone["id"], &serde_json::Value::Null));
    assert_eq!(tasks::board("row63")["cards"].as_array().unwrap().len(), 3);

    // An agent that committed after its card was made and has finished: its card is in Review
    let after = two["moved_ms"].as_i64().unwrap() + 1000;
    assert!(tasks::committed("row63", "builder-2", after, None));
    let card = |id: &serde_json::Value| {
        tasks::board("row63")["cards"].as_array().unwrap().iter().find(|c| c["id"] == *id).cloned().unwrap()
    };
    assert_eq!(card(&two["id"])["status"], "review");
    // a commit from before the card (earlier work on that branch) moves nothing
    assert!(!tasks::committed("row63", "builder-1", one["moved_ms"].as_i64().unwrap() - 5000, None));
    assert_eq!(card(&one["id"])["status"], "todo");
}

/// Without a commit there is no review to move it to: it stayed in To do for good.
#[test]
fn a_read_only_agents_task_is_done_once_its_team_has_finished() {
    let t = testkit::Temp::new();
    t.set_env();
    let own = tasks::add_once("t", "Review the sign-in code", Some("reviewer"), true).unwrap();
    let id = own["id"].as_str().unwrap();
    let made = own["moved_ms"].as_i64().unwrap();
    let pane =
        |role: &str, state: &str, edits: bool| json!({"role": role, "state": state, "edits": edits, "since_s": 60});
    let look = |panes: &[Value], after_s: i64| {
        tasks::read_only_finished("t", panes, Timestamp::from_millisecond(made + after_s * 1000).unwrap());
        card(id)["status"].as_str().unwrap().to_string()
    };
    let with = |mut p: Value, k: &str, v: Value| {
        p[k] = v;
        p
    };
    let idle = || pane("reviewer", "idle", false);
    assert_eq!(look(&[idle(), pane("builder", "working", true)], 300), "doing", "a teammate still works");
    assert_eq!(look(&[idle()], 30), "doing", "last active before it had the task");
    let just = with(pane("builder", "idle", true), "since_s", json!(5));
    assert_eq!(look(&[idle(), just], 300), "doing", "its result can still be on its way to a teammate");
    assert_eq!(look(&[with(idle(), "briefed", json!(false))], 300), "doing", "not started on it");
    assert_eq!(look(&[with(idle(), "paused_by_fix", json!(true))], 300), "doing");
    assert_eq!(look(&[with(idle(), "waiting", json!({"notes": []}))], 300), "doing", "a message still waits for it");
    assert_eq!(look(&[pane("reviewer", "exited", false)], 300), "doing", "stopped before it finished");
    assert_eq!(look(&[pane("reviewer", "idle", true)], 300), "doing", "its commit finishes it");
    assert_eq!(look(&[idle(), pane("builder", "idle", true)], 300), "done");
    let c = card(id);
    assert_eq!((&c["said"], &c["needs_you"]), (&json!("Finished. No changes to review."), &json!(false)));
}

/// Its agent starts with it, so nobody has to say so.
#[test]
fn the_first_task_starts_in_doing() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let own = tasks::add_once("t", "Add a subtract function", Some("builder"), true).unwrap();
    assert_eq!((&own["role"], &own["status"]), (&json!("builder"), &json!("doing")));
    b.add("t", "Write the docs", None, "").unwrap();
    let cards = b.get("t").unwrap()["cards"].clone();
    assert_eq!((&cards[0]["own"], cards[1].get("own")), (&json!(true), None), "{cards}");
    // discarded, so back in To do: starting the team again leaves it where it is
    tasks::discarded("t", "builder", None, &[], None);
    let again = tasks::add_once("t", "Add a subtract function", Some("builder"), true).unwrap();
    assert_eq!((&again["id"], &again["status"]), (&own["id"], &json!("todo")));
}

/// A saved team "t" of a builder and a reviewer that only reads, in a project of its own.
fn team_of_two(t: &testkit::Temp) -> std::path::PathBuf {
    let project = t.git_repo("proj");
    let role = |name: &str, checkout: &str| json!({"name": name, "agent": "claude", "job": name, "kind": name, "checkout": checkout});
    let (roles, teams) =
        ([role("builder", "branch"), role("reviewer", "read-only")], assieme_brain::newteam::teams_dir());
    assieme_brain::newteam::save(project.to_str().unwrap(), &roles, &Default::default(), "t", &teams, None).unwrap();
    project
}

#[test]
fn a_doing_card_has_its_branch() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let project = team_of_two(&t);
    let id = noted(&b);
    let branch = || b.get("t").unwrap()["cards"][0]["branch"].clone();
    assert_eq!(branch(), Value::Null, "nothing committed");
    let git = |args: &[&str]| {
        let user = ["-c", "user.name=t", "-c", "user.email=t@t"];
        let done = std::process::Command::new("git").arg("-C").arg(&project).args(user).args(args).status().unwrap();
        assert!(done.success(), "git {args:?}");
    };
    git(&["branch", "assieme/t/builder"]);
    for (n, file) in [(1, "retry.rs"), (2, "backoff.rs")] {
        git(&["checkout", "-q", "assieme/t/builder"]);
        std::fs::write(project.join(file), "fn retry() {}\n").unwrap();
        git(&["add", file]);
        git(&["commit", "-qm", file]);
        git(&["checkout", "-q", "-"]);
        let got = branch();
        assert_eq!((&got["ahead"], &got["files"]), (&json!(n), &json!(n)), "commit {n}: {got}");
    }
    assert_eq!(card(&id)["status"], "doing", "its agent hasn't finished");
    b.add("t", "Not started", Some("builder"), "").unwrap();
    assert!(b.get("t").unwrap()["cards"][1].get("branch").is_none(), "To do");
}

/// Only a finding needs an agent that edits; a task the person writes can be reading.
#[test]
fn a_finding_is_not_given_to_a_reader() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let project = team_of_two(&t);
    std::fs::write(project.join("login.rs"), "log(password)\n").unwrap();
    let found = json!({"title": "The password is logged", "priority": "high", "file": "login.rs", "line": 1,
                       "explanation": "Anyone who reads the log has it."});
    assieme_brain::findings::report("t", "reviewer", &[project.to_str().unwrap()], &found, None).unwrap();
    let add = |role: &str, finding: Value| b.add_new("t", "Hide the password", Some(role), "", &finding);
    assert_eq!(add("reviewer", json!(1)).unwrap_err().message, "reviewer only reads, so it can't fix this.");
    assert!(tasks::board("t")["cards"].as_array().unwrap().is_empty(), "no task was made");
    assert!(add("reviewer", Value::Null).is_ok(), "a written task still goes to it");
    assert!(add("builder", json!(1)).is_ok());
}

/// The Board writes "Merged at …" by the line of a merge, so no later turn of the card may keep it.
#[test]
fn a_reopened_card_no_longer_says_it_was_merged() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let id = noted(&b);
    tasks::merged("t", "builder", "main", "m1", None);
    let was = card(&id);
    b.r#move("t", &id, "doing").unwrap();
    assert_eq!((&card(&id)["said"], &card(&id)["merge"]), (&json!(""), &Value::Null));
    b.undo("t", &id).unwrap();
    assert_eq!((&card(&id)["said"], &card(&id)["merge"]), (&was["said"], &json!("m1")), "the person's Undo");
    b.r#move("t", &id, "doing").unwrap();
    b.r#move("t", &id, "done").unwrap();
    assert_eq!((&card(&id)["status"], &card(&id)["said"]), (&json!("done"), &json!("")), "done by hand");

    // a line the agent wrote stays, also when its card's work was merged
    b.task_set("t3", &id, "done", "Backoff caps at 6 s", false).unwrap();
    tasks::merged("t", "builder", "main", "m2", None);
    b.r#move("t", &id, "doing").unwrap();
    assert_eq!(card(&id)["said"], "Backoff caps at 6 s");
}

/// Back from Review to Doing: the line that sent it there no longer holds.
#[test]
fn a_card_moved_back_to_doing_is_not_ready_to_review() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let id = noted(&b);
    let later = Timestamp::now().as_millisecond() + 5000;
    assert!(tasks::committed("t", "builder", later, at(later)));
    b.r#move("t", &id, "doing").unwrap();
    assert_eq!(card(&id)["said"], "");
}

/// Discarded, done again and merged: the old discard's Undo no longer touches what the merge's Undo needs.
#[test]
fn undoing_an_old_discard_leaves_a_later_merge_its_undo() {
    let t = testkit::Temp::new();
    let b = board(&t);
    let id = noted(&b);
    tasks::discarded("t", "builder", Some("d1"), &[], None);
    let later = Timestamp::now().as_millisecond() + 5000;
    assert!(tasks::committed("t", "builder", later, at(later)));
    tasks::merged("t", "builder", "main", "m1", None);
    tasks::undiscarded("t", "d1", None);
    assert_eq!(card(&id)["status"], "done");
    tasks::unmerged("t", "m1", None);
    assert_eq!((&card(&id)["status"], &card(&id)["said"]), (&json!("review"), &json!("Committed. Ready to review.")));
}
