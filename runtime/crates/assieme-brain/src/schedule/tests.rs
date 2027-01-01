use super::*;

/// The recorded answers for every time case: the same slots, words and refusals.
#[test]
fn matches_the_recorded_answers() {
    let path = format!("{}/tests/data/schedule.json", env!("CARGO_MANIFEST_DIR"));
    let data: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let ts = |v: &Value| v.as_str().unwrap().parse::<Timestamp>().unwrap();
    for c in data["slots"].as_array().unwrap() {
        let tz = TimeZone::get(text(c, "zone")).unwrap();
        let (created, now) = (ts(&c["created"]), ts(&c["now"]));
        assert_eq!(latest(&c["every"], created, now, &tz).map(iso).as_deref(), c["latest"].as_str(), "{c}");
        assert_eq!(iso(slot(&c["every"], created, now, &tz).1), text(c, "next"), "{c}");
    }
    for c in data["words"].as_array().unwrap() {
        assert_eq!(when_words(&c["every"]), text(c, "when"), "{c}");
    }
    for c in data["days"].as_array().unwrap() {
        assert_eq!(
            day_words(ts(&c["time"]), ts(&c["now"]), &TimeZone::get(text(c, "zone")).unwrap()),
            text(c, "words"),
            "{c}"
        );
    }
    for c in data["checks"].as_array().unwrap() {
        match (parse_every(&c["raw"]), &c["ok"], &c["error"]) {
            (Ok(got), want, Value::Null) => assert_eq!(&got, want, "{c}"),
            (Err(got), Value::Null, want) => assert_eq!(&got.0, want.as_str().unwrap(), "{c}"),
            (got, ..) => panic!("{c}: {got:?}"),
        }
    }
}

use crate::testkit;

/// A scheduler on a core that answers nothing but "no method", with one saved schedule that is running.
fn scheduler_on_a_silent_core(tag: &str, starting: Vec<Value>) -> (testkit::Temp, testkit::FakeCore, Scheduler) {
    let tmp = testkit::Temp::new();
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
    std::fs::create_dir_all(tmp.state().join("assieme")).unwrap();
    let created = (Timestamp::now() - jiff::SignedDuration::from_hours(3)).to_string();
    let s = json!([{"id": "s1", "name": "Nightly", "team": tag, "project": "/nowhere", "preset": "p", "task": "t",
                    "every": {"kind": "hours", "n": 1}, "created": created, "running": true,
                    "last": {"at": "2026-01-01T00:00:00Z", "result": "started"}}]);
    std::fs::write(file(), s.to_string()).unwrap();
    let sock = tmp.0.join("core.sock");
    let core = testkit::FakeCore::start(&sock, Default::default());
    let rt = Runtime::new("t", Some(sock));
    let sched = Scheduler::new(rt, Box::new(|_, _, _, _, _| Ok(json!({}))), Box::new(move || starting.clone()), None);
    (tmp, core, sched)
}

#[test]
fn tick_keeps_a_running_schedule_when_core_does_not_answer() {
    let _env = lock(&testkit::ENV);
    let (_tmp, _core, sched) = scheduler_on_a_silent_core("silent-tick", vec![]);
    sched.app_tick();
    let s = &load()[0];
    assert_eq!(s["running"], true);
    assert_eq!(s["last"]["result"], "started");
    let logged = std::fs::read_to_string(crate::live::log_path()).unwrap_or_default();
    assert!(!logged.contains("schedule_ended"), "{logged}");
}

#[test]
fn run_now_refuses_when_core_does_not_answer() {
    let _env = lock(&testkit::ENV);
    let (_tmp, _core, sched) = scheduler_on_a_silent_core("silent-run", vec![]);
    let err = sched.run_now("s1").unwrap_err();
    let said =
        "Assieme's runtime didn't answer, so it can't tell whether this schedule is running. Try again in a moment.";
    assert!(err.0.ends_with(said), "{}", err.0);
}

#[test]
fn a_start_in_progress_is_going_even_when_core_does_not_answer() {
    let _env = lock(&testkit::ENV);
    let (_tmp, _core, sched) = scheduler_on_a_silent_core("silent-start", vec![json!({"team": "silent-start"})]);
    assert_eq!(sched.going("silent-start"), Some(true));
    assert_eq!(sched.going("other"), None);
}

#[test]
fn a_removed_schedule_is_kept_when_core_does_not_answer() {
    let _env = lock(&testkit::ENV);
    let (_tmp, _core, sched) = scheduler_on_a_silent_core("silent-removed", vec![]);
    update("s1", json!({"removed": true, "done": true}));
    sched.app_tick();
    assert_eq!(load().len(), 1, "its finish couldn't reach the core, so it is not deleted");
}

