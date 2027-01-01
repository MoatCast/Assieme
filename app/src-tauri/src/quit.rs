//! Quitting: ⌘Q, Quit Assieme… in the panel and the quits macOS asks for. With agents running the panel asks first;
//! otherwise the service stops with the app.
use crate::{SERVICE_LOCK, assieme_service, bridge, layout, menubar};
use tauri::{Emitter, Manager};

/// The team of each agent running on this Mac: the core's live terminals that belong to a team. None when the core
/// doesn't answer while a holder (which keeps agents' terminals alive without the core) is still there: can't tell.
pub fn live_agents() -> Option<Vec<String>> {
    let sock = bridge::core_socket("assieme");
    let ask = |secs| {
        bridge::call_at_with(
            &sock,
            "terminal.list",
            serde_json::json!({}),
            std::time::Duration::from_secs(secs),
        )
    };
    let Ok(list) = ask(1).or_else(|_| ask(5)) else {
        return (!holders_at(&sock)).then(Vec::new);
    };
    let rows = list["terminals"].as_array().cloned().unwrap_or_default();
    Some(
        rows.iter()
            .filter(|t| t["state"] == "live")
            .filter_map(|t| t["labels"]["assieme.team"].as_str().map(String::from))
            .collect(),
    )
}

/// Holders listen beside the core's socket, on `<name>.holder.sock` and `<name>.holder.<id>.sock`.
fn holders_at(core: &std::path::Path) -> bool {
    let (Some(dir), Some(stem)) = (core.parent(), core.file_stem().and_then(|s| s.to_str())) else {
        return false;
    };
    let prefix = format!("{stem}.holder.");
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with(&prefix) && name.ends_with("sock")
        })
}

#[tauri::command]
pub async fn quit_check() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(live_agents)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Assieme's service isn't answering, so it can't tell whether agents are running. Try again in a moment.".into())
}

#[tauri::command]
pub async fn quit_sheet(app: tauri::AppHandle, open: bool, beside: bool) -> Result<(), String> {
    menubar::quit_sheet(&app, open, beside)
}

/// A complete quit stops the service and removes its login start, so no part of Assieme runs until the app opens again.
pub fn stop_service(app: &tauri::AppHandle) -> Result<(), String> {
    let layout = layout(app)?;
    let _one = SERVICE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assieme_service::remove(&layout, "launchctl")
}

/// Stops the service for a quit with no agents running, and whether the app may quit now. When it didn't stop, the
/// panel opens and tries once more, as Quit Assieme… does, and shows why the app stays open.
pub fn stop_or_ask(app: &tauri::AppHandle) -> bool {
    let stopped = stop_service(app);
    if let Err(e) = &stopped {
        eprintln!("assieme: stopping the service at quit failed: {e}");
        ask_first(app);
    }
    stopped.is_ok()
}

/// Agents run, or it can't tell: the panel shows "Stop agents and quit?".
pub fn ask_first(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("menu") {
        let _ = w.show();
        let _ = w.emit("quit-ask", ());
    }
}

/// A quit macOS asks for (the Dock, the app switcher, AppleScript, logout). tao answers none of these itself, so the
/// app quits at once and leaves the service and its agents running; this answers `applicationShouldTerminate:` instead.
/// With no agents running the service stops and the app quits, as ⌘Q does; otherwise, when it can't tell or when the
/// service doesn't stop, the quit is cancelled and the panel asks first, as Quit Assieme… does. The app's own exits stop
/// tao's loop and never come here.
pub mod quit_hook {
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use std::sync::OnceLock;

    static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
    const CANCEL: usize = 0; // NSTerminateCancel
    const NOW: usize = 1; // NSTerminateNow

    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        let Some(app) = APP.get() else { return NOW };
        if super::live_agents().is_some_and(|a| a.is_empty()) {
            return if super::stop_or_ask(app) { NOW } else { CANCEL };
        }
        super::ask_first(app);
        CANCEL
    }

    pub fn install(app: &tauri::AppHandle) {
        let _ = APP.set(app.clone());
        let Some(class) = AnyClass::get(c"TaoAppDelegateParent") else {
            eprintln!("assieme: no app delegate to answer quit requests");
            return;
        };
        let f: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize = should_terminate;
        // SAFETY: the types string matches the function: NSUInteger return, self, _cmd, sender
        let added = unsafe {
            let imp: Imp = std::mem::transmute(f);
            objc2::ffi::class_addMethod(
                class as *const AnyClass as *mut AnyClass,
                objc2::sel!(applicationShouldTerminate:),
                imp,
                c"Q@:@".as_ptr(),
            )
        };
        if !added.as_bool() {
            eprintln!("assieme: the app delegate already answers quit requests");
        }
    }
}

/// Quit Assieme… in the menu bar panel. `stop`: no agents run, or the person chose to stop them: the service stops too.
#[tauri::command]
pub async fn quit(app: tauri::AppHandle, stop: bool) -> Result<(), String> {
    if stop {
        let handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || stop_service(&handle))
            .await
            .map_err(|e| e.to_string())??;
    }
    app.exit(0);
    Ok(())
}
