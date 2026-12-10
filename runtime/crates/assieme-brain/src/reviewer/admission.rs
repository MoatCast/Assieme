//! How the reviewer asks its chosen source, and the private files it writes.
use super::sources::{self, Source};
use super::{claude, net};
use crate::prelude::*;

pub(crate) fn model_of(source: &Source) -> String {
    match source {
        Source::Claude => claude::CLAUDE_MODEL.into(),
        Source::Server { model, .. } | Source::Paired { model } => model.clone(),
        Source::None => String::new(),
    }
}

pub(crate) fn endpoint(source: &Source) -> Option<net::Endpoint> {
    match source {
        Source::Server { base, .. } => Some(net::Endpoint { base: base.clone(), pin: None, key: None }),
        Source::Paired { .. } => sources::paired(),
        _ => None,
    }
}

/// One question to the source, answered in `schema`. Without an answer, why: `unreachable` when no model server
/// listens there or its computer cannot be reached, else `failed`.
pub fn ask(source: &Source, system: &str, user: &str, schema: &Value) -> Result<Value, &'static str> {
    match (source, endpoint(source)) {
        (Source::Claude, _) => claude::ask(system, user, schema).map_err(|_| "failed"),
        (Source::Server { .. } | Source::Paired { .. }, Some(e)) => {
            net::ask(&e, &model_of(source), system, user, schema).map_err(|e| why(&e))
        }
        _ => Err("failed"),
    }
}

/// A connection refused or a computer not reached is `unreachable`; a timeout is a server that is there but slow.
fn why(e: &net::NetError) -> &'static str {
    let unreached = |s: &str| {
        let s = s.to_lowercase();
        ["refused", "unreachable", "no route to host", "host is down"].iter().any(|w| s.contains(w))
    };
    match e {
        net::NetError::Bad(s) if unreached(s) => "unreachable",
        _ => "failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_port_is_unreachable() {
        // Port 9 (discard) has no listener on a test machine: the connection is refused
        let closed = Source::Server { base: "http://127.0.0.1:9".into(), model: "m".into() };
        assert_eq!(ask(&closed, "s", "u", &serde_json::json!({})), Err("unreachable"));
        assert_eq!(why(&net::NetError::Timeout), "failed");
        assert_eq!(why(&net::NetError::Http(500)), "failed");
    }
}

/// A file only the person can read, replaced whole.
pub(crate) fn write_private(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
    let tmp = file.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp); // `mode` applies only to a new file
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?.write_all(text.as_bytes())?;
    std::fs::rename(tmp, file)
}
