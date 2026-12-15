//! The open windows: what each shows, where it is and which was used last. Every place that used to say `"main"`
//! asks here. Never call a Tauri window, screen or menu while holding the `Windows` lock, not even to read a position:
//! from another thread such a call waits for the main thread, which may be waiting for the lock. Copy labels out first.
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tauri::menu::MenuItem;
use tauri::{
    AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window,
    WindowEvent,
};

/// What a window shows. A role: one agent's own window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shows {
    pub team: Option<String>,
    pub role: Option<String>,
}

/// Where a window is, in points, not pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub struct Entry {
    pub label: String,
    pub shows: Shows,
    pub place: Place,
    /// The File menu's Stop Team… and Stop All Teams…, as this window's page last said.
    pub stop: (bool, bool),
}

/// The open windows, the one used last at the end.
#[derive(Default)]
pub struct Windows(pub Mutex<Vec<Entry>>);

fn is_agent(e: &Entry) -> bool {
    e.shows.role.is_some()
}

/// The team window used last: menu commands, "Open Assieme" and notifications with no better window go there.
fn team_window(all: &[Entry]) -> Option<&Entry> {
    all.iter().rev().find(|e| !is_agent(e))
}

/// Where a notification or the menu bar opens: the agent's own window (unless for its review, which an agent's window
/// lacks), then a window showing its team, then the team window used last.
fn target<'a>(
    all: &'a [Entry],
    team: Option<&str>,
    role: Option<&str>,
    view: Option<&str>,
) -> Option<&'a Entry> {
    let showing = |e: &&Entry, r: Option<&str>| {
        e.shows.team.as_deref() == team && e.shows.role.as_deref() == r
    };
    let own = (role.is_some() && view != Some("review"))
        .then(|| all.iter().find(|e| showing(e, role)))
        .flatten();
    own.or_else(|| team.and_then(|_| all.iter().rev().find(|e| showing(e, None))))
        .or_else(|| team_window(all))
}

/// False: that agent already has a window. A window opened without focus is not the one used last, so it goes first.
fn add(all: &mut Vec<Entry>, entry: Entry, focused: bool) -> bool {
    if is_agent(&entry) && all.iter().any(|e| e.shows == entry.shows) {
        return false;
    }
    if focused {
        all.push(entry);
    } else {
        all.insert(0, entry);
    }
    true
}

/// Decides and removes in one step, so two windows closed together can't both count the other. False: it is the last
/// team window, which hides instead, so the menus always have a team window to act on.
fn close(all: &mut Vec<Entry>, label: &str) -> bool {
    let Some(i) = all.iter().position(|e| e.label == label) else {
        return true;
    };
    if !is_agent(&all[i]) && all.iter().filter(|e| !is_agent(e)).count() == 1 {
        return false;
    }
    all.remove(i);
    true
}

/// The page's address: what the window shows, read by `start.ts`.
fn page(shows: &Shows) -> String {
    let pairs = shows
        .team
        .iter()
        .map(|t| ("team", t.as_str()))
        .chain(shows.role.iter().map(|r| ("agent", r.as_str())));
    let url =
        tauri::Url::parse_with_params("tauri://localhost/index.html", pairs).expect("a fixed base");
    match url.query() {
        Some(q) if !q.is_empty() => format!("index.html?{q}"),
        _ => "index.html".into(),
    }
}

fn title(shows: &Shows) -> String {
    match (&shows.team, &shows.role) {
        (Some(t), Some(r)) => format!("{r}, {t}"),
        (Some(t), None) => t.clone(),
        _ => "Assieme".into(),
    }
}

/// A label is never used twice: `main` once, then `team-<n>` and `agent-<n>`.
static NEXT: AtomicU32 = AtomicU32::new(1);
static MAIN_MADE: AtomicBool = AtomicBool::new(false);
/// ⌘Q with agents running hid every window; opening Assieme shows them all again.
static IN_BACKGROUND: AtomicBool = AtomicBool::new(false);
/// `--color-ground`: the window's colour before its page paints.
const GROUND: tauri::window::Color = tauri::window::Color(0x17, 0x13, 0x0F, 255);

