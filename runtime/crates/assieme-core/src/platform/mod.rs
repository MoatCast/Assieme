// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! What differs between macOS and Linux, behind one small surface: connections,
//! terminals, process trees, the console, files. Everything above it is shared.

mod session;
pub use session::{LoginSession, holder_current};

mod unix;
pub use unix::*;

mod environment;
pub use environment::*;

#[cfg(target_os = "linux")]
mod linux_login;
#[cfg(target_os = "linux")]
pub mod systemd;

/// Only a new SSH-started Linux core imports login settings; holders inherit the core.
#[allow(unused_variables)]
pub fn core_environment(cmd: &mut std::process::Command, state: &std::path::Path) {
    #[cfg(target_os = "linux")]
    linux_login::apply(cmd, state);
}

#[cfg(target_os = "macos")]
mod macos_appkit;
#[cfg(target_os = "macos")]
mod macos_bundle;
#[cfg(target_os = "macos")]
mod macos_launchd;
#[cfg(target_os = "macos")]
mod macos_responsibility;
#[cfg(target_os = "macos")]
mod macos_session;
#[cfg(target_os = "macos")]
mod macos_shutdown;

/// Whether this core's systemd user manager stays alive after the last logout,
/// and the account an administrator can enable lingering for.
pub fn logout_linger() -> (Option<bool>, Option<String>) {
    #[cfg(target_os = "linux")]
    {
        systemd::logout_linger()
    }
    #[cfg(not(target_os = "linux"))]
    {
        (None, None)
    }
}

/// Refresh logout survival away from request handling.
pub fn start_logout_linger() {
    #[cfg(target_os = "linux")]
    systemd::start_logout_linger();
}

/// Run before threads or runtime setup: a launchd launcher forks the core here.
pub fn daemon_startup() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_bundle::installer_startup();
        macos_responsibility::holder_startup();
        macos_launchd::startup()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// A parsed serve may have come from an older updater's direct spawn.
pub fn prepare_core() {
    #[cfg(target_os = "macos")]
    macos_launchd::prepare_core();
}

/// Complete the holder's background-app registration before starting threads or terminals.
pub fn prepare_holder() {
    #[cfg(target_os = "macos")]
    if let Err(error) = macos_appkit::check_in() {
        logln!("holder: background app registration unavailable: {error}");
    }
}

pub fn login_session() -> Option<LoginSession> {
    #[cfg(target_os = "macos")]
    {
        macos_session::current()
    }
    #[cfg(not(target_os = "macos"))]
    None
}

pub fn connect_for_app(paths: &crate::paths::Paths) -> Result<Stream, crate::rpc::RpcError> {
    #[cfg(target_os = "macos")]
    {
        macos_session::connect(paths)
    }
    #[cfg(not(target_os = "macos"))]
    crate::client::connect_or_start(paths)
}

#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub fn holder_can_start_core(session: Option<LoginSession>) -> bool {
    #[cfg(target_os = "macos")]
    if let Some(id) = macos_session::graphic_session()
        .ok()
        .flatten()
        .or_else(|| session.filter(|s| s.gui == Some(true)).map(|s| s.id))
    {
        return macos_appkit::gui_session_usable(id);
    }
    true
}

/// Daemons must not keep launchd's 256-fd or systemd's 1024-fd soft limit.
pub(crate) fn raise_nofile_limit() {
    if let Err(error) = unix::raise_nofile_limit() {
        logln!("cannot raise open file limit; using inherited limit: {error}");
    }
}

pub fn core_executable(exe: &std::path::Path) -> std::path::PathBuf {
    #[cfg(target_os = "macos")]
    {
        macos_bundle::core_executable(exe)
    }
    #[cfg(not(target_os = "macos"))]
    exe.to_path_buf()
}

/// macOS cores leave the app's process coalition; holders inherit the core's.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub fn spawn_core_job(cmd: &mut std::process::Command, log: &std::path::Path) -> bool {
    #[cfg(target_os = "macos")]
    if cmd.get_args().next() == Some(std::ffi::OsStr::new("serve")) {
        return macos_launchd::spawn(cmd, log);
    }
    false
}

pub fn update_source(path: &std::path::Path) -> std::path::PathBuf {
    #[cfg(target_os = "macos")]
    if path.is_dir() {
        return path.join(macos_bundle::EXECUTABLE);
    }
    path.to_path_buf()
}

pub fn bundle_update_hint() -> Option<&'static str> {
    cfg!(target_os = "macos")
        .then_some("use asm update, or --from 'Assieme Core.app' (its Contents/MacOS/assieme-core also works)")
}

/// Keep the early shutdown watch alive for the core's lifetime.
pub fn monitor_host_shutdown() -> impl Sized {
    #[cfg(target_os = "macos")]
    {
        macos_shutdown::monitor()
    }
}

/// Whether the host is shutting down.
pub fn host_shutdown_in_progress() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_shutdown::in_progress()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// 32 random hex digits (ids, socket and folder names).
pub fn random_hex() -> String {
    let mut bytes = [0u8; 16];
    random_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Signal numbers as the holder protocol carries them.
pub mod signal {
    pub const HUP: i32 = 1;
    pub const INT: i32 = 2;
    pub const KILL: i32 = 9;
    pub const TERM: i32 = 15;
}
