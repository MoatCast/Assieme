//! The person's board changes: Edit…, Remove and their Undo. One test: it sets the process environment.
use crate::testkit;
use assieme_brain::tasks;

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
