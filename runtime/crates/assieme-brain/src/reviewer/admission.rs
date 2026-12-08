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

/// One question to the source, answered in `schema`; None when it gives no answer.
pub fn ask(source: &Source, system: &str, user: &str, schema: &Value) -> Option<Value> {
    match (source, endpoint(source)) {
        (Source::Claude, _) => claude::ask(system, user, schema).ok(),
        (Source::Server { .. } | Source::Paired { .. }, Some(e)) => {
            net::ask(&e, &model_of(source), system, user, schema).ok()
        }
        _ => None,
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
