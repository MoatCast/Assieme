//! Money and limits: a daily token limit pauses once, the person's extra raises today's allowance, and a bad limit is
//! refused. One test: it sets the process environment.
use crate::testkit;
use assieme_brain::{budget, runtime::Runtime};
use jiff::Timestamp;
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn limits_pause_once_and_extras_raise_the_allowance() {
    let t = testkit::Temp::new();
    let dir = t.0.clone();
    unsafe { std::env::set_var("XDG_STATE_HOME", &dir) };
    let (log, now) = (dir.join("actions.jsonl"), Timestamp::now());
    let rt = Runtime::new("t", Some(dir.join("no-core.sock"))); // every send fails: the state must still be right
    let set =
        |limits, at_limit| budget::set_limits("t", &limits, at_limit, &rt, &BTreeMap::new(), 0, Some(now), Some(&log));

    for bad in [json!({"*": -1}), json!({"*": true}), json!({"*": "9"})] {
        assert_eq!(set(bad, "pause").unwrap_err().message, "A limit is a number of tokens above zero.");
    }
    assert!(set(json!({}), "later").is_err());
    set(json!({"*": 1000, "dev": 400, "qa": 0, "gone": null}), "pause").unwrap();
    assert_eq!(budget::teams().into_iter().collect::<Vec<_>>(), ["t"]);

    let built = json!({"budget": {"used": 1200, "agents": [{"role": "dev", "used": 500}, {"role": "qa", "used": 700}]},
                       "panes": [{"role": "dev", "state": "idle", "address": "a1"}, {"role": "qa", "state": "asking", "address": "a2"},
                                 {"role": "ops", "state": "working", "address": "a3"}]});
    let mut not_ready = built.clone();
    not_ready["spend_ready"] = json!(false);
    assert!(budget::check("t", &not_ready, &rt, now, None, Some(&log)).is_empty(), "spend not read yet");
    let paused = budget::check("t", &built, &rt, now, None, Some(&log));
    assert_eq!(paused.len(), 2, "the team and dev");
    let row = &paused[0]; // the team's limit comes first
    assert_eq!(
        (&row["action"], &row["agent"], &row["team"], &row["by"]),
        (&json!("budget_pause"), &json!("t"), &json!("t"), &json!("auto"))
    );
    assert_eq!(row["title"], "Paused t at today’s limit");
    assert_eq!(
        row["reason"],
        "It used 1K of its 1K tokens today. Terminals stay open, and it carries on at midnight, or when you say so."
    );
    assert!(budget::check("t", &built, &rt, now, None, Some(&log)).is_empty(), "a pause is made once");
    assert!(budget::hold("t", "dev", "qa", "hello").unwrap() && !budget::hold("t", "nobody", "qa", "hello").unwrap());

    let used = BTreeMap::from([("dev".to_string(), 500), ("qa".to_string(), 700)]);
    let view = budget::view("t", &used, 1200, now);
    let team = view["asks"].as_array().unwrap().iter().find(|a| a["scope"] == "*").unwrap().clone();
    // the 200 already over the limit and the step more (bug 66); the button names the step, and keeping the pause is the
    // other answer (21 Dec)
    assert_eq!((team["add"].as_i64(), team["label"].as_str()), (Some(1200 - 1000 + 1000), Some("Allow 1K more")));
    assert_eq!((&team["keep"], &team["limit"]), (&json!("Wait until midnight"), &json!(1000)));
    assert_eq!(team["text"], "The team reached its 1K limit");
    let steps: Vec<i64> = [3_000_000, 10_000_000, 400].map(budget::step).into();
    assert_eq!(steps, [1_000_000, 2_000_000, 400]);
    // only dev is stopped: qa's question is the person's first, and ops couldn't be interrupted (no core)
    assert_eq!(team["roles"], json!(["dev"]));
    assert_eq!(team["detail"], "t used 1K of the team’s 1K tokens. Messages to it wait until you decide.");

    // "Wait until midnight" is kept, by the service: the pause stays and asks no more
    let kept = || {
        budget::view("t", &used, 1200, now)["asks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["kept"] == true)
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(), [false, false]);
    assert_eq!(budget::keep("t", "*")["ok"], true);
    assert_eq!(kept(), [true, false], "the team's, not dev's own");
    assert!(budget::check("t", &built, &rt, now, None, Some(&log)).is_empty(), "still one pause");
    assert_eq!(budget::keep("t", "nobody"), json!({"ok": false, "detail": "This has already carried on."}));

    budget::resume("t", "*", 450, &rt, Some(now), "you", Some(&log));
    let rows = || -> Vec<serde_json::Value> {
        std::fs::read_to_string(&log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    };
    let resumed = rows().into_iter().rfind(|r| r["action"] == "budget_resume").unwrap();
    assert_eq!((&resumed["agent"], &resumed["team"], &resumed["ok"]), (&json!("t"), &json!("t"), &json!(false)));
    assert_eq!(resumed["reason"], "You let it carry on. Added 450 tokens for today.");
    assert_eq!(resumed["detail"].as_str().unwrap().matches(": Assieme").count(), 2, "ops and qa: {resumed}");
    let set_rows = rows().into_iter().filter(|r| r["action"] == "budget_set").collect::<Vec<_>>();
    assert_eq!(set_rows.len(), 1);
    assert_eq!(set_rows[0]["reason"], "Team: 1K tokens a day. dev: 400 tokens a day. At a limit: pause and ask.");
    assert_eq!((&set_rows[0]["agent"], &set_rows[0]["title"]), (&json!("t"), &json!("Changed t’s daily limits")));
    let view = budget::view("t", &used, 1200, now);
    assert_eq!(
        (view["allowed"].as_i64(), view["asks"].as_array().unwrap().len()),
        (Some(1450), 2),
        "dev's own limit still holds it, and the team's pause keeps the agents whose message failed (no core)"
    );
    let still = budget::resume("t", "*", 0, &rt, Some(now), "you", Some(&log));
    assert_eq!(still["ok"], false, "still paused: no core to tell");
    let d = still["detail"].as_str().unwrap();
    assert!(d.starts_with("ops didn't get the message") || d.starts_with("qa didn't get the message"), "{d}");
    // from here the core answers, so the pauses the new limits no longer call for can carry on
    let _core = testkit::FakeCore::start(
        &dir.join("no-core.sock"),
        std::collections::HashMap::from([("terminal.send", json!({})), ("terminal.interrupt", json!({}))]),
    );

    set(json!({"*": 1000, "dev": 400}), "tell").unwrap(); // "tell" lets every pause go
    assert!(budget::view("t", &used, 1200, now)["asks"].as_array().unwrap().is_empty());
    let gone = budget::resume("t", "*", 0, &rt, Some(now), "you", Some(&log));
    assert_eq!((&gone["ok"], &gone["detail"]), (&json!(false), &json!("This has already carried on.")));
    assert_eq!(budget::check("t", &built, &rt, now, None, Some(&log)).len(), 1, "dev only: the team has today's extra");
    assert!(budget::check("t", &built, &rt, now, None, Some(&log)).is_empty());
    let told = &budget::view("t", &used, 1200, now)["told"];
    assert_eq!((told.as_array().unwrap().len(), &told[0]["title"]), (1, &json!("dev reached today’s limit")));
    let lifted = rows().into_iter().rfind(|r| r["action"] == "budget_resume").unwrap();
    assert_eq!(lifted["reason"], "You changed the limit.", "no tokens added: {lifted}");
    set(json!({"*": 1000, "dev": 400}), "tell").unwrap();
    assert_eq!(rows().iter().filter(|r| r["action"] == "budget_set").count(), 2, "an unchanged save logs nothing");

    // exactly at the limit pauses; a new limit above what it used lets it carry on, one it still meets does not
    let set_u = |limits| budget::set_limits("u", &limits, "pause", &rt, &used, 1200, Some(now), Some(&log)).unwrap();
    set_u(json!({"dev": 500}));
    let dev = json!({"budget": {"used": 1200, "agents": [{"role": "dev", "used": 500}]},
                     "panes": [{"role": "dev", "state": "idle", "address": "a1"}]});
    assert_eq!(budget::check("u", &dev, &rt, now, None, Some(&log)).len(), 1, "at the limit");
    set_u(json!({"dev": 500}));
    let asks = budget::view("u", &used, 1200, now)["asks"].as_array().unwrap().clone();
    assert_eq!(asks.len(), 1, "still at it");
    assert_eq!(
        (&asks[0]["text"], &asks[0]["keep"]),
        (&json!("`dev` reached its 500 limit"), &json!("Wait until midnight"))
    );
    set_u(json!({"dev": 501}));
    assert!(budget::view("u", &used, 1200, now)["asks"].as_array().unwrap().is_empty(), "the new limit lets it go");

    // Tell me at 80 %: told once a day, before the limit; Allow more raises today only
    budget::set_limits("w", &json!({"*": 1000}), "pause", &rt, &BTreeMap::new(), 0, Some(now), Some(&log)).unwrap();
    assert!(budget::set_warn_at("w", Some(120)).is_err());
    budget::set_warn_at("w", Some(80)).unwrap();
    let at = |n: i64| {
        json!({"budget": {"used": n, "agents": [{"role": "dev", "used": n}]},
                             "panes": [{"role": "dev", "state": "working", "address": "a1"}]})
    };
    assert!(budget::check("w", &at(700), &rt, now, None, Some(&log)).is_empty(), "under 80 %");
    let warned = budget::check("w", &at(850), &rt, now, None, Some(&log));
    assert_eq!((warned.len(), &warned[0]["action"]), (1, &json!("budget_warn")));
    // the app shows it from the view: nobody announces while the app is open
    let shown = budget::view("w", &BTreeMap::new(), 850, now)["warned"][0].clone();
    assert_eq!((&shown["title"], &shown["body"]), (&warned[0]["title"], &warned[0]["reason"]), "{shown}");
    assert!(budget::check("w", &at(900), &rt, now, None, Some(&log)).is_empty(), "once a day");
    assert_eq!(budget::view("w", &BTreeMap::new(), 0, now)["warn_at"], 80);
    assert!(budget::allow_more("w", "dev", 500, &rt, Some(now), Some(&log)).is_err(), "dev has no limit of its own");
    budget::allow_more("w", "*", 500, &rt, Some(now), Some(&log)).unwrap();
    assert_eq!(budget::view("w", &BTreeMap::new(), 0, now)["allowed"], 1500);
    let tomorrow = now + jiff::SignedDuration::from_hours(36);
    assert_eq!(budget::view("w", &BTreeMap::new(), 0, tomorrow)["allowed"], 1000);

    // Tell me at 80 % covers the plans the team's agents use, with or without a daily limit
    budget::set_warn_at("p", Some(80)).unwrap();
    assert!(budget::teams().contains("p"), "the tick looks at it");
    let plan = |used: serde_json::Value| {
        json!({"budget": {"used": 5, "agents": []}, "limits": {"codex": {"used": used, "reached": false}, "claude": {"used": 95.0}},
               "panes": [{"role": "dev", "agent": "codex", "state": "working", "address": "a1"}]})
    };
    let look = |used| budget::check("p", &plan(used), &rt, now, None, Some(&log));
    assert!(look(json!(79.0)).is_empty() && look(json!(null)).is_empty());
    let told = look(json!(82.4));
    assert_eq!(
        (told.len(), &told[0]["title"]),
        (1, &json!("The Codex plan is at 82 %")),
        "no agent here uses Claude's"
    );
    assert!(look(json!(90.0)).is_empty(), "once a day");
    assert_eq!(budget::view("p", &BTreeMap::new(), 0, now)["warned"][0]["title"], "The Codex plan has reached 80 %");
    budget::set_warn_at("p", Some(100)).unwrap();
    assert_eq!(look(json!(100.0)).len(), 1, "the sheet takes 1 to 100");
}

#[test]
fn words_round_as_the_app_writes_them() {
    let got: Vec<String> = [999, 1500, 2500, 4_200_000, 1_000_000, 999_999].map(budget::words).into();
    assert_eq!(got, ["999", "2K", "3K", "4.2M", "1M", "1000K"]);
}