/// A schedule with a one-agent team of its own: no preset, its agent named after the schedule's team.
#[test]
fn a_schedule_can_run_one_agent_of_its_own() {
    let _env = lock(&testkit::ENV);
    let (tmp, _core, sched) = scheduler_on_a_silent_core("inline", vec![]);
    let project = tmp.0.join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| {
        let ok =
            std::process::Command::new("git").arg("-C").arg(&project).args(args).output().unwrap().status.success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "first"]);
    let inline = json!({"role": "reviewer", "agent": "claude", "model": "sonnet", "level": "read-only", "daily_limit": 2_000_000});
    let every = json!({"kind": "hours", "n": 4});
    let saved = sched.save("Check PRs", project.to_str().unwrap(), "", "Review open work", &every, None, &inline);
    assert!(saved.is_ok(), "{saved:?}");
    let row = sched.rows().into_iter().find(|r| r["name"] == "Check PRs").unwrap();
    assert_eq!((row["preset"].as_str(), row["preset_label"].as_str()), (Some(""), Some("One agent")));
    assert_eq!(row["inline"], inline);
    let team = row["team"].as_str().unwrap();
    let (roles, _) = sched.roles("", team, &inline).unwrap();
    let mut contained = inline;
    contained["container"] = json!(true);
    assert_eq!(
        (&roles[0]["container"], &sched.roles("", team, &contained).unwrap().0[0]["container"]),
        (&Value::Null, &json!(true))
    );
    assert_eq!(roles.len(), 1);
    assert_eq!(roles[0]["name"], format!("{team}-reviewer"));
    assert_eq!((roles[0]["checkout"].as_str(), roles[0]["model"].as_str()), (Some("read-only"), Some("sonnet")));
    let bad = json!({"role": "Reviewer!", "agent": "claude", "level": "safe"});
    assert!(sched.save("Bad", project.to_str().unwrap(), "", "t", &every, None, &bad).is_err());
}

/// F142: a team brought over from the person's own folder runs on schedule in copies of its own.
#[test]
fn a_scheduled_run_never_works_in_a_brought_over_folder() {
    let _env = lock(&testkit::ENV);
    let (tmp, _core, sched) = scheduler_on_a_silent_core("nightly-own", vec![]);
    let folder = sched.teams.join("mine");
    std::fs::create_dir_all(&folder).unwrap();
    let mine = tmp.0.to_string_lossy();
    std::fs::write(
        folder.join("team.toml"),
        format!(
            "name = \"mine\"\nproject = \"{mine}\"\n\n[[role]]\nname = \"dev\"\nagent = \"claude\"\njob = \"builds\"\n\
             worktree = \"{mine}\"\nbranch = \"main\"\nresume = \"0b5c5c1e-0000-4000-8000-000000000000\"\n"
        ),
    )
    .unwrap();
    std::fs::write(folder.join("dev.md"), "Build.").unwrap();
    let (roles, _) = sched.roles("saved:mine", "nightly-own", &Value::Null).unwrap();
    assert_eq!(roles[0]["name"], "nightly-own-dev");
    for k in ["worktree", "branch", "resume"] {
        assert_eq!(roles[0][k], Value::Null, "{k}: {}", roles[0]);
    }
}

/// Each run is a new team: its findings, like its board, are not the last run's.
#[test]
fn a_run_starts_without_the_last_runs_findings() {
    let _env = lock(&testkit::ENV);
    let (tmp, _core, sched) = scheduler_on_a_silent_core("nightly", vec![]);
    let copy = tmp.0.to_string_lossy().into_owned();
    let found = json!({"title": "t", "priority": "low", "file": "a.py", "line": 1, "explanation": "e"});
    crate::findings::report("nightly", "reviewer", &[&copy], &found, None).unwrap();
    let mut s = load()[0].clone();
    s["inline"] = json!({"role": "reviewer", "agent": "claude", "level": "read-only", "daily_limit": null});
    s["preset"] = json!("");
    sched.run(&s, Timestamp::now());
    assert_eq!(load()[0]["last"]["result"], "started");
    assert!(crate::findings::all("nightly").is_empty());
}

/// An agent with Full control merges and pushes by itself, so its run is not told to leave the work on its branch.
#[test]
fn a_run_with_full_control_is_told_only_how_it_ends() {
    let _env = lock(&testkit::ENV);
    let (_tmp, _core, mut sched) = scheduler_on_a_silent_core("nightly-full", vec![]);
    let told = Arc::new(Mutex::new(vec![]));
    let tasks = told.clone();
    sched.start = Box::new(move |_, task, _, _, _| {
        tasks.lock().unwrap().push(task.to_string());
        Ok(json!({}))
    });
    let mut s = load()[0].clone();
    s["preset"] = json!("");
    for level in ["safe", "full"] {
        s["inline"] = json!({"role": "builder", "agent": "claude", "level": level, "daily_limit": null});
        sched.run(&s, Timestamp::now());
    }
    let told = told.lock().unwrap();
    assert!(told[0].contains(DONE_NOTE) && told[0].contains("never merge or push"), "{told:?}");
    assert_eq!(told[1], format!("t\n\n{FULL_NOTE}"));
    let logged = std::fs::read_to_string(crate::live::log_path()).unwrap();
    assert!(logged.contains("its lead merges what passes the full tests"), "{logged}");
}

