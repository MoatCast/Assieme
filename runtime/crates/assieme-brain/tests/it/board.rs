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
    let teams = t.0.join("teams");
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
    tasks::discarded("t", "builder", None);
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
    tasks::discarded("t", "builder", None);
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
    let first = tasks::add_once("new", "Add a subtract function", Some("builder")).unwrap();
    assert_eq!((&first["role"], &first["status"]), (&"builder".into(), &"todo".into()));
    assert_eq!(tasks::add_once("new", "Add a subtract function", Some("builder")).unwrap()["id"], first["id"]);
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
    let own = tasks::add_once("t", "Review the sign-in code", Some("reviewer")).unwrap();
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
    assert_eq!(look(&[idle(), pane("builder", "working", true)], 300), "todo", "a teammate still works");
    assert_eq!(look(&[idle()], 30), "todo", "last active before it had the task");
    let just = with(pane("builder", "idle", true), "since_s", json!(5));
    assert_eq!(look(&[idle(), just], 300), "todo", "its result can still be on its way to a teammate");
    assert_eq!(look(&[with(idle(), "briefed", json!(false))], 300), "todo", "not started on it");
    assert_eq!(look(&[with(idle(), "paused_by_fix", json!(true))], 300), "todo");
    assert_eq!(look(&[with(idle(), "waiting", json!({"notes": []}))], 300), "todo", "a message still waits for it");
    assert_eq!(look(&[pane("reviewer", "exited", false)], 300), "todo", "stopped before it finished");
    assert_eq!(look(&[pane("reviewer", "idle", true)], 300), "todo", "its commit finishes it");
    assert_eq!(look(&[idle(), pane("builder", "idle", true)], 300), "done");
    let c = card(id);
    assert_eq!((&c["said"], &c["needs_you"]), (&json!("Finished. No changes to review."), &json!(false)));
}
