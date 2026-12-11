//! Every socket method is in the table, and a method with no handler answers "Not ported yet".
#![cfg(unix)]
use crate::testkit;

use testkit::recorded as data;

#[test]
fn every_method_is_in_the_table() {
    let want: Vec<String> = serde_json::from_value(data("methods.json")).unwrap();
    let have: Vec<String> = assieme_brain::methods().names().iter().map(|s| s.to_string()).collect();
    assert_eq!(have, want);
}

#[test]
fn a_method_without_a_handler_answers_not_ported() {
    let methods = assieme_brain::methods();
    assieme_brain::server::set_key("test-key".into());
    let reply = methods.reply(br#"{"id": 1, "method": "brain.snapshot", "key": "test-key"}"#);
    assert_eq!(reply["error"]["message"], "Not ported yet: brain.snapshot.");
}
