//! The menu bar icon, its panel window and Mac notifications. The brain decides everything (`menu.poll`);
//! this file only draws it and carries presses back.
use crate::{bridge, windows};
use mac_usernotifications::{
    Action, AuthorizationStatus, Notification, NotificationSettingStatus,
    get_notification_settings, request_auth,
};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, Rect, RunEvent, Runtime, WebviewWindow, Window,
    WindowEvent,
};

const POLL: Duration = Duration::from_secs(10);
const CLICK_THAT_CLOSED: Duration = Duration::from_millis(300);
const PANEL_WIDTH: f64 = 360.0;
/// The panel's window while it holds a question on its own (the sheet is 440 wide, with room around it for its shadow).
/// Beside the panel, the window is this much wider than the panel.
const SHEET_WINDOW: (f64, f64) = (480.0, 420.0);
/// True while the quit sheet is up: a click away must not hide the question.
static SHEET_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The panel is at most 640 high and scrolls; its window has 48 more, see-through, for the menu above the footer.
const PANEL_MAX_HEIGHT: f64 = 688.0;
const GAP: f64 = 6.0;

/// When the panel last hid itself. Clicking the icon while it's open first takes its focus away, which hides it; that
/// same click must then not open it again.
#[derive(Default)]
pub struct LastHidden(Mutex<Option<Instant>>);

#[derive(Debug, PartialEq)]
enum Press {
    Open,
    /// A scheduled run's notification: Settings › Scheduled runs, not a team.
    Schedules,
    Button(String),
    Mark(bool),
}

/// What a press on a notification means: "tap" is the notification itself, anything else a button's id.
fn press_for(action: &str, event: &Value) -> Option<Press> {
    let open = match event["view"].as_str() {
        Some("schedules") => Press::Schedules,
        _ => Press::Open,
    };
    if action == "tap" {
        return Some(open);
    }
    let buttons = event["buttons"].as_array()?;
    let b = buttons.iter().find(|b| b["id"] == action)?;
    Some(match b["id"].as_str()? {
        "open" => open,
        "mark:useful" => Press::Mark(true),
        "mark:not_useful" => Press::Mark(false),
        id => Press::Button(id.to_string()),
    })
}

/// The red badge for this count, drawn by `icons/badges/render.py`. None: nothing needs you, so the plain icon.
fn badge_for(count: u64) -> Option<Image<'static>> {
    Some(match count {
        0 => return None,
        1 => tauri::include_image!("icons/badges/1.png"),
        2 => tauri::include_image!("icons/badges/2.png"),
        3 => tauri::include_image!("icons/badges/3.png"),
        4 => tauri::include_image!("icons/badges/4.png"),
        5 => tauri::include_image!("icons/badges/5.png"),
        6 => tauri::include_image!("icons/badges/6.png"),
        7 => tauri::include_image!("icons/badges/7.png"),
        8 => tauri::include_image!("icons/badges/8.png"),
        9 => tauri::include_image!("icons/badges/9.png"),
        _ => tauri::include_image!("icons/badges/more.png"),
    })
}

/// A badge stays red in any menu bar; the plain icon is a template, which macOS tints to suit the bar.
fn show_count<R: Runtime>(app: &AppHandle<R>, count: u64) {
    let Some(tray) = app.tray_by_id("assieme") else {
        return;
    };
    let badge = badge_for(count);
    let template = badge.is_none();
    let _ = tray.set_icon(Some(
        badge.unwrap_or(tauri::include_image!("icons/tray.png")),
    ));
    let _ = tray.set_icon_as_template(template);
    // The image has no words for VoiceOver.
    let _ = tray.set_tooltip(Some(match count {
        0 => "Assieme".to_string(),
        1 => "Assieme: 1 needs you".to_string(),
        n => format!("Assieme: {n} need you"),
    }));
}

