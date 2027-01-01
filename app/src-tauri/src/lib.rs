mod app_icon;
mod assieme_service;
mod bridge;
mod cli_install;
mod frame;
mod menubar;
mod quit;
mod updates;
mod windows;
#[doc(hidden)] // for tests/order_front.rs
pub use windows::order_front;

use bridge::Stream;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{Emitter, Manager, State};

/// Live terminal streams by id, and which window holds each. Only `bridge.ts` calls these commands.
#[derive(Default)]
struct Streams {
    next: AtomicU32,
    open: Mutex<(HashMap<u32, Stream>, Held)>,
}

/// The error `terminal_open` gives for a terminal another window shows; `bridge.ts` has the same words.
const ELSEWHERE: &str = "open in another window";

/// Which window shows each terminal: stream id → (terminal address, window label).
#[derive(Default)]
struct Held(HashMap<u32, (String, String)>);

impl Held {
    /// The other window showing this terminal. Two streams of one window (a panel and All terminals) never count.
    fn elsewhere(&self, address: &str, label: &str) -> Option<&str> {
        self.0
            .values()
            .find(|(a, l)| a == address && l != label)
            .map(|(_, l)| l.as_str())
    }

    /// Its streams and their addresses, no longer held.
    fn close_window(&mut self, label: &str) -> Vec<(u32, String)> {
        let gone: Vec<u32> = self
            .0
            .iter()
            .filter(|(_, (_, l))| l == label)
            .map(|(id, _)| *id)
            .collect();
        gone.into_iter()
            .map(|id| (id, self.0.remove(&id).unwrap().0))
            .collect()
    }

    /// After connecting, which takes a while: decides again, so two windows opening together can't both win and a window
    /// closed meanwhile holds no terminal. Ok: the other windows' streams to close; Err: why this one must be let go.
    fn keep(
        &mut self,
        id: u32,
        address: &str,
        label: &str,
        take: bool,
        open: bool,
    ) -> Result<Vec<u32>, String> {
        if !open {
            return Err("the window has closed".into());
        }
        if !take && self.elsewhere(address, label).is_some() {
            return Err(ELSEWHERE.into());
        }
        let others: Vec<u32> = self
            .0
            .iter()
            .filter(|(_, (a, l))| a == address && l != label)
            .map(|(id, _)| *id)
            .collect();
        for o in &others {
            self.0.remove(o);
        }
        self.0.insert(id, (address.into(), label.into()));
        Ok(others)
    }
}

/// Tells every window who shows this terminal now; `None`: nobody, so a window that was told "elsewhere" may take it.
fn shown<R: tauri::Runtime>(app: &tauri::AppHandle<R>, address: &str, by: Option<&str>) {
    let _ = app.emit(
        "terminal-shown",
        serde_json::json!({ "address": address, "by": by }),
    );
}

