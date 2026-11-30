mod assieme_service;
mod bridge;
mod cli_install;
mod frame;
mod menubar;

use bridge::Stream;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{Emitter, Manager, State};

/// Live terminal streams by id. Only `bridge.ts` calls these commands.
#[derive(Default)]
struct Streams {
    next: AtomicU32,
    open: Mutex<HashMap<u32, Stream>>,
}

/// How long a brain call may take: 20 s, unless the page asks for longer (Help me choose waits for an agent).
fn timeout_for(timeout_s: Option<u64>) -> std::time::Duration {
    std::time::Duration::from_secs(timeout_s.unwrap_or(20))
}

#[tauri::command]
async fn brain_call(
    method: String,
    params: Value,
    timeout_s: Option<u64>,
) -> Result<Value, String> {
    // Socket I/O blocks: keep it off the async workers so a slow brain can't stall terminal commands.
    let timeout = timeout_for(timeout_s);
    tauri::async_runtime::spawn_blocking(move || {
        bridge::call_at_with(&bridge::brain_socket(), &method, params, timeout)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn terminal_open(
    streams: State<'_, Streams>,
    address: String,
    cols: u16,
    rows: u16,
    observe: bool,
    on_data: Channel<InvokeResponseBody>,
    on_close: Channel<String>,
) -> Result<u32, String> {
    // Socket I/O blocks: off the async workers, like brain_call
    let s = tauri::async_runtime::spawn_blocking(move || {
        Stream::open(
            &bridge::core_socket("assieme"),
            &address,
            cols,
            rows,
            observe,
            move |b| {
                let _ = on_data.send(InvokeResponseBody::Raw(b));
            },
            move |why| {
                let _ = on_close.send(why);
            },
        )
    })
    .await
    .map_err(|e| e.to_string())??;
    let id = streams.next.fetch_add(1, Ordering::Relaxed);
    streams.open.lock().unwrap().insert(id, s);
    Ok(id)
}

// Input, resize and close only queue a frame (Stream writes on a thread of its own), so holding the lock is brief.
#[tauri::command]
async fn terminal_input(streams: State<'_, Streams>, id: u32, data: Vec<u8>) -> Result<(), String> {
    match streams.open.lock().unwrap().get(&id) {
        Some(s) => s.input(&data),
        None => Err(format!("no terminal stream {id}")),
    }
}

#[tauri::command]
async fn terminal_resize(
    streams: State<'_, Streams>,
    id: u32,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    match streams.open.lock().unwrap().get(&id) {
        Some(s) => s.resize(cols, rows),
        None => Err(format!("no terminal stream {id}")),
    }
}

#[tauri::command]
async fn terminal_close(streams: State<'_, Streams>, id: u32) -> Result<(), String> {
    if let Some(s) = streams.open.lock().unwrap().remove(&id) {
        s.close();
    }
    Ok(())
}

/// Read-only text of a terminal in any session: the only access to sessions other than `assieme`.
#[tauri::command]
async fn terminal_read(session: String, address: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        bridge::read_text_at(&bridge::core_socket(&session), &address)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// True while the start-up install (after the app moved or updated) is running.
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// Where everything lives: this app's Resources folder, the person's home and the state folder.
fn layout(app: &tauri::AppHandle) -> Result<assieme_service::Layout, String> {
    let res = app.path().resource_dir().map_err(|e| e.to_string())?;
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    Ok(assieme_service::Layout::new(
        res,
        home,
        std::env::var("XDG_STATE_HOME").ok(),
    ))
}

/// Why the last install failed, for Show details and Copy diagnostics; cleared by one that works.
static LAST_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// One install or restart at a time: two at once race on launchctl, the copied core and the tmp files. A second
/// one waits, then finds the service up (an install is safe to repeat).
static SERVICE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn install_service(layout: &assieme_service::Layout) -> Result<(), String> {
    let _one = SERVICE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let path = assieme_service::login_path(&shell, &std::env::var("PATH").unwrap_or_default());
    let got = assieme_service::install(layout, &path, "launchctl", |n| std::env::var(n).ok());
    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = got.as_ref().err().cloned();
    got
}

fn details_of(app: &tauri::AppHandle) -> Result<serde_json::Value, String> {
    let layout = layout(app)?;
    let error = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok(assieme_service::details(
        &layout,
        INSTALLING.load(Ordering::Relaxed),
        error.as_deref(),
    ))
}

/// The service's state, its parts and its log's last lines (0a and 0b's Show details).
#[tauri::command]
async fn service_details(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || details_of(&app))
        .await
        .map_err(|e| e.to_string())?
}

/// The text Copy diagnostics puts on the clipboard.
#[tauri::command]
async fn diagnostics(app: tauri::AppHandle) -> Result<String, String> {
    let version = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let home = app.path().home_dir().map_err(|e| e.to_string())?;
        details_of(&app).map(|d| assieme_service::diagnostics(&d, &version, &home))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn service_running(app: tauri::AppHandle) -> bool {
    if INSTALLING.load(Ordering::Relaxed) {
        return true; // the start-up install is still bringing the service up: starting counts as running
    }
    let Ok(layout) = layout(&app) else {
        return false;
    };
    tauri::async_runtime::spawn_blocking(move || assieme_service::running(&layout))
        .await
        .unwrap_or(false)
}

/// True while the start-up install runs: First run says "Getting Assieme ready…" instead of offering to start it.
#[tauri::command]
fn service_installing() -> bool {
    INSTALLING.load(Ordering::Relaxed)
}

/// Install Assieme's service: the login job and its brain, with the runtime bundled inside the app.
#[tauri::command]
async fn service_install(app: tauri::AppHandle) -> Result<(), String> {
    let layout = layout(&app)?;
    if assieme_service::misplaced(&layout.resources) {
        return Err("move Assieme to Applications first".into());
    }
    tauri::async_runtime::spawn_blocking(move || install_service(&layout))
        .await
        .map_err(|e| e.to_string())?
}

/// The app runs from Downloads or a disk image (see `assieme_service::misplaced`).
#[tauri::command]
fn app_misplaced(app: tauri::AppHandle) -> bool {
    layout(&app).is_ok_and(|l| assieme_service::misplaced(&l.resources))
}

/// Move to Applications: copy this app there, open the copy and quit this one.
#[tauri::command]
async fn app_move(app: tauri::AppHandle) -> Result<(), String> {
    let res = app.path().resource_dir().map_err(|e| e.to_string())?;
    let dest = tauri::async_runtime::spawn_blocking(move || {
        assieme_service::move_to(&res, std::path::Path::new("/Applications"))
    })
    .await
    .map_err(|e| e.to_string())??;
    let opened = std::process::Command::new("open")
        .arg("-n")
        .arg(&dest)
        .status()
        .map_err(|e| e.to_string())?;
    if !opened.success() {
        return Err(format!(
            "Assieme was copied to {} but didn't open, so this copy keeps running.",
            dest.display()
        ));
    }
    app.exit(0);
    Ok(())
}

/// Command line tools (Settings › General): the launcher, which runs `asm cli` from this app.
fn cli_paths(app: &tauri::AppHandle) -> Result<(PathBuf, PathBuf), String> {
    let res = app.path().resource_dir().map_err(|e| e.to_string())?;
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    Ok((res.join("asm-bin/assieme-core"), home))
}

#[tauri::command]
async fn cli_status(app: tauri::AppHandle) -> Result<cli_install::CliStatus, String> {
    let (asm, home) = cli_paths(&app)?;
    Ok(cli_install::status(&home, &asm))
}

#[tauri::command]
async fn cli_install(app: tauri::AppHandle) -> Result<cli_install::CliStatus, String> {
    let (asm, home) = cli_paths(&app)?;
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let path = assieme_service::login_path(&shell, &std::env::var("PATH").unwrap_or_default());
    cli_install::install(&asm, &path, &home, "osascript")
}

#[tauri::command]
async fn cli_remove(app: tauri::AppHandle) -> Result<cli_install::CliStatus, String> {
    let (asm, home) = cli_paths(&app)?;
    cli_install::remove(&asm, &home, "osascript")
}

/// The team of each agent running on this Mac: the core's live terminals that belong to a team. None when the core
/// doesn't answer while a holder (which keeps agents' terminals alive without the core) is still there: can't tell.
fn live_agents() -> Option<Vec<String>> {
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
async fn quit_check() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(live_agents)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Assieme's service isn't answering, so it can't tell whether agents are running. Try again in a moment.".into())
}

#[tauri::command]
async fn quit_sheet(app: tauri::AppHandle, open: bool) -> Result<(), String> {
    menubar::quit_sheet(&app, open)
}

/// A complete quit stops the service and removes its login start, so no part of Assieme runs until the app opens again.
fn stop_service(app: &tauri::AppHandle) -> Result<(), String> {
    let layout = layout(app)?;
    let _one = SERVICE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assieme_service::remove(&layout, "launchctl")
}

/// A quit macOS asks for (the Dock, the app switcher, AppleScript, logout). tao answers none of these itself, so the
/// app quits at once and leaves the service and its agents running; this answers `applicationShouldTerminate:` instead.
/// With no agents running the service stops and the app quits, as ⌘Q does; otherwise, or when it can't tell, the quit
/// is cancelled and the panel asks first, as Quit Assieme… does. The app's own exits stop tao's loop and never come here.
#[cfg(target_os = "macos")]
mod quit_hook {
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use std::sync::OnceLock;
    use tauri::{Emitter, Manager};

    static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
    const CANCEL: usize = 0; // NSTerminateCancel
    const NOW: usize = 1; // NSTerminateNow

    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        let Some(app) = APP.get() else { return NOW };
        if super::live_agents().is_some_and(|a| a.is_empty()) {
            if let Err(e) = super::stop_service(app) {
                eprintln!("assieme: stopping the service at quit failed: {e}");
            }
            return NOW;
        }
        if let Some(w) = app.get_webview_window("menu") {
            let _ = w.show();
            let _ = w.emit("quit-ask", ());
        }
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
async fn quit(app: tauri::AppHandle, stop: bool) -> Result<(), String> {
    if stop {
        let handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || stop_service(&handle))
            .await
            .map_err(|e| e.to_string())??;
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
async fn window_open(
    app: tauri::AppHandle,
    team: Option<String>,
    role: Option<String>,
    view: Option<String>,
) {
    menubar::hide_panel(&app);
    menubar::open_window(&app, team.as_deref(), role.as_deref(), view.as_deref());
}

#[tauri::command]
async fn menu_fit(app: tauri::AppHandle, height: f64) -> Result<(), String> {
    menubar::fit_panel(&app, height)
}

/// macOS's notification question, asked at the first Open my team or Start rather than at launch. True if allowed.
#[tauri::command]
async fn notifications_ask() -> bool {
    menubar::notifications_ask().await
}

#[tauri::command]
async fn notifications_off() -> bool {
    menubar::notifications_off().await
}

/// The one fix macOS leaves to the person: its own page for notifications.
#[tauri::command]
async fn notification_settings_open() -> Result<(), String> {
    std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.Notifications-Settings.extension")
        .status()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The Mac's standard menu, plus Settings… (⌘,) under About, New Team (⌘N) at the top of File, where Mac apps keep them,
/// and Command Palette… (⌘K) at the top of View. The window's other keys (⌘1–⌘9, ⌘J) stay in the page: as menu keys
/// they would fire while a text field or a terminal has focus.
fn app_menu(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind, PredefinedMenuItem};
    let menu = Menu::default(app)?;
    for (i, item) in menu.items()?.into_iter().enumerate() {
        let MenuItemKind::Submenu(sub) = item else {
            continue;
        };
        if i == 0 {
            sub.insert(
                &MenuItem::with_id(app, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?,
                2,
            )?;
            sub.insert(&PredefinedMenuItem::separator(app)?, 3)?;
            // macOS's own Quit ends the app outright; Assieme's decides whether agents keep it in the menu bar
            let quit = sub.items()?.into_iter().position(|x| {
                x.as_predefined_menuitem()
                    .and_then(|p| p.text().ok())
                    .is_some_and(|t| t.starts_with("Quit"))
            });
            if let Some(at) = quit {
                sub.remove_at(at)?;
                sub.insert(
                    &MenuItem::with_id(app, "quit", "Quit Assieme", true, Some("CmdOrCtrl+Q"))?,
                    at,
                )?;
            }
        } else if sub.text()? == "File" {
            sub.insert(
                &MenuItem::with_id(app, "new-team", "New Team", true, Some("CmdOrCtrl+N"))?,
                0,
            )?;
            sub.insert(&PredefinedMenuItem::separator(app)?, 1)?;
        } else if sub.text()? == "View" {
            sub.insert(
                &MenuItem::with_id(
                    app,
                    "palette",
                    "Command Palette…",
                    true,
                    Some("CmdOrCtrl+K"),
                )?,
                0,
            )?;
            sub.insert(&PredefinedMenuItem::separator(app)?, 1)?;
        }
    }
    app.set_menu(menu)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(Streams::default())
        .manage(menubar::LastHidden::default())
        .setup(|app| {
            app_menu(app.handle())?;
            // The app moved or updated: the job or brain.json names another Resources folder.
            if let Ok(layout) = layout(app.handle())
                && !assieme_service::misplaced(&layout.resources) // First run offers Move to Applications first
                && assieme_service::needs_install(&layout)
            {
                INSTALLING.store(true, Ordering::Relaxed);
                std::thread::spawn(move || {
                    let _ = install_service(&layout);
                    INSTALLING.store(false, Ordering::Relaxed);
                });
            }
            // Updated in place: the job is right, but the core still running is the old build.
            else if let Ok(layout) = layout(app.handle()) {
                std::thread::spawn(move || {
                    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
                    let path = assieme_service::login_path(
                        &shell,
                        &std::env::var("PATH").unwrap_or_default(),
                    );
                    let _one = SERVICE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                    if let Err(e) = assieme_service::restart_if_outdated(&layout, &path, |n| {
                        std::env::var(n).ok()
                    }) {
                        eprintln!("assieme: restarting the updated service failed: {e}");
                    }
                });
            }
            // Scheduled runs start only while Assieme is open: tell the brain now and every minute. After the Mac
            // wakes, the next beat starts a run it slept through, once.
            std::thread::spawn(|| {
                loop {
                    let _ = bridge::call_at_with(
                        &bridge::brain_socket(),
                        "schedule.tick",
                        serde_json::json!({}),
                        std::time::Duration::from_secs(20),
                    );
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
            });
            #[cfg(target_os = "macos")]
            quit_hook::install(app.handle());
            Ok(menubar::setup(app.handle())?)
        })
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "quit" {
                // ⌘Q while agents run, or when it can't tell: Assieme stays in the menu bar, so it never runs out of sight
                if live_agents().is_some_and(|a| a.is_empty()) {
                    let app = app.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = stop_service(&app) {
                            eprintln!("assieme: stopping the service at quit failed: {e}");
                        }
                        app.exit(0);
                    });
                } else {
                    menubar::to_background(app);
                }
                return;
            }
            let to = match event.id().as_ref() {
                "settings" => "assieme-settings",
                "new-team" => "assieme-new-team",
                "palette" => "assieme-palette",
                _ => return,
            };
            menubar::open_window(app, None, None, None);
            let _ = app.emit_to("main", to, ());
        })
        .on_window_event(menubar::window_event)
        // The main window starts hidden (tauri.conf.json) so it never shows a frame in the wrong theme. Once its page
        // has loaded, its CSS already has the theme: show it here, so a failing script can never leave no window.
        .on_page_load(|webview, payload| {
            if webview.label() == "main"
                && payload.event() == tauri::webview::PageLoadEvent::Finished
            {
                let _ = webview.window().show();
            }
        })
        .invoke_handler(tauri::generate_handler![
            brain_call,
            terminal_open,
            terminal_input,
            terminal_resize,
            terminal_close,
            terminal_read,
            service_running,
            service_install,
            service_installing,
            service_details,
            diagnostics,
            app_misplaced,
            app_move,
            notifications_ask,
            window_open,
            menu_fit,
            notifications_off,
            notification_settings_open,
            cli_status,
            cli_install,
            cli_remove,
            quit_check,
            quit_sheet,
            quit
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(menubar::run_event);
}

#[cfg(test)]
mod tests {
    use super::timeout_for;
    use std::time::Duration;

    #[test]
    fn brain_calls_wait_20s_unless_told() {
        assert_eq!(timeout_for(None), Duration::from_secs(20));
        assert_eq!(timeout_for(Some(180)), Duration::from_secs(180));
    }
}