fn on_press<R: Runtime>(app: &AppHandle<R>, action: &str, event: &Value) {
    let (team, role, view) = (
        event["team"].as_str(),
        event["role"].as_str(),
        event["view"].as_str(),
    );
    match press_for(action, event) {
        Some(Press::Open) => {
            windows::open_window(app, team, role, view);
        }
        Some(Press::Schedules) => {
            windows::send_to_team_window(app, "assieme-settings", "schedules");
        }
        Some(Press::Button(button)) => {
            let reply = bridge::call_at(
                &bridge::brain_socket(),
                "pane.act",
                json!({"team": team, "role": role, "fix": event["fix"], "button": button}),
            );
            // The question changed, or the press failed: show it rather than leave them believing it was answered.
            if !reply.is_ok_and(|r| r["ok"] == true) {
                windows::open_window(app, team, role, view);
            }
        }
        // An answer to a judgment notification: kept by the brain, and no window opens.
        Some(Press::Mark(useful)) => {
            let reply = bridge::call_at(
                &bridge::brain_socket(),
                "menu.mark",
                json!({"key": event["key"], "kind": event["kind"], "useful": useful}),
            );
            if !reply.is_ok_and(|r| r["ok"] == true) {
                eprintln!("A usefulness mark could not be saved.");
            }
        }
        None => {}
    }
}

/// A small task per notification, waiting for what's done with it, so ones nobody answers cost no thread. It ends once
/// it's pressed or dismissed.
fn show<R: Runtime>(app: &AppHandle<R>, event: &Value) {
    let (app, event) = (app.clone(), event.clone());
    tauri::async_runtime::spawn(async move {
        let mut n = Notification::new()
            .title(event["title"].as_str().unwrap_or("Assieme"))
            .message(event["body"].as_str().unwrap_or_default());
        for b in event["buttons"].as_array().into_iter().flatten() {
            n = n.action(Action::button(
                b["id"].as_str().unwrap_or_default(),
                b["label"].as_str().unwrap_or_default(),
            ));
        }
        let response = async { n.send().await?.response().await }.await;
        match response {
            Ok(r) if r.is_dismiss_action() || r.is_timed_out() => {}
            Ok(r) => {
                let action = if r.is_default_action() {
                    "tap".to_string()
                } else {
                    r.action_identifier.clone()
                };
                // A press calls the brain over its socket: that must not hold up the other notifications' tasks.
                let _ =
                    tauri::async_runtime::spawn_blocking(move || on_press(&app, &action, &event))
                        .await;
            }
            Err(e) => eprintln!("notification not shown: {e}"), // for example, notifications are off: the panel says so
        }
    });
}

fn poll_forever<R: Runtime>(app: AppHandle<R>) {
    // macOS's question is asked at the first Open my team or Start (`notifications_ask`): until then banners aren't sent.
    let mut shown = 0;
    loop {
        // A brain that isn't running shows no count; First run deals with that.
        let reply =
            bridge::call_at(&bridge::brain_socket(), "menu.poll", json!({})).unwrap_or(Value::Null);
        let count = reply["count"].as_u64().unwrap_or(0);
        if count != shown {
            show_count(&app, count);
            shown = count;
        }
        // Kept fresh while hidden: a panel call takes a moment, and opening must not paint old news first.
        let _ = app.emit_to("menu", "menu-state", &reply["panel"]);
        for event in reply["events"].as_array().into_iter().flatten() {
            show(&app, event);
        }
        std::thread::sleep(POLL);
    }
}

/// Centred under the icon, kept on the icon's screen.
fn place<R: Runtime>(w: &WebviewWindow<R>, rect: &Rect) -> tauri::Result<()> {
    let scale = w.scale_factor()?;
    let (at, size) = (
        rect.position.to_physical::<f64>(scale),
        rect.size.to_physical::<f64>(scale),
    );
    // After a question the window is wider than the panel, and `outer_size` can still say so just after: set the panel's
    // width and centre with that.
    let height = w.outer_size()?.height as f64 / scale;
    w.set_size(tauri::LogicalSize::new(PANEL_WIDTH, height))?;
    let width = PANEL_WIDTH * scale;
    let mut x = at.x + size.width / 2.0 - width / 2.0;
    if let Some(m) = w.monitor_from_point(at.x, at.y)? {
        let right = m.position().x as f64 + m.size().width as f64;
        x = x
            .min(right - width - GAP * scale)
            .max(m.position().x as f64);
    }
    w.set_position(PhysicalPosition::new(x, at.y + size.height + GAP * scale))
}