/// The window has gone: its streams close and their terminals are free.
pub(crate) fn window_closed<R: tauri::Runtime>(app: &tauri::AppHandle<R>, label: &str) {
    let streams = app.state::<Streams>();
    let gone: Vec<(Stream, String)> = {
        let mut open = streams.open.lock().unwrap();
        let held = open.1.close_window(label);
        held.into_iter()
            .filter_map(|(id, a)| open.0.remove(&id).map(|s| (s, a)))
            .collect()
    };
    for (s, address) in gone {
        s.close();
        shown(app, &address, None);
    }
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
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    streams: State<'_, Streams>,
    address: String,
    cols: u16,
    rows: u16,
    observe: bool,
    take: bool,
    on_data: Channel<InvokeResponseBody>,
    on_close: Channel<String>,
) -> Result<u32, String> {
    let label = window.label().to_string();
    if !take
        && streams
            .open
            .lock()
            .unwrap()
            .1
            .elsewhere(&address, &label)
            .is_some()
    {
        return Err(ELSEWHERE.into());
    }
    let at = address.clone();
    // Socket I/O blocks: off the async workers, like brain_call
    let s = tauri::async_runtime::spawn_blocking(move || {
        Stream::open(
            &bridge::core_socket("assieme"),
            &at,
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
    let taken: Vec<Stream> = {
        let mut open = streams.open.lock().unwrap();
        // Only reads Tauri's own list, which drops a window before its `Destroyed` arrives.
        let alive = app.get_webview_window(&label).is_some();
        match open.1.keep(id, &address, &label, take, alive) {
            Ok(others) => {
                open.0.insert(id, s);
                others.iter().filter_map(|o| open.0.remove(o)).collect()
            }
            Err(why) => {
                drop(open);
                s.close();
                return Err(why);
            }
        }
    };
    shown(&app, &address, Some(&label)); // first, so a window never takes its taken stream for a lost connection
    for t in taken {
        t.close();
    }
    Ok(id)
}

/// Brings forward the window showing this terminal.
#[tauri::command]
async fn terminal_go(
    app: tauri::AppHandle,
    streams: State<'_, Streams>,
    address: String,
) -> Result<(), String> {
    let label = streams
        .open
        .lock()
        .unwrap()
        .1
        .0
        .values()
        .find(|(a, _)| *a == address)
        .map(|(_, l)| l.clone());
    let w = label
        .and_then(|l| app.get_webview_window(&l))
        .ok_or("no window shows this terminal")?;
    let _ = w.show();
    let _ = w.unminimize();
    w.set_focus().map_err(|e| e.to_string())
}

// Input, resize and close only queue a frame (Stream writes on a thread of its own), so holding the lock is brief.
#[tauri::command]
async fn terminal_input(streams: State<'_, Streams>, id: u32, data: Vec<u8>) -> Result<(), String> {
    match streams.open.lock().unwrap().0.get(&id) {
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
    match streams.open.lock().unwrap().0.get(&id) {
        Some(s) => s.resize(cols, rows),
        None => Err(format!("no terminal stream {id}")),
    }
}

#[tauri::command]
async fn terminal_close(
    app: tauri::AppHandle,
    streams: State<'_, Streams>,
    id: u32,
) -> Result<(), String> {
    let (stream, freed) = {
        let mut open = streams.open.lock().unwrap();
        let held = &mut open.1.0;
        // One window holds a terminal at a time: its last stream of it closing leaves nobody showing it.
        let freed = held
            .remove(&id)
            .filter(|h| !held.values().any(|o| o == h))
            .map(|(a, _)| a);
        (open.0.remove(&id), freed)
    };
    if let Some(s) = stream {
        s.close();
    }
    if let Some(address) = freed {
        shown(&app, &address, None);
    }
    Ok(())
}

/// Read-only text of a terminal in any session: the only access to sessions other than `assieme`.
#[tauri::command]
async fn terminal_read(session: String, address: String) -> Result<Value, String> {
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

/// The PATH a login shell gives, for the service and the command line tool.
fn login_path() -> String {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    assieme_service::login_path(&shell, &std::env::var("PATH").unwrap_or_default())
}

/// Why the last install failed, for Show details and Copy diagnostics; cleared by one that works.
static LAST_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// One install or restart at a time: two at once race on launchctl, the copied core and the tmp files. A second
/// one waits, then finds the service up (an install is safe to repeat).
static SERVICE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn install_service(layout: &assieme_service::Layout) -> Result<(), String> {
    let _one = SERVICE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    install_locked(layout)
}

/// Opening Assieme also repairs a service that is down: never from Downloads or a disk image, never twice at once,
/// and only when it is still down once the lock is held.
pub fn repair_service(app: &tauri::AppHandle) {
    if !menubar::may_repair() {
        return;
    }
    let Ok(layout) = layout(app) else { return };
    if assieme_service::misplaced(&layout.resources) || assieme_service::running(&layout) {
        return;
    }
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return;
    }
    {
        let _one = SERVICE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if !assieme_service::running(&layout)
            && let Err(e) = install_locked(&layout)
        {
            eprintln!("assieme: repairing the service failed: {e}");
        }
    }
    INSTALLING.store(false, Ordering::SeqCst);
}

/// `install_service` with `SERVICE_LOCK` already held.
fn install_locked(layout: &assieme_service::Layout) -> Result<(), String> {
    let path = login_path();
    let got = assieme_service::install(layout, &path, "launchctl", |n| std::env::var(n).ok());
    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = got.as_ref().err().cloned();
    assieme_service::stop_older(layout);
    got
}

fn details_of(app: &tauri::AppHandle) -> Result<serde_json::Value, String> {
    let layout = layout(app)?;
    let error = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok(assieme_service::details(
        &layout,
        INSTALLING.load(Ordering::Relaxed),
        error.as_deref(),
        "launchctl",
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
    let path = login_path();
    cli_install::install(&asm, &path, &home, "osascript")
}

#[tauri::command]
async fn cli_remove(app: tauri::AppHandle) -> Result<cli_install::CliStatus, String> {
    let (asm, home) = cli_paths(&app)?;
    cli_install::remove(&asm, &home, "osascript")
}

#[tauri::command]
async fn window_open(
    app: tauri::AppHandle,
    team: Option<String>,
    role: Option<String>,
    view: Option<String>,
) {
    menubar::hide_panel(&app);
    windows::open_window(&app, team.as_deref(), role.as_deref(), view.as_deref());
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

/// macOS's page of apps allowed to run in the background.
#[tauri::command]
async fn login_items_open() -> Result<(), String> {
    std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.LoginItems-Settings.extension")
        .status()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The Mac's standard menu, plus Settings… (⌘,) under About, New Team (⌘N), Stop Team… (⌘.) and Stop All Teams… at the top
/// of File, where Mac apps keep them, and Command Palette… (⌘K) at the top of View. The window's other keys (⌘1–⌘9, ⌘J) stay in the page: as menu keys
/// they would fire while a text field or a terminal has focus.
fn app_menu(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind, PredefinedMenuItem};
    let menu = Menu::default(app)?;
    for (i, item) in menu.items()?.into_iter().enumerate() {
        let MenuItemKind::Submenu(sub) = item else {
            continue;
        };
        if i == 0 {
            // Under About: the update item (it reads "Restart to Update" once one is downloaded) and the change log
            let check = MenuItem::with_id(
                app,
                "check-updates",
                "Check for Updates…",
                true,
                None::<&str>,
            )?;
            sub.insert(&check, 1)?;
            sub.insert(
                &MenuItem::with_id(
                    app,
                    "whats-new",
                    "What’s New in Assieme",
                    true,
                    None::<&str>,
                )?,
                2,
            )?;
            app.manage(updates::Updates::new(check));
            sub.insert(
                &MenuItem::with_id(app, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?,
                4,
            )?;
            sub.insert(&PredefinedMenuItem::separator(app)?, 5)?;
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
            sub.insert(
                &MenuItem::with_id(
                    app,
                    "new-window",
                    "New Window",
                    true,
                    Some("CmdOrCtrl+Shift+N"),
                )?,
                1,
            )?;
            let one =
                MenuItem::with_id(app, "stop-team", "Stop Team…", false, Some("CmdOrCtrl+."))?;
            let all = MenuItem::with_id(app, "stop-all", "Stop All Teams…", false, None::<&str>)?;
            let line = PredefinedMenuItem::separator(app)?;
            sub.insert_items(
                &[&line, &one, &all, &PredefinedMenuItem::separator(app)?],
                2,
            )?;
            app.manage(windows::StopItems(one, all));
        } else if sub.text()? == "Help" {
            sub.append(&MenuItem::with_id(
                app,
                "help-whats-new",
                "What’s New",
                true,
                None::<&str>,
            )?)?;
            sub.append(&MenuItem::with_id(
                app,
                "getting-started",
                "Getting started",
                true,
                None::<&str>,
            )?)?;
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

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Streams::default())
        .manage(menubar::LastHidden::default())
        .manage(windows::Windows::default())
        .setup(|app| {
            app_menu(app.handle())?;
            updates::init(app.handle());
            updates::watch(app.handle());
            windows::restore(app.handle())?;
            if let Ok(layout) = layout(app.handle()) {
                // The app moved or updated: the job or brain.json names another Resources folder.
                if !assieme_service::misplaced(&layout.resources) // First run offers Move to Applications first
                    && assieme_service::needs_install(&layout)
                {
                    INSTALLING.store(true, Ordering::Relaxed);
                    std::thread::spawn(move || {
                        let _ = install_service(&layout);
                        INSTALLING.store(false, Ordering::Relaxed);
                    });
                }
                // Updated in place: the job is right, but the core still running is the old build.
                else {
                    std::thread::spawn(move || {
                        let path = login_path();
                        let _one = SERVICE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                        if let Err(e) = assieme_service::restart_if_outdated(&layout, &path, |n| {
                            std::env::var(n).ok()
                        }) {
                            eprintln!("assieme: restarting the updated service failed: {e}");
                        }
                        assieme_service::stop_older(&layout);
                    });
                }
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
            quit::quit_hook::install(app.handle());
            Ok(menubar::setup(app.handle())?)
        })
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "quit" {
                // ⌘Q while agents run, or when it can't tell: the panel asks first, as Quit Assieme… does
                if quit::live_agents().is_some_and(|a| a.is_empty()) {
                    let app = app.clone();
                    std::thread::spawn(move || {
                        if quit::stop_or_ask(&app) {
                            app.exit(0);
                        }
                    });
                } else {
                    quit::ask_first(app);
                }
                return;
            }
            if event.id().as_ref() == "new-window" {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = windows::window_new(app, None).await {
                        eprintln!("assieme: a new window failed: {e}");
                    }
                });
                return;
            }
            if event.id().as_ref() == "check-updates" {
                updates::menu_pressed(app);
                return;
            }
            let to = match event.id().as_ref() {
                "whats-new" | "help-whats-new" => "assieme-whats-new",
                "getting-started" => "assieme-getting-started",
                "settings" => "assieme-settings",
                "new-team" => "assieme-new-team",
                "palette" => "assieme-palette",
                "stop-team" => "assieme-stop-team",
                "stop-all" => "assieme-stop-all",
                _ => return,
            };
            windows::send_to_team_window(app, to, ());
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
            menubar::page_ready,
            app_icon::app_icon,
            brain_call,
            terminal_open,
            terminal_input,
            terminal_resize,
            terminal_close,
            terminal_go,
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
            windows::stop_menu,
            windows::window_shows,
            windows::window_is_current,
            windows::window_new,
            windows::agent_window,
            windows::agent_drag,
            windows::agent_drop,
            notifications_off,
            notification_settings_open,
            login_items_open,
            cli_status,
            cli_install,
            cli_remove,
            quit::quit_check,
            quit::quit_sheet,
            quit::quit,
            updates::update_state,
            updates::update_check,
            updates::update_restart,
            updates::update_seen,
            updates::update_whats_new,
            updates::release_notes
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                updates::install_at_exit(app);
            }
            menubar::run_event(app, event);
        });
}

#[cfg(test)]
mod tests {
    use super::{ELSEWHERE, Held, timeout_for};
    use std::time::Duration;

    #[test]
    fn another_window_is_told_apart_from_this_one() {
        let mut held = Held::default();
        assert_eq!(held.keep(1, "t3", "main", false, true), Ok(vec![]));
        assert_eq!(held.keep(2, "t3", "main", false, true), Ok(vec![])); // the same window twice: never elsewhere
        assert_eq!(held.elsewhere("t3", "main"), None);
        assert_eq!(held.elsewhere("t3", "agent-1"), Some("main"));
        assert_eq!(held.elsewhere("t4", "agent-1"), None);
        assert_eq!(
            held.keep(3, "t3", "agent-1", false, true),
            Err(ELSEWHERE.to_string())
        );
        assert_eq!(held.0.len(), 2);
    }

    #[test]
    fn taking_a_terminal_names_the_streams_to_close() {
        let mut held = Held::default();
        held.keep(1, "t3", "main", false, true).unwrap();
        held.keep(2, "t3", "main", false, true).unwrap();
        held.keep(3, "t4", "main", false, true).unwrap();
        let mut closed = held.keep(4, "t3", "agent-1", true, true).unwrap();
        closed.sort();
        assert_eq!(closed, [1, 2]);
        assert_eq!(held.elsewhere("t3", "main"), Some("agent-1"));
        assert_eq!(held.elsewhere("t4", "agent-1"), Some("main"));
    }

    #[test]
    fn a_closed_window_frees_its_terminals() {
        let mut held = Held::default();
        held.keep(1, "t3", "agent-1", false, true).unwrap();
        held.keep(2, "t4", "main", false, true).unwrap();
        assert_eq!(held.close_window("agent-1"), [(1, "t3".to_string())]);
        assert_eq!(held.elsewhere("t3", "main"), None);
        assert_eq!(held.elsewhere("t4", "agent-1"), Some("main"));
    }

    #[test]
    fn a_terminal_opened_for_a_closed_window_is_let_go() {
        let mut held = Held::default();
        assert!(held.keep(1, "t3", "agent-1", true, false).is_err());
        assert!(held.0.is_empty());
    }

    #[test]
    fn brain_calls_wait_20s_unless_told() {
        assert_eq!(timeout_for(None), Duration::from_secs(20));
        assert_eq!(timeout_for(Some(180)), Duration::from_secs(180));
    }
}