/// Builds a window from `main`'s config. With `at` it is built there and never moved after it shows.
pub fn create<R: Runtime>(
    app: &AppHandle<R>,
    shows: Shows,
    at: Option<&Place>,
    focused: bool,
) -> tauri::Result<WebviewWindow<R>> {
    let agent = shows.role.is_some();
    let label = if !agent && !MAIN_MADE.swap(true, Ordering::SeqCst) {
        "main".to_string()
    } else {
        let kind = if agent { "agent" } else { "team" };
        format!("{kind}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
    };
    let mut cfg = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .ok_or(tauri::Error::WindowNotFound)?;
    cfg.label = label.clone();
    cfg.url = WebviewUrl::App(page(&shows).into());
    cfg.visible = label != "main"; // `main` shows once its page has loaded (lib.rs), so it never paints the wrong theme
    cfg.focus = focused;
    cfg.title = title(&shows);
    if agent {
        (cfg.width, cfg.height) = (760.0, 800.0);
        (cfg.min_width, cfg.min_height) = (Some(480.0), Some(400.0));
    }
    if let Some(p) = at {
        (cfg.x, cfg.y, cfg.width, cfg.height) = (Some(p.x), Some(p.y), p.width, p.height);
        cfg.center = false;
    }
    let place = at.cloned().unwrap_or(Place {
        x: cfg.x.unwrap_or(0.0),
        y: cfg.y.unwrap_or(0.0),
        width: cfg.width,
        height: cfg.height,
    }); // `Moved` and `Resized` keep it up to date
    let entry = Entry {
        label: label.clone(),
        shows,
        place,
        stop: (false, false),
    };
    if !add(
        &mut app.state::<Windows>().inner().0.lock().unwrap(),
        entry,
        focused,
    ) {
        return Err(tauri::Error::WindowLabelAlreadyExists(label));
    }
    let built = WebviewWindowBuilder::from_config(app, &cfg)
        .and_then(|b| b.background_color(GROUND).build());
    if built.is_err() {
        app.state::<Windows>()
            .inner()
            .0
            .lock()
            .unwrap()
            .retain(|e| e.label != label);
    }
    built
}

fn labels<R: Runtime>(app: &AppHandle<R>) -> Vec<String> {
    app.state::<Windows>()
        .inner()
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.label.clone())
        .collect()
}

/// Brings forward the window for this team or agent (see `target`) and returns its label. It is sent `assieme-open`
/// unless it is the agent's own window, which already shows the agent.
pub fn open_window<R: Runtime>(
    app: &AppHandle<R>,
    team: Option<&str>,
    role: Option<&str>,
    view: Option<&str>,
) -> Option<String> {
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular); // the Dock icon is back with the window
    let (label, own) = {
        let all = app.state::<Windows>().inner().0.lock().unwrap();
        let t = target(&all, team, role, view);
        (t.map(|e| e.label.clone()), t.is_some_and(is_agent))
    };
    if IN_BACKGROUND.swap(false, Ordering::SeqCst) {
        for l in labels(app) {
            if let Some(w) = app.get_webview_window(&l) {
                let _ = w.show(); // in order, so the one used last comes up last
            }
        }
    }
    let label = label?;
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    if team.is_some() && !own {
        let _ = app.emit_to(
            label.as_str(),
            "assieme-open",
            json!({"team": team, "role": role, "view": view}),
        );
    }
    Some(label)
}

/// ⌘Q while agents run: every window hides, the one used last at the end, so hiding moves no focus and the order stays.
pub fn to_background<R: Runtime>(app: &AppHandle<R>) {
    IN_BACKGROUND.store(true, Ordering::SeqCst);
    for l in labels(app) {
        if let Some(w) = app.get_webview_window(&l) {
            let _ = w.hide();
        }
    }
}

/// File's Stop Team… and Stop All Teams….
pub struct StopItems<R: Runtime>(pub MenuItem<R>, pub MenuItem<R>);

/// The File items follow the team window used last; Stop Team… is off while an agent's window is in front, since the
/// team it would stop could be another one.
fn stop_state(all: &[Entry]) -> (bool, bool) {
    let (team, every) = team_window(all).map(|e| e.stop).unwrap_or_default();
    (team && !all.last().is_some_and(is_agent), every)
}

