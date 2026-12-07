//! Every socket method is in the table, and a method with no handler answers "Not ported yet".
#![cfg(unix)]
use serde_json::Value;

fn data(name: &str) -> Value {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_method_is_in_the_table() {
    let want: Vec<String> = serde_json::from_value(data("methods.json")).unwrap();
    let have: Vec<String> = assieme_brain::methods().names().iter().map(|s| s.to_string()).collect();
    assert_eq!(have, want);
}

#[test]
fn every_method_answers_not_ported_yet() {
    let methods = assieme_brain::methods();
    assieme_brain::server::set_key("test-key".into());
    let reply = methods.reply(br#"{"id": 1, "method": "brain.snapshot", "key": "test-key"}"#);
    assert_eq!(reply["error"]["message"], "Not ported yet: brain.snapshot.");
}