/// Every run follows its own words: a saved team's daily limits, or the one-agent team's, "No limit" included.
#[test]
fn a_run_gets_the_limits_its_schedule_shows() {
    let _env = lock(&testkit::ENV);
    let (tmp, _core, sched) = scheduler_on_a_silent_core("night", vec![]);
    let teams = tmp.0.join("teams");
    std::fs::create_dir_all(teams.join("shop")).unwrap();
    let toml =
        "name = \"shop\"\nproject = \"/nowhere\"\n\n[[role]]\nname = \"dev\"\nagent = \"claude\"\nbrief = \"dev.md\"\n";
    std::fs::write(teams.join("shop/team.toml"), toml).unwrap();
    std::fs::write(teams.join("shop/dev.md"), "Build it.\n").unwrap();
    let sched = Scheduler { teams, ..sched };
    let limits = |team: &str, l: Value, at: &str| {
        crate::budget::set_limits(team, &l, at, &sched.rt, &BTreeMap::new(), 0, None, None).unwrap();
    };
    limits("shop", json!({"*": 5_000_000, "dev": 3_000_000}), "tell");
    crate::budget::set_warn_at("shop", Some(80)).unwrap();
    let used = BTreeMap::from([("night-dev".to_string(), 0)]);
    let shown = || crate::budget::view("night", &used, 0, Timestamp::now());

    let mut s = load().remove(0);
    s["preset"] = json!("saved:shop");
    save_all(&[s.clone()]);
    sched.run(&s, Timestamp::now());
    let v = shown();
    assert_eq!((&v["limit"], &v["agents"][0]["limit"]), (&json!(5_000_000), &json!(3_000_000)), "{v}");
    assert_eq!((&v["at_limit"], &v["warn_at"]), (&json!("tell"), &json!(80)), "{v}");

    // a one-agent team changed to No limit loses the limit of its earlier runs, and keeps its words
    s["preset"] = json!("");
    s["inline"] = json!({"role": "builder", "agent": "claude", "model": null, "level": "safe", "daily_limit": null});
    let words = inline_described(&s["inline"]);
    put(&mut s, words);
    save_all(&[s.clone()]);
    sched.run(&s, Timestamp::now());
    assert_eq!(shown()["limit"], Value::Null);
    let row = load().remove(0);
    assert_eq!((&row["preset_label"], &row["who"]), (&json!("One agent"), &s["who"]), "{row}");
}

/// A run none of whose agents could start says so, with the reason, and not that its work waits in Review.
#[test]
fn a_run_whose_agents_all_failed_to_start_says_why() {
    let _env = lock(&testkit::ENV);
    let failed = json!({"team": "no-start", "done": true, "error": null,
                        "roles": [{"role": "dev", "state": "failed", "detail": "The folder is gone."}]});
    let (_tmp, core, sched) = scheduler_on_a_silent_core("no-start", vec![failed]);
    core.answer("terminal.list", json!({"terminals": []}));
    sched.tick();
    let last = &load()[0]["last"];
    assert_eq!((&last["result"], &last["detail"]), (&json!("failed"), &json!("dev failed: The folder is gone.")));
}

