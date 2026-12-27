//! `src/settings.rs` on the recorded answers in `tests/data/settings.json`.
use crate::testkit;
use assieme_brain::{settings, util};
use serde_json::{Value, json};

#[test]
fn settings_as_recorded() {
    let cases: Vec<Value> = serde_json::from_value(testkit::recorded("settings.json")).unwrap();
    let t = testkit::Temp::new();
    let dir = t.0.clone();
    let mut wrong = vec![];
    for (n, c) in cases.iter().enumerate() {
        // a file of its own per case: the last good load is kept per file
        let file = dir.join(n.to_string()).join("settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        if let Some(text) = c["file"].as_str() {
            std::fs::write(&file, text).unwrap();
        }
        let call = c["call"].as_array().unwrap();
        let mut got = match call[0].as_str().unwrap() {
            "load" => json!({"ok": settings::load(Some(&file))}),
            _ => match settings::set_value(call[1].as_str().unwrap(), &call[2], Some(&file)) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e.message}),
            },
        };
        let after = std::fs::read_to_string(&file).ok().filter(|t| Some(t.as_str()) != c["file"].as_str());
        got["after"] = after.map_or(Value::Null, |t| util::parse_json(&t).unwrap());
        let want = json!({"ok": c["ok"], "error": c["error"], "after": c["after"]});
        let got = json!({"ok": got["ok"], "error": got["error"], "after": got["after"]});
        if got != want {
            wrong.push(format!("{} {}:\n  got    {got}\n  recorded {want}", c["file"], c["call"]));
        }
    }
    assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

#[test]
fn off_keep_awake_and_team_defaults_are_kept_and_checked() {
    let t = testkit::Temp::new();
    let dir = t.0.clone();
    let file = dir.join("settings.json");
    let set = |k: &str, v: Value| settings::set_value(k, &v, Some(&file));
    assert_eq!(set("fixes.nudge", json!("off")).unwrap()["fixes"]["nudge"], "off");
    assert!(set("fixes.nudge", json!("never")).is_err());
    assert!(settings::load(Some(&file)).get("keep_awake").is_none(), "absent until set");
    assert_eq!(set("keep_awake", json!(true)).unwrap()["keep_awake"], true);
    assert!(settings::load(Some(&file)).get("heavy_jobs").is_none(), "absent until set");
    assert_eq!(set("heavy_jobs", json!(0)).unwrap()["heavy_jobs"], 0);
    assert!(set("heavy_jobs", json!(3)).is_err() && set("heavy_jobs", json!(true)).is_err());
    let d = json!({"agent": "codex", "model": null, "level": "safe", "container": false});
    assert_eq!(set("defaults", d.clone()).unwrap()["defaults"], d);
    assert!(set("defaults", json!({"level": "root"})).is_err());
    assert!(set("defaults", json!({"colour": "red"})).is_err());
}

/// Getting started: the ticked rows in the order ticked, once each; Hide is a plain switch; the runtime ticks "steer".
#[test]
fn getting_started_keeps_its_ticks_and_hidden_flag() {
    let _env = util::lock(&testkit::ENV);
    let t = testkit::Temp::new();
    t.set_env();
    let set = |k: &str, v: Value| settings::set_value(k, &v, None);
    assert_eq!(settings::load(None)["getting_started_done"], json!([]));
    assert!(set("getting_started_done", json!(["review", "first_team"])).is_ok());
    assert!(set("getting_started_done", json!(["review", "review"])).is_err(), "once each");
    assert!(set("getting_started_done", json!(["deploy"])).is_err(), "known rows only");
    settings::tick_getting_started("steer");
    settings::tick_getting_started("steer");
    assert_eq!(settings::load(None)["getting_started_done"], json!(["review", "first_team", "steer"]));
    assert_eq!(set("getting_started_hidden", json!(true)).unwrap()["getting_started_hidden"], true);
}

/// A folder of its own (removed when the first half is dropped) and the settings file in it.
fn fresh() -> (testkit::Temp, std::path::PathBuf) {
    let t = testkit::Temp::new();
    let file = t.0.join("settings.json");
    (t, file)
}

