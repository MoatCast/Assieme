//! `src/util.rs` on the recorded cases in `tests/data/util.json`.
#![cfg(unix)]
use crate::testkit;
use assieme_brain::util;
use serde_json::{Value, json};

fn cases(name: &str) -> Vec<Value> {
    testkit::recorded("util.json")[name].as_array().unwrap().clone()
}

fn check(name: &str, got: impl Fn(&Value) -> Value) {
    let wrong: Vec<String> = cases(name)
        .iter()
        .filter(|c| got(c) != c["out"])
        .map(|c| format!("{}: got {}, recorded {}", c["in"], got(c), c["out"]))
        .collect();
    assert!(wrong.is_empty(), "{name}, {} of {} differ:\n{}", wrong.len(), cases(name).len(), wrong.join("\n"));
}

#[test]
fn hex_encodes_lowercase_byte_pairs() {
    assert_eq!(util::hex(&[0x00, 0x0f, 0x10, 0xab, 0xff]), "000f10abff");
    assert_eq!(util::hex(&[]), "");
}

#[test]
fn timestamp_matches_the_recorded_cases() {
    check("timestamp", |c| json!(util::timestamp(c["in"].as_str().unwrap()).map(|t| t.as_nanosecond().to_string())));
}

#[test]
fn parse_json_matches_the_recorded_cases() {
    check("parse_json", |c| json!(util::parse_json(c["in"].as_str().unwrap()).ok().map(|v| json!({"ok": v}))));
}

#[test]
fn lines_matches_the_recorded_cases() {
    check("lines", |c| json!(util::lines(c["in"].as_str().unwrap())));
}

#[test]
fn glob_matches_the_recorded_cases() {
    let tree = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/glob_tree/");
    check("glob", |c| {
        let found = util::glob(&std::path::Path::new(tree).join(c["in"].as_str().unwrap()));
        json!(found.iter().map(|p| p.to_str().unwrap().strip_prefix(tree).unwrap().to_string()).collect::<Vec<_>>())
    });
}

#[test]
fn matches_matches_the_recorded_cases() {
    check("matches", |c| json!(util::matches(c["in"][0].as_str().unwrap(), c["in"][1].as_str().unwrap())));
}
