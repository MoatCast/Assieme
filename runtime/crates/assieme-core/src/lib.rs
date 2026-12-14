// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
/// A line in the core's or a holder's log. `eprintln!` panics when the log cannot be written, as on a full disk, and
/// that ended the thread that saves terminals.
macro_rules! logln {
    ($($line:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($line)*);
    }};
}

pub mod addr;
pub mod api;
pub mod attach;
pub mod brain;
pub mod cli;
pub mod client;
pub mod config;
pub mod delivery;
pub mod events;
pub mod exec;
pub mod files;
pub mod foreground;
pub mod holder;
pub mod holder_proto;
pub mod input;
mod kept;
pub mod keys;
pub mod locale;
pub mod machines;
pub mod notes;
pub mod paths;
pub mod picker;
pub mod platform;
pub mod prompt;
pub mod put;
pub mod relay;
pub mod remote;
mod restart;
pub mod rpc;
pub mod runtime;
pub mod server;
pub mod status;
pub mod stitch;
pub mod sweep;
pub mod templates;
pub mod terminals;
pub mod viewers;
pub mod wait;
pub mod wire;

/// The folder tests put their scratch data in: `ASM_TEST_TMPDIR` if set, else
/// /var/tmp, whose short path keeps socket paths under the macOS limit.
#[cfg(test)]
pub(crate) fn test_tmp() -> std::path::PathBuf {
    std::env::var_os("ASM_TEST_TMPDIR").map_or_else(|| "/var/tmp".into(), Into::into)
}