/// The notice about automatic fixes: shown until the person closes it, then never again.
#[test]
fn the_fixes_notice_shows_until_it_is_closed() {
    let (_t, file) = fresh();
    assert_eq!(settings::load(Some(&file))["fixes_notice"], true);
    std::fs::write(&file, r#"{"show_commands": true}"#).unwrap();
    assert_eq!(settings::load(Some(&file))["fixes_notice"], true, "a file from before it");
    assert_eq!(settings::set_value("fixes_notice", &json!(false), Some(&file)).unwrap()["fixes_notice"], false);
    assert_eq!(settings::set_value("show_commands", &json!(false), Some(&file)).unwrap()["fixes_notice"], false);
    assert!(settings::set_value("fixes_notice", &json!("no"), Some(&file)).is_err());
}

#[test]
fn missing_file_gives_defaults() {
    let (_t, file) = fresh();
    assert_eq!(settings::load(Some(&file)), settings::defaults());
}

#[test]
fn memory_full_is_off_until_it_is_turned_on() {
    let (_t, file) = fresh();
    assert_eq!(settings::load(Some(&file))["fixes"], json!({"nudge": "auto", "compact": "off", "quiet": "auto"}));
    settings::set_value("fixes.compact", &json!("auto"), Some(&file)).unwrap();
    assert_eq!(settings::load(Some(&file))["fixes"]["compact"], "auto");
}

#[test]
fn broken_file_after_a_good_one_keeps_the_good_one() {
    let (_t, file) = fresh();
    std::fs::write(&file, r#"{"fixes": {"nudge": "off"}}"#).unwrap();
    assert_eq!(settings::load(Some(&file))["fixes"]["nudge"], "off");
    std::fs::write(&file, r#"{"fixes": "#).unwrap();
    assert_eq!(settings::load(Some(&file))["fixes"]["nudge"], "off");
    // a change must not overwrite the file it could not read
    let refused = settings::set_value("fixes.compact", &json!("ask"), Some(&file)).unwrap_err();
    assert_eq!(
        refused.message,
        format!(
            "Assieme can't read its settings file, so it left the file as it is. Fix or delete the file at {}, then try again.",
            file.display()
        )
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"fixes": "#);
}

#[test]
fn broken_file_with_no_good_one_asks() {
    let (_t, file) = fresh();
    std::fs::write(&file, "not json").unwrap();
    let got = settings::load(Some(&file));
    for k in ["nudge", "compact", "quiet"] {
        assert_eq!(got["fixes"][k], "ask", "{k}");
    }
}

#[test]
fn folders_are_saved_and_read_back() {
    let (_t, file) = fresh();
    let v =
        json!([{"team": "notes"}, {"folder": "Northwind", "open": false, "teams": ["checkout-service", "docs-site"]}]);
    assert!(settings::set_value("folders", &v, Some(&file)).is_ok());
    assert_eq!(settings::load(Some(&file))["folders"], v);
}

#[test]
fn folders_are_checked() {
    let (_t, file) = fresh();
    let long = "a".repeat(41);
    let bad = [
        json!({}),
        json!([{"folder": ""}]),
        json!([{"folder": " A", "open": true, "teams": ["x"]}]),
        json!([{"folder": "A", "open": "yes", "teams": []}]),
        json!([{"team": 1}]),
        json!([{"folder": "A", "open": true, "teams": ["x"]}, {"folder": "a", "open": true, "teams": ["y"]}]),
        json!([{"team": "x"}, {"folder": "A", "open": true, "teams": ["x"]}]),
        json!([{"folder": long, "open": true, "teams": ["x"]}]),
    ];
    for v in bad {
        assert!(settings::set_value("folders", &v, Some(&file)).is_err(), "{v}");
    }
}

#[test]
fn folders_are_cleaned_on_load() {
    let (_t, file) = fresh();
    let raw = json!({"folders": [
        {"folder": "Northwind", "open": true, "teams": ["checkout-service", "notes"]},
        {"oops": 1},
        {"team": "docs-site"},
        {"team": "docs-site"},
        {"team": "notes"},
    ]});
    std::fs::write(&file, raw.to_string()).unwrap();
    assert_eq!(
        settings::load(Some(&file))["folders"],
        json!([{"folder": "Northwind", "open": true, "teams": ["checkout-service", "notes"]}, {"team": "docs-site"}])
    );
}

#[test]
fn no_folders_key_until_set() {
    let (_t, file) = fresh();
    std::fs::write(&file, r#"{"fixes": {"nudge": "off"}}"#).unwrap();
    assert!(settings::load(Some(&file)).get("folders").is_none());
}
