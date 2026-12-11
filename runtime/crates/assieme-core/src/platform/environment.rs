// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! Which environment variables survive a core restart, and the environment programs get: with Linux services' and
//! macOS SSH agents' special cases.

/// What marks a process as an ssh login's.
pub const SSH_LOGIN: &[&str] = &["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"];

/// This process's environment, without what isn't UTF-8.
pub fn utf8_vars() -> impl Iterator<Item = (String, String)> {
    std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
}

/// Application settings survive a restart; session paths and lifecycle marks do not move.
pub(crate) fn restored_environment(
    saved: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    current: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    fresh: bool,
) -> std::collections::BTreeMap<std::ffi::OsString, std::ffi::OsString> {
    use std::ffi::OsStr;
    let current: std::collections::BTreeMap<_, _> = current.into_iter().collect();
    #[allow(unused_mut)]
    let mut saved: Vec<_> = saved.into_iter().collect();
    #[cfg(target_os = "linux")]
    let service = fresh
        && current.contains_key(OsStr::new("INVOCATION_ID"))
        && current
            .get(OsStr::new("XDG_RUNTIME_DIR"))
            .is_some_and(|dir| dir == super::systemd::runtime_dir().as_os_str());
    #[cfg(target_os = "linux")]
    let ssh = service && saved.iter().any(|(k, _)| SSH_LOGIN.iter().any(|name| k == name));
    #[cfg(target_os = "linux")]
    if service {
        let utf8 =
            saved.into_iter().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect();
        saved = super::systemd::service_env(utf8).into_iter().map(|(k, v)| (k.into(), v.into())).collect();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = fresh;
    #[cfg(target_os = "macos")]
    // A logged-out login leaves its agent socket on disk with nobody listening.
    let stale_agent = saved
        .iter()
        .any(|(key, value)| key == "SSH_AUTH_SOCK" && std::os::unix::net::UnixStream::connect(value).is_err());
    // An SSH launcher's agent is forwarded: it ends with that connection.
    #[cfg(target_os = "macos")]
    let forwarded = SSH_LOGIN.iter().any(|name| current.contains_key(OsStr::new(name)));
    let named = |key: &OsStr, name: &str| key == name;
    let local = |key: &OsStr| {
        let paths = [
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "XDG_STATE_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_RUNTIME_DIR",
            "ASM_SESSION",
            "ASM_SOCKET",
        ];
        #[allow(unused_mut)]
        let mut keep = paths.iter().any(|name| named(key, name));
        #[cfg(target_os = "linux")]
        {
            keep |= super::systemd::SERVICE.iter().any(|name| named(key, name));
            keep |= ssh && super::systemd::SESSION.iter().any(|name| named(key, name));
        }
        #[cfg(target_os = "macos")]
        {
            keep |= named(key, "XPC_SERVICE_NAME");
            keep |= stale_agent && named(key, "SSH_AUTH_SOCK");
        }
        keep
    };
    let discarded = |key: &OsStr| {
        #[cfg(target_os = "macos")]
        if named(key, "XPC_FLAGS") {
            return true;
        }
        [crate::sweep::VAR, crate::sweep::RUNTIME, "ASM_LAUNCHD_DIRECT", "ASM_LAUNCHD_DETACH", "_HC_RESPONSIBLE_PID"]
            .iter()
            .any(|name| named(key, name))
    };
    let mut env: std::collections::BTreeMap<_, _> =
        saved.into_iter().filter(|(key, _)| !local(key) && !discarded(key)).collect();
    env.extend(current.into_iter().filter(|(key, _)| local(key) && !discarded(key)));
    #[cfg(target_os = "macos")]
    if stale_agent && forwarded {
        env.remove(OsStr::new("SSH_AUTH_SOCK"));
    }
    env.insert(crate::sweep::RUNTIME.into(), "1".into());
    env
}

/// The core's environment as programs get it: never an ssh login's marks,
/// and on Linux the login session as the user manager has it now.
pub async fn program_env() -> std::collections::BTreeMap<String, String> {
    #[allow(unused_mut)]
    let mut env: std::collections::BTreeMap<String, String> = utf8_vars().collect();
    #[cfg(target_os = "linux")]
    {
        env.retain(|k, _| !super::systemd::SERVICE.contains(&k.as_str()));
        if let Ok(Some(manager)) = tokio::task::spawn_blocking(super::systemd::manager_env).await {
            super::systemd::apply_session(&mut env, &manager);
        }
    }
    #[cfg(target_os = "macos")]
    env.remove("XPC_FLAGS");
    env.retain(|k, _| !SSH_LOGIN.contains(&k.as_str()));
    super::drop_unreachable_displays(&mut env);
    env
}

#[cfg(test)]
#[path = "environment_tests.rs"]
mod tests;