fn toggle<R: Runtime>(app: &AppHandle<R>, rect: &Rect) {
    let Some(w) = app.get_webview_window("menu") else {
        return;
    };
    if w.is_visible().unwrap_or(false) {
        SHEET_OPEN.store(false, std::sync::atomic::Ordering::SeqCst); // the page drops its sheet on the next menu-opened
        let _ = w.hide();
        return;
    }
    let closed_it = app
        .state::<LastHidden>()
        .0
        .lock()
        .unwrap()
        .is_some_and(|t| t.elapsed() < CLICK_THAT_CLOSED);
    if closed_it {
        return;
    }
    let _ = place(&w, rect);
    let _ = w.show();
    let _ = w.set_focus();
    let _ = w.emit("menu-opened", ());
}

pub fn setup<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    TrayIconBuilder::with_id("assieme")
        .icon(tauri::include_image!("icons/tray.png"))
        .icon_as_template(true)
        .tooltip("Assieme")
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                toggle(tray.app_handle(), &rect);
            }
        })
        .build(app)?;
    let handle = app.clone();
    std::thread::spawn(move || poll_forever(handle));
    Ok(())
}

/// Clicking away closes the panel; every other window is `windows.rs`'s.
pub fn window_event<R: Runtime>(w: &Window<R>, event: &WindowEvent) {
    match (w.label(), event) {
        ("menu", WindowEvent::Focused(false))
            if !SHEET_OPEN.load(std::sync::atomic::Ordering::SeqCst) =>
        {
            *w.state::<LastHidden>().0.lock().unwrap() = Some(Instant::now());
            let _ = w.hide();
        }
        ("menu", _) => {}
        _ => windows::window_event(w, event),
    }
}

/// The Dock icon brings the hidden window back.
/// A session's request to the app, as the brain keeps it (`app.open`, `app.quit`).
#[derive(Debug, PartialEq, Clone)]
pub enum Request {
    Open {
        team: Option<String>,
        role: Option<String>,
        view: Option<String>,
    },
    Settings,
    NewTeam,
    Quit,
}

pub fn requested(request: &Value) -> Option<Request> {
    let text = |k: &str| request[k].as_str().map(String::from);
    match (request["kind"].as_str()?, request["view"].as_str()) {
        ("quit", _) => Some(Request::Quit),
        ("open", Some("settings")) => Some(Request::Settings),
        ("open", Some("new_team")) => Some(Request::NewTeam),
        ("open", None | Some("terminals" | "review")) => Some(Request::Open {
            team: text("team"),
            role: text("role"),
            view: text("view"),
        }),
        _ => None,
    }
}

/// The windows whose page listens for `assieme-open` and the menu commands: before it, an event would be lost.
static READY: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// A request taken from the brain, waiting for the page of the window it goes to.
static PENDING: Mutex<Option<(Request, Instant)>> = Mutex::new(None);
const PENDING_FOR: Duration = Duration::from_secs(60);

/// The window a request goes to; None for a quit, which needs no page.
fn request_window(app: &tauri::AppHandle, r: &Request) -> Option<String> {
    match r {
        Request::Open { team, role, view } => {
            windows::target_label(app, team.as_deref(), role.as_deref(), view.as_deref())
        }
        Request::Settings | Request::NewTeam => windows::target_label(app, None, None, None),
        Request::Quit => None,
    }
}