pub fn refresh_stop<R: Runtime>(app: &AppHandle<R>) {
    let (team, every) = stop_state(&app.state::<Windows>().inner().0.lock().unwrap());
    if let Some(items) = app.try_state::<StopItems<R>>() {
        let _ = items.0.set_enabled(team);
        let _ = items.1.set_enabled(every);
    }
}

/// The page says when its two File items can be chosen.
#[tauri::command]
pub fn stop_menu(app: AppHandle, window: WebviewWindow, team: bool, all: bool) {
    let label = window.label().to_string();
    if let Some(e) = app
        .state::<Windows>()
        .inner()
        .0
        .lock()
        .unwrap()
        .iter_mut()
        .find(|e| e.label == label)
    {
        e.stop = (team, all);
    }
    refresh_stop(&app);
}

/// The calling window now shows this team.
#[tauri::command]
pub fn window_shows(app: AppHandle, window: WebviewWindow, team: Option<String>) {
    let label = window.label().to_string();
    if let Some(e) = app
        .state::<Windows>()
        .inner()
        .0
        .lock()
        .unwrap()
        .iter_mut()
        .find(|e| e.label == label)
    {
        e.shows.team = team.clone();
    }
    let _ = window.set_title(&title(&Shows { team, role: None }));
}

/// Whether the calling window is the team window used last: an assistant's draft opens there only.
#[tauri::command]
pub fn window_is_current(app: AppHandle, window: WebviewWindow) -> bool {
    let all = app.state::<Windows>().inner().0.lock().unwrap();
    team_window(&all).is_some_and(|e| e.label == window.label())
}

