//! `src/settings.rs` on the recorded answers in `tests/data/settings.json`.
#![cfg(unix)]
use assieme_brain::{settings, util};
use serde_json::{Value, json};

#[test]
fn settings_as_recorded() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/settings.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let dir = std::path::PathBuf::from(format!("/var/tmp/brain-settings-{}", std::process::id()));
    let mut wrong = vec![];
    for c in &cases {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        if let Some(text) = c["file"].as_str() {
            std::fs::write(&file, text).unwrap();
        }
        let call = c["call"].as_array().unwrap();
        let mut got = match call[0].as_str().unwrap() {
            "load" => json!({"ok": settings::load(Some(&file))}),
            "migrate" => json!({"ok": settings::migrate(Some(&file))}),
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
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

#[test]
fn off_keep_awake_and_team_defaults_are_kept_and_checked() {
    let dir = std::path::PathBuf::from(format!("/var/tmp/brain-settings-new-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let set = |k: &str, v: Value| settings::set_value(k, &v, Some(&file));
    assert_eq!(set("fixes.nudge", json!("off")).unwrap()["fixes"]["nudge"], "off");
    assert!(set("fixes.nudge", json!("never")).is_err());
    assert!(settings::load(Some(&file)).get("keep_awake").is_none(), "absent until set");
    assert_eq!(set("keep_awake", json!(true)).unwrap()["keep_awake"], true);
    let d = json!({"agent": "codex", "model": null, "level": "safe", "container": false});
    assert_eq!(set("defaults", d.clone()).unwrap()["defaults"], d);
    assert!(set("defaults", json!({"level": "root"})).is_err());
    assert!(set("defaults", json!({"colour": "red"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