fn carry_out(app: &tauri::AppHandle, r: Request) {
    match r {
        Request::Open { team, role, view } => {
            windows::open_window(app, team.as_deref(), role.as_deref(), view.as_deref());
        }
        Request::Settings => windows::send_to_team_window(app, "assieme-settings", ()),
        Request::NewTeam => windows::send_to_team_window(app, "assieme-new-team", ()),
        // as "Stop agents and quit": the service and its agents stop, programs they left running too
        Request::Quit => {
            if quitting(|| crate::quit::stop_service(app)) {
                app.exit(0);
            }
        }
    }
}

/// Set while a session's quit stops the service, and from then on: the app is exiting, so nothing installs it again.
static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Runs `stop` for a session's quit; whether the app may exit. When it fails the app stays open.
fn quitting(stop: impl FnOnce() -> Result<(), String>) -> bool {
    QUITTING.store(true, std::sync::atomic::Ordering::SeqCst);
    let stopped = stop();
    if let Err(e) = &stopped {
        eprintln!("assieme: stopping the service at a session's quit failed: {e}");
        QUITTING.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    stopped.is_ok()
}

/// Whether `repair_service` may run: never while a session's quit is under way.
pub fn may_repair() -> bool {
    !QUITTING.load(std::sync::atomic::Ordering::SeqCst)
}

/// Takes a session's request (or the one waiting for its page) and carries it out once its window's page listens.
/// True when there was one.
fn take_request(app: &tauri::AppHandle) -> bool {
    let waiting = PENDING
        .lock()
        .unwrap()
        .take()
        .filter(|(_, at)| at.elapsed() < PENDING_FOR);
    let request = match waiting {
        Some((r, _)) => r,
        None => {
            let got = bridge::call_at_with(
                &bridge::brain_socket(),
                "app.take",
                json!({}),
                Duration::from_secs(1),
            );
            match got.ok().as_ref().and_then(requested) {
                Some(r) => r,
                None => return false,
            }
        }
    };
    let ready = |label: &String| READY.lock().unwrap().contains(label);
    match request_window(app, &request) {
        Some(label) if !ready(&label) => *PENDING.lock().unwrap() = Some((request, Instant::now())),
        _ => carry_out(app, request),
    }
    true
}

/// macOS tells the running app it was opened again: a Dock click, or `open -g` from a session with a request.
fn reopened(app: &tauri::AppHandle, has_visible_windows: bool) {
    let any_page = !READY.lock().unwrap().is_empty();
    if !(any_page && take_request(app)) && !has_visible_windows {
        windows::open_window(app, None, None, None);
    }
    crate::repair_service(app);
}

/// A window's page listens now: a request waiting for it, or one a session left while the app was starting, is
/// carried out.
#[tauri::command]
pub fn page_ready(app: tauri::AppHandle, window: WebviewWindow) {
    let label = window.label().to_string();
    {
        let mut ready = READY.lock().unwrap();
        if !ready.contains(&label) {
            ready.push(label);
        }
    }
    std::thread::spawn(move || {
        take_request(&app);
    });
}

pub fn run_event(app: &tauri::AppHandle, event: RunEvent) {
    match event {
        RunEvent::Reopen {
            has_visible_windows,
            ..
        } => {
            let app = app.clone();
            std::thread::spawn(move || reopened(&app, has_visible_windows));
        }
        // Every quit ends here; quitting from the Dock never sends `ExitRequested`.
        RunEvent::Exit => windows::save(app),
        _ => {}
    }
}

/// The window's height for the one asked for, on a screen with `screen` to spare below the menu bar: never past it, so
/// the footer stays in reach.
fn fitted(height: f64, screen: f64) -> f64 {
    height.clamp(60.0, PANEL_MAX_HEIGHT).min(screen)
}

/// The panel asks to fit what it's showing, up to a limit past which it scrolls.
pub fn fit_panel<R: Runtime>(app: &AppHandle<R>, height: f64) -> Result<(), String> {
    let w = app.get_webview_window("menu").ok_or("no panel")?;
    let screen = w.current_monitor().ok().flatten().map_or(f64::MAX, |m| {
        m.work_area().size.height as f64 / m.scale_factor() - GAP
    });
    w.set_size(tauri::LogicalSize::new(PANEL_WIDTH, fitted(height, screen)))
        .map_err(|e| e.to_string())
}

/// Where a question beside the panel puts the window: `x` moved left by the question's width, never past the screen's
/// `left` edge, and high enough for the sheet.
fn beside(x: f64, height: f64, left: f64) -> (f64, f64) {
    ((x - SHEET_WINDOW.0).max(left), height.max(SHEET_WINDOW.1))
}

/// A question is drawn inside the panel's window. From the panel, the window widens to the left, so the panel stays where
/// it is with the question beside it; from outside, it is the sheet's size, centred on its screen. Either way it is kept
/// from closing when focus moves; closed hides the panel, which the next click on the icon fits again.
pub fn quit_sheet<R: Runtime>(
    app: &AppHandle<R>,
    open: bool,
    from_panel: bool,
) -> Result<(), String> {
    let w = app.get_webview_window("menu").ok_or("no panel")?;
    if !open {
        hide_panel(app);
        return Ok(());
    }
    let text = |e: tauri::Error| e.to_string();
    let to = if from_panel {
        let scale = w.scale_factor().map_err(text)?;
        let at = w.outer_position().map_err(text)?.to_logical::<f64>(scale);
        let height = w.outer_size().map_err(text)?.height as f64 / scale;
        let left = w
            .current_monitor()
            .map_err(text)?
            .map_or(f64::MIN, |m| m.position().x as f64 / m.scale_factor());
        let (x, height) = beside(at.x, height, left);
        w.set_size(tauri::LogicalSize::new(
            SHEET_WINDOW.0 + PANEL_WIDTH,
            height,
        ))
        .map_err(text)?;
        Some(tauri::LogicalPosition::new(x, at.y))
    } else {
        w.set_size(tauri::LogicalSize::new(SHEET_WINDOW.0, SHEET_WINDOW.1))
            .map_err(text)?;
        None
    };
    // only once it has resized: a failed open must not leave the panel unable to close
    SHEET_OPEN.store(true, std::sync::atomic::Ordering::SeqCst);
    match to {
        Some(to) => w.set_position(to),
        None => w.center(),
    }
    .map_err(text)?;
    w.set_focus().map_err(text)
}

/// Ask macOS for notifications (it shows its question once; later calls return at once). True if banners can show.
pub async fn notifications_ask() -> bool {
    let _ = request_auth().await;
    !notifications_off().await
}

/// Whether banners can't reach the person. A failed read counts as on: no false alarm.
pub async fn notifications_off() -> bool {
    get_notification_settings()
        .await
        .is_ok_and(|s| off_for(s.authorization_status, s.alert_enabled))
}

fn off_for(status: AuthorizationStatus, alerts: NotificationSettingStatus) -> bool {
    !matches!(
        status,
        AuthorizationStatus::Authorized
            | AuthorizationStatus::Provisional
            | AuthorizationStatus::Ephemeral
    ) || matches!(alerts, NotificationSettingStatus::Disabled)
}

pub fn hide_panel<R: Runtime>(app: &AppHandle<R>) {
    SHEET_OPEN.store(false, std::sync::atomic::Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("menu") {
        let _ = w.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panels_window_stays_on_the_screen() {
        assert_eq!(fitted(900.0, 2000.0), PANEL_MAX_HEIGHT);
        assert_eq!(fitted(900.0, 600.0), 600.0);
        assert_eq!(fitted(10.0, 2000.0), 60.0);
    }

    #[test]
    fn a_question_opens_beside_the_panel() {
        assert_eq!(beside(900.0, 300.0, 0.0), (420.0, 420.0));
        assert_eq!(beside(200.0, 600.0, 0.0), (0.0, 600.0)); // never past the screen's left edge
    }

    #[test]
    fn a_quit_ends_repairs() {
        assert!(may_repair());
        let failed = quitting(|| {
            assert!(!may_repair(), "while it stops");
            Err("launchctl: no answer".into())
        });
        assert!(
            !failed && may_repair(),
            "the app stays open, and looks after its service"
        );
        assert!(quitting(|| Ok(())));
        assert!(
            !may_repair(),
            "a session's quit stops the service: nothing may install it again"
        );
    }

    #[test]
    fn a_sessions_request_is_read() {
        let open = json!({"kind": "open", "team": "t", "role": "b", "view": "review"});
        assert_eq!(
            requested(&open),
            Some(Request::Open {
                team: Some("t".into()),
                role: Some("b".into()),
                view: Some("review".into())
            })
        );
        let bare = json!({"kind": "open", "team": null, "role": null, "view": null});
        assert_eq!(
            requested(&bare),
            Some(Request::Open {
                team: None,
                role: None,
                view: None
            })
        );
        assert_eq!(
            requested(&json!({"kind": "open", "view": "settings"})),
            Some(Request::Settings)
        );
        assert_eq!(
            requested(&json!({"kind": "open", "view": "new_team"})),
            Some(Request::NewTeam)
        );
        assert_eq!(
            requested(&json!({"kind": "quit", "stops": ["t/b"]})),
            Some(Request::Quit)
        );
        for unknown in [
            Value::Null,
            json!({"kind": "dance"}),
            json!({"kind": "open", "view": "garden"}),
            json!("open"),
        ] {
            assert_eq!(requested(&unknown), None, "{unknown}");
        }
    }

    fn event() -> Value {
        json!({"buttons": [{"id": "open", "label": "Open"}, {"id": "b1", "label": "Behind a flag"}]})
    }

    #[test]
    fn a_click_on_the_notification_opens() {
        assert_eq!(press_for("tap", &event()), Some(Press::Open));
    }

    #[test]
    fn a_scheduled_runs_notification_opens_its_settings() {
        let ev = json!({"view": "schedules", "buttons": [{"id": "open", "label": "Open"}]});
        assert_eq!(press_for("tap", &ev), Some(Press::Schedules));
        assert_eq!(press_for("open", &ev), Some(Press::Schedules));
    }

    #[test]
    fn buttons_are_told_apart_by_id() {
        assert_eq!(press_for("open", &event()), Some(Press::Open));
        assert_eq!(press_for("b1", &event()), Some(Press::Button("b1".into())));
    }

    #[test]
    fn mark_buttons_map_to_a_mark_press() {
        let ev = json!({"buttons": [{"id": "mark:useful"}, {"id": "mark:not_useful"}]});
        assert_eq!(press_for("mark:useful", &ev), Some(Press::Mark(true)));
        assert_eq!(press_for("mark:not_useful", &ev), Some(Press::Mark(false)));
    }

    #[test]
    fn an_unknown_press_does_nothing() {
        assert_eq!(press_for("b2", &event()), None);
        assert_eq!(press_for("b2", &json!({})), None);
    }

    #[test]
    fn the_icon_has_a_badge_only_when_something_needs_you() {
        assert!(badge_for(0).is_none());
        // One digit is a round badge; past 9 they all share the wider "9+".
        assert_eq!(badge_for(1).unwrap().width(), 72);
        assert_eq!(badge_for(9).unwrap().width(), 72);
        assert_eq!(badge_for(10).unwrap().width(), 104);
        assert_eq!(badge_for(250).unwrap().width(), 104);
        assert_eq!(badge_for(1).unwrap().height(), 72);
        assert_ne!(badge_for(1).unwrap().rgba(), badge_for(2).unwrap().rgba());
    }

    #[test]
    fn notifications_count_as_off_unless_clearly_on() {
        use AuthorizationStatus::*;
        use NotificationSettingStatus::*;
        assert!(!off_for(Authorized, Enabled));
        assert!(!off_for(Provisional, NotSupported));
        assert!(off_for(Denied, Disabled));
        assert!(off_for(NotDetermined, NotSupported));
        assert!(off_for(Authorized, Disabled));
    }
}