/// The words of Settings › Scheduled runs about a run: one short line each.
#[test]
fn a_schedule_says_what_became_of_its_last_run() {
    let _env = lock(&testkit::ENV);
    let (tmp, _core, sched) = scheduler_on_a_silent_core("words", vec![]);
    let now = Timestamp::now().to_zoned_datetime(TimeZone::system());
    let yesterday = |h: i8| {
        let day = now.date().yesterday().unwrap();
        iso(TimeZone::system().to_zoned_datetime(day.at(h, 0, 0, 0)).unwrap().timestamp())
    };
    let row = |fields: Value| {
        update("s1", fields);
        sched.rows().remove(0)
    };
    let said = |last: Value| {
        let r = row(json!({"running": false, "last": last}));
        assert!(parse(&r["next"]).is_some(), "{r}");
        text(&r, "line").to_string()
    };
    let failed =
        said(json!({"at": yesterday(7), "result": "failed", "detail": "a team was already running in shop-api."}));
    assert_eq!(failed, "Didn’t start yesterday: a team was already running in shop-api.");
    let ended = said(json!({"at": yesterday(23), "result": "ended"}));
    assert_eq!(ended, "Ended early yesterday. What it committed waits in Review.");
    let stopped = said(json!({"at": yesterday(23), "result": "stopped"}));
    assert_eq!(stopped, "Stopped by you yesterday. What it committed waits in Review.");
    let finished = said(json!({"at": iso(Timestamp::now()), "result": "finished"}));
    assert_eq!(finished, "Finished today. Its work waits in Review.");
    assert!(said(json!(null)).starts_with("Next run to"), "never ran");
    assert_eq!(text(&row(json!({"paused": true})), "line"), "Paused");
    let going = row(json!({"paused": false, "running": true, "skipped": yesterday(18)}));
    assert!(text(&going, "line").starts_with("Running since "), "{going}");
    assert_eq!(going["note"], "The run yesterday at 18:00 was skipped because the last run was still going.");
    assert_eq!(going["limit"], false);
    let budgets = json!({"words": {"paused": {"team": {"at": yesterday(18), "roles": {}}}}});
    std::fs::write(tmp.state().join("assieme/budgets.json"), budgets.to_string()).unwrap();
    let held = sched.rows().remove(0);
    assert_eq!(held["line"], "Reached its limit today. It goes on after midnight.");
    assert_eq!(held["limit"], true);
}

/// A past day is named by its weekday for six days, then by its date.
#[test]
fn a_run_of_some_days_ago_is_named_by_its_weekday() {
    let tz = TimeZone::UTC;
    let at = |s: &str| s.parse::<Timestamp>().unwrap();
    let now = at("2026-12-28T12:00:00Z"); // a Monday
    assert_eq!(day_only(at("2026-12-25T07:00:00Z"), now, &tz), "Friday");
    assert_eq!(day_only(at("2026-12-20T07:00:00Z"), now, &tz), "20 Dec");
    assert_eq!(day_words(at("2026-12-22T07:00:00Z"), now, &tz), "Tuesday at 07:00");
}

#[test]
fn a_skipped_time_is_kept_with_its_day() {
    let _env = lock(&testkit::ENV);
    let going = json!({"team": "still-going"});
    let (_tmp, _core, sched) = scheduler_on_a_silent_core("still-going", vec![going]);
    sched.app_tick();
    let s = load().remove(0);
    assert!(parse(&s["skipped"]).is_some(), "{s}");
    let note = sched.rows()[0]["note"].as_str().unwrap().to_string();
    assert!(note.starts_with("The run today at ") || note.starts_with("The run yesterday at "), "{note}");
}

/// The app says it: the menu bar's notification, and the team switcher until the person has seen it.
#[test]
fn a_run_that_did_not_start_is_unseen_until_looked_at_or_run_again() {
    let _env = lock(&testkit::ENV);
    let (_tmp, _core, sched) = scheduler_on_a_silent_core("unseen", vec![]);
    let told = Arc::new(Mutex::new(0));
    let count = told.clone();
    let sched = Scheduler { announce: Some(Box::new(move |_: &str, _: &str| *lock(&count) += 1)), ..sched };
    let first = load().remove(0);
    let mut second = first.clone();
    put(&mut second, json!({"id": "s2", "name": "Weekly"}));
    save_all(&[first.clone(), second.clone()]);
    sched.failed(&first, Some("2026-12-23T18:00:00Z".into()), "No folder.");
    sched.failed(&second, Some("2026-12-24T07:00:00Z".into()), "No folder.");
    let names = json!([{"id": "s2", "name": "Weekly"}, {"id": "s1", "name": "Nightly"}]);
    assert_eq!(json!(Scheduler::failed_unseen()), names, "newest first");
    assert_eq!(*lock(&told), 0, "the menu bar tells it, once");
    let rows = crate::live::recent_actions(None, 10);
    assert!(rows.iter().any(|r| r["title"] == "Nightly didn’t start"), "{rows:?}");
    sched.failed(&second, Some("2026-12-24T08:00:00Z".into()), "No folder.");
    assert_eq!(sched.seen(), json!({"ok": true}));
    assert!(Scheduler::failed_unseen().is_empty());
    assert_eq!(load()[1]["last"]["result"], "failed", "its line in Scheduled runs stays");
    sched.failed(&first, Some("2026-12-24T09:00:00Z".into()), "No folder.");
    assert_eq!(Scheduler::failed_unseen().len(), 1, "a new failure is news again");
    let mut s = load().remove(0);
    put(
        &mut s,
        json!({"preset": "", "inline": {"role": "builder", "agent": "claude", "level": "safe", "daily_limit": null}}),
    );
    sched.run(&s, Timestamp::now());
    assert!(Scheduler::failed_unseen().is_empty(), "the next run started");
}
