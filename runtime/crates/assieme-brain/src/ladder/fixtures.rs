//! Helpers the ladder's tests share.
use jiff::Timestamp;
use serde_json::{Map, Value};

/// `t` seconds after 1970.
pub fn at(t: i64) -> Timestamp {
    Timestamp::from_second(t).unwrap()
}

/// Each value as the JSON object it is.
pub fn rows(values: &[Value]) -> Vec<Map<String, Value>> {
    values.iter().map(|v| v.as_object().unwrap().clone()).collect()
}