/// Another team window, on this team or (with none) the one Assieme would pick at launch. If the only team window is
/// hidden, that one shows instead.
#[tauri::command]
pub async fn window_new(app: AppHandle, team: Option<String>) -> Result<(), String> {
    let only = {
        let all = app.state::<Windows>().inner().0.lock().unwrap();
        let mut teams = all.iter().filter(|e| !is_agent(e));
        match (teams.next(), teams.next()) {
            (Some(e), None) => Some(e.label.clone()),
            _ => None,
        }
    };
    let hidden = only
        .and_then(|l| app.get_webview_window(&l))
        .is_some_and(|w| !w.is_visible().unwrap_or(true));
    if hidden {
        open_window(&app, team.as_deref(), None, None);
        return Ok(());
    }
    create(&app, Shows { team, role: None }, None, true)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Brings forward the agent's own window, or makes it.
#[tauri::command]
pub async fn agent_window(app: AppHandle, team: String, role: String) -> Result<(), String> {
    let shows = Shows {
        team: Some(team),
        role: Some(role),
    };
    let open = {
        let all = app.state::<Windows>().inner().0.lock().unwrap();
        all.iter()
            .find(|e| e.shows == shows)
            .map(|e| e.label.clone())
    };
    if let Some(w) = open.and_then(|l| app.get_webview_window(&l)) {
        let _ = w.show();
        let _ = w.unminimize();
        return w.set_focus().map_err(|e| e.to_string());
    }
    create(&app, shows, None, true)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Closing, focus, moving and resizing of every window but the menu bar's panel.
pub fn window_event<R: Runtime>(w: &Window<R>, event: &WindowEvent) {
    let label = w.label().to_string();
    let windows = w.state::<Windows>();
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            if !close(&mut windows.0.lock().unwrap(), &label) {
                api.prevent_close();
                let _ = w.hide();
            }
        }
        WindowEvent::Focused(true) => {
            {
                let mut all = windows.0.lock().unwrap();
                if let Some(i) = all.iter().position(|e| e.label == label) {
                    let e = all.remove(i);
                    all.push(e);
                }
            }
            refresh_stop(w.app_handle());
        }
        WindowEvent::Moved(at) => {
            let Ok(scale) = w.scale_factor() else { return };
            if let Some(e) = windows
                .0
                .lock()
                .unwrap()
                .iter_mut()
                .find(|e| e.label == label)
            {
                (e.place.x, e.place.y) = (at.x as f64 / scale, at.y as f64 / scale);
            }
        }
        WindowEvent::Resized(size) => {
            let Ok(scale) = w.scale_factor() else { return };
            if let Some(e) = windows
                .0
                .lock()
                .unwrap()
                .iter_mut()
                .find(|e| e.label == label)
            {
                (e.place.width, e.place.height) =
                    (size.width as f64 / scale, size.height as f64 / scale);
            }
        }
        WindowEvent::Destroyed => {
            windows
                .inner()
                .0
                .lock()
                .unwrap()
                .retain(|e| e.label != label);
            crate::window_closed(w.app_handle(), &label);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(label: &str, team: &str, role: Option<&str>) -> Entry {
        Entry {
            label: label.into(),
            shows: Shows {
                team: Some(team.into()),
                role: role.map(String::from),
            },
            place: Place {
                x: 0.0,
                y: 0.0,
                width: 1280.0,
                height: 800.0,
            },
            stop: (false, false),
        }
    }

    fn label(e: Option<&Entry>) -> Option<&str> {
        e.map(|e| e.label.as_str())
    }

    #[test]
    fn a_notification_goes_to_the_agents_own_window() {
        let all = [
            entry("main", "A", None),
            entry("agent-1", "A", Some("planner")),
        ];
        assert_eq!(
            label(target(&all, Some("A"), Some("planner"), None)),
            Some("agent-1")
        );
        assert_eq!(
            label(target(&all, Some("A"), Some("planner"), Some("review"))),
            Some("main")
        );
    }

    #[test]
    fn then_to_a_window_showing_its_team() {
        let all = [entry("main", "A", None), entry("team-1", "B", None)];
        assert_eq!(
            label(target(&all, Some("A"), Some("builder"), None)),
            Some("main")
        );
    }

    #[test]
    fn then_to_the_team_window_used_last() {
        let all = [entry("main", "A", None), entry("team-1", "B", None)];
        assert_eq!(
            label(target(&all, Some("C"), Some("x"), None)),
            Some("team-1")
        );
        assert_eq!(label(target(&all, None, None, None)), Some("team-1"));
        // an agent's window used last is never chosen for another agent
        let all = [
            entry("main", "A", None),
            entry("agent-2", "A", Some("planner")),
        ];
        assert_eq!(
            label(target(&all, Some("A"), Some("builder"), None)),
            Some("main")
        );
        assert_eq!(label(team_window(&all)), Some("main"));
    }

    #[test]
    fn the_last_team_window_hides() {
        let mut all = vec![
            entry("main", "A", None),
            entry("agent-1", "A", Some("planner")),
        ];
        assert!(!close(&mut all, "main"));
        assert!(close(&mut all, "agent-1"));
        assert_eq!(all.len(), 1);
        let mut all = vec![entry("main", "A", None), entry("team-1", "B", None)];
        assert!(close(&mut all, "main"));
        assert!(!close(&mut all, "team-1"));
        assert_eq!(label(all.first()), Some("team-1"));
    }

    #[test]
    fn a_window_opened_without_focus_is_not_the_one_used_last() {
        let mut all = vec![entry("main", "A", None)];
        assert!(add(&mut all, entry("team-1", "B", None), false));
        assert_eq!(label(team_window(&all)), Some("main"));
        assert!(add(&mut all, entry("team-2", "C", None), true));
        assert_eq!(label(team_window(&all)), Some("team-2"));
    }

    #[test]
    fn an_agent_gets_one_window() {
        let mut all = vec![
            entry("main", "A", None),
            entry("agent-1", "A", Some("planner")),
        ];
        assert!(!add(&mut all, entry("agent-2", "A", Some("planner")), true));
        assert_eq!(all.len(), 2);
        assert!(add(&mut all, entry("agent-3", "B", Some("planner")), true));
    }

    #[test]
    fn names_survive_the_address() {
        let shows = Shows {
            team: Some("a&b c".into()),
            role: Some("x#1".into()),
        };
        let url = tauri::Url::parse(&format!("tauri://localhost/{}", page(&shows))).unwrap();
        let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        assert_eq!(
            pairs,
            [
                ("team".into(), "a&b c".into()),
                ("agent".into(), "x#1".into())
            ]
        );
        assert_eq!(page(&Shows::default()), "index.html");
    }
}
