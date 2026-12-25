//! The one update state (Paper "Updates", 20 Dec). Assieme checks once an hour and downloads a newer signed release by
//! itself, with no dialog. The downloaded `Update` is kept here and installed at quit, or at "Restart to update". The
//! pages read the state (`update_state`) and follow `assieme-update`; the Assieme menu item follows it too.
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_updater::{Update, UpdaterExt};

const CHECK: &str = "Check for Updates…";
const RESTART: &str = "Restart to Update";
const CHECKING: &str = "Checking for Updates…";
const LATEST: &str = "Assieme is up to date";
const OFFLINE: &str = "Couldn’t reach GitHub";
/// How long the menu item keeps its answer to a check by hand.
const ANSWER_FOR: Duration = Duration::from_secs(5);
const RELEASES: &str = "https://api.github.com/repos/MoatCast/assieme/releases?per_page=30";

#[derive(Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    /// Nothing asked or found yet.
    #[default]
    Idle,
    /// Only while the person asked: the hourly check runs without a sign.
    Checking,
    /// A newer release was found and is coming down.
    Downloading,
    /// Downloaded and verified; installs at restart or quit.
    Ready,
    /// The last check found nothing newer.
    Latest,
    /// The person asked and Assieme could not reach GitHub.
    Failed,
}

#[derive(Default)]
struct Inner {
    phase: Phase,
    busy: bool,
    /// A check by hand is out: the native item says so until it is answered.
    asked: bool,
    /// The answer the native item shows for a few seconds after a check by hand, and which answer is current.
    answer: Option<Phase>,
    answers: u64,
    found: Option<(Update, Vec<u8>)>,
    /// The version being downloaded or installed.
    coming: Option<String>,
    error: Option<String>,
    downloaded_at: Option<u64>,
    checked_at: Option<u64>,
    /// The version just installed, until its "Updated to" notice is dealt with.
    updated: Option<String>,
}

impl Inner {
    /// Starts a check, or answers false when none is needed: one is out already, or an update is downloaded. Asked by
    /// hand while one is out, that one becomes the person's and shows its answer.
    fn begin(&mut self, by_hand: bool) -> bool {
        if self.phase == Phase::Ready {
            return false;
        }
        if by_hand {
            self.asked = true;
            self.answer = None;
            if self.phase != Phase::Downloading {
                self.phase = Phase::Checking;
            }
        }
        if self.busy {
            return false;
        }
        self.busy = true;
        self.error = None;
        true
    }
}

/// Managed state: the update, and the Assieme menu item that reads "Check for Updates…" or "Restart to Update".
pub struct Updates {
    inner: Mutex<Inner>,
    item: MenuItem<Wry>,
}

impl Updates {
    pub fn new(item: MenuItem<Wry>) -> Self {
        Self {
            inner: Mutex::default(),
            item,
        }
    }
}

/// What the pages see (`UpdateState` in bridge.ts, plus `notes`, `downloaded_at` and `updated`).
#[derive(Clone, Serialize)]
pub struct State {
    state: Phase,
    /// The version downloaded and ready, or coming down; and this build.
    version: Option<String>,
    current: String,
    /// ISO times of the last answer from GitHub and of the download.
    checked_at: Option<String>,
    downloaded_at: Option<String>,
    error: Option<String>,
    /// The notes the ready release came with.
    notes: Option<String>,
    /// Set once after a restart into a new version: "Updated to 0.5.0".
    updated: Option<String>,
}

/// "2026-12-21T14:02:03Z" from milliseconds since 1970.
fn iso(ms: u64) -> String {
    let (days, secs) = ((ms / 1000 / 86_400) as i64, ms / 1000 % 86_400);
    // civil date from days since 1970 (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn lock(u: &Updates) -> std::sync::MutexGuard<'_, Inner> {
    u.inner.lock().unwrap_or_else(|e| e.into_inner())
}

fn state(app: &AppHandle) -> State {
    let u = app.state::<Updates>();
    let g = lock(&u);
    State {
        state: g.phase,
        version: g
            .found
            .as_ref()
            .map(|(u, _)| u.version.clone())
            .or_else(|| g.coming.clone()),
        current: app.package_info().version.to_string(),
        checked_at: g.checked_at.map(iso),
        downloaded_at: g.downloaded_at.map(iso),
        error: g.error.clone(),
        notes: g.found.as_ref().and_then(|(u, _)| u.body.clone()),
        updated: g.updated.clone(),
    }
}

/// What the Assieme menu's update item says, and whether it can be pressed. Once an update is downloaded it is
/// "Restart to Update"; a check by hand shows "Checking…", then its answer for a few seconds; the hourly check shows nothing.
fn menu_label(phase: Phase, asked: bool, answer: Option<Phase>) -> (&'static str, bool) {
    match (phase, asked, answer) {
        (Phase::Ready, ..) => (RESTART, true),
        (Phase::Checking | Phase::Downloading, true, _) => (CHECKING, false),
        (_, _, Some(Phase::Latest)) => (LATEST, false),
        (_, _, Some(Phase::Failed)) => (OFFLINE, false),
        _ => (CHECK, true),
    }
}

/// Tells every page, and keeps the menu item's words right.
fn publish(app: &AppHandle) {
    let s = state(app);
    let u = app.state::<Updates>();
    let (text, enabled) = {
        let g = lock(&u);
        menu_label(g.phase, g.asked, g.answer)
    };
    let _ = u.item.set_text(text);
    let _ = u.item.set_enabled(enabled);
    let _ = app.emit("update-state", s);
}

/// The last version whose "Updated to" notice was dealt with lives in the app's data folder.
fn seen_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("update.json"))
}

#[derive(Default, Serialize, Deserialize)]
struct Seen {
    version: Option<String>,
}

/// The notice to show: only after a restart into a version other than the one last dealt with. A first launch shows none.
fn updated(seen: Option<&str>, current: &str) -> Option<String> {
    seen.filter(|s| *s != current).map(|_| current.to_string())
}

/// At start: reads the last version dealt with, and keeps a first launch's version as its own.
pub fn init(app: &AppHandle) {
    let current = app.package_info().version.to_string();
    let seen: Seen = seen_file(app)
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    lock(&app.state::<Updates>()).updated = updated(seen.version.as_deref(), &current);
    if seen.version.is_none() {
        remember(app, &current);
    }
}

fn remember(app: &AppHandle, version: &str) {
    if let Some(f) = seen_file(app) {
        let body = serde_json::to_vec(&Seen {
            version: Some(version.into()),
        })
        .unwrap_or_default();
        if let Err(e) = std::fs::write(f, body) {
            eprintln!("assieme: the update notice's version wasn't saved: {e}");
        }
    }
}

/// Looks for a newer signed release. A debug build can name a test feed and its key.
async fn look(app: &AppHandle) -> Result<Option<Update>, String> {
    #[allow(unused_mut)]
    let mut builder = app.updater_builder();
    #[cfg(debug_assertions)]
    {
        if let Ok(url) = std::env::var("ASSIEME_UPDATE_URL") {
            let url = url
                .parse()
                .map_err(|e| format!("ASSIEME_UPDATE_URL: {e}"))?;
            builder = builder.endpoints(vec![url]).map_err(|e| e.to_string())?;
        }
        if let Ok(key) = std::env::var("ASSIEME_UPDATE_PUBKEY") {
            builder = builder.pubkey(key);
        }
    }
    let updater = builder.build().map_err(|e| e.to_string())?;
    updater.check().await.map_err(|e| e.to_string())
}

/// One check. By hand it shows "Checking…" and a failure; the hourly one stays silent. Nothing new to look for once an
/// update is downloaded: it stays until Assieme restarts.
pub async fn check(app: &AppHandle, by_hand: bool) {
    let u = app.state::<Updates>();
    let started = lock(&u).begin(by_hand);
    publish(app);
    if !started {
        return;
    }
    let result = match look(app).await {
        Ok(Some(update)) => {
            {
                let mut g = lock(&u);
                g.phase = Phase::Downloading;
                g.coming = Some(update.version.clone());
            }
            publish(app);
            update
                .download(|_, _| {}, || {})
                .await
                .map(|bytes| Some((update, bytes)))
                .map_err(|e| e.to_string())
        }
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    };
    let answered = {
        let mut g = lock(&u);
        g.busy = false;
        g.coming = None;
        match result {
            Ok(Some(f)) => {
                g.found = Some(f);
                g.phase = Phase::Ready;
                g.downloaded_at = Some(now_ms());
                g.checked_at = Some(now_ms());
            }
            Ok(None) => {
                g.phase = Phase::Latest;
                g.checked_at = Some(now_ms());
            }
            Err(e) => {
                eprintln!("assieme: the update check failed: {e}");
                // The hourly check is silent: a failure there leaves what the person last saw.
                g.phase = if g.asked {
                    g.error = Some("Couldn’t reach GitHub".into());
                    Phase::Failed
                } else if matches!(g.phase, Phase::Checking | Phase::Downloading) {
                    Phase::Idle
                } else {
                    g.phase
                };
            }
        }
        if std::mem::take(&mut g.asked) && matches!(g.phase, Phase::Latest | Phase::Failed) {
            g.answer = Some(g.phase);
            g.answers += 1;
            Some(g.answers)
        } else {
            None
        }
    };
    publish(app);
    if let Some(n) = answered {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(ANSWER_FOR);
            let u = app.state::<Updates>();
            let mut g = lock(&u);
            if g.answers == n {
                g.answer = None;
                drop(g);
                publish(&app);
            }
        });
    }
}

/// At start, then every hour; the app stays open in the menu bar for weeks. A debug build checks only by hand, unless a
/// test feed is named.
pub fn watch(app: &AppHandle) {
    if cfg!(debug_assertions) && std::env::var("ASSIEME_UPDATE_URL").is_err() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            tauri::async_runtime::block_on(check(&app, false));
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

/// Takes the kept download with `swap` and runs `install` on it. False when there is none. One that fails is put back:
/// it can be tried again, or installed at quit.
fn install_kept<T>(
    swap: impl Fn(Option<T>) -> Option<T>,
    install: impl FnOnce(&T) -> Result<(), String>,
) -> Result<bool, String> {
    let Some(kept) = swap(None) else {
        return Ok(false);
    };
    let done = install(&kept);
    if done.is_err() {
        swap(Some(kept));
    }
    done.map(|()| true)
}

/// Held while an update installs.
static INSTALLING: Mutex<()> = Mutex::new(());

/// Installs the downloaded update, once. Takes it first, so a second call (restart, then exit) does nothing.
fn install(app: &AppHandle) -> Result<bool, String> {
    let _one = INSTALLING.lock().unwrap_or_else(|e| e.into_inner());
    let u = app.state::<Updates>();
    install_kept(
        |update| {
            let mut g = lock(&u);
            let taken = std::mem::replace(&mut g.found, update);
            // the pages name the version while it installs
            g.coming = taken.as_ref().map(|(u, _)| u.version.clone());
            taken
        },
        |(update, bytes)| {
            let failed = |e| format!("Couldn’t install Assieme {}: {e}", update.version);
            update.install(bytes).map_err(failed)
        },
    )
}

/// Waits for `busy` to be free, at most `most`.
fn wait_for(busy: &Mutex<()>, most: Duration) {
    let until = std::time::Instant::now() + most;
    while matches!(busy.try_lock(), Err(std::sync::TryLockError::WouldBlock))
        && std::time::Instant::now() < until
    {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Quitting with an update downloaded installs it, so the next launch is the new version. A quit while one installs
/// waits for it: ending halfway could leave no app to open.
pub fn install_at_exit(app: &AppHandle) {
    // bounded: an install that asks for an administrator needs this thread
    wait_for(&INSTALLING, Duration::from_secs(20));
    if INSTALLING.try_lock().is_err() {
        return;
    }
    if let Err(e) = install(app) {
        eprintln!("assieme: installing the update at quit failed: {e}");
    }
}

/// The menu's Assieme item and the buttons: restart when an update is ready, else look now.
pub fn menu_pressed(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if lock(&app.state::<Updates>()).phase == Phase::Ready {
            if let Err(e) = restart(app.clone()).await {
                eprintln!("assieme: restarting to update failed: {e}");
            }
        } else {
            check(&app, true).await;
        }
    });
}

#[tauri::command]
pub fn update_state(app: AppHandle) -> State {
    state(&app)
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> State {
    check(&app, true).await;
    state(&app)
}

/// Installs and starts the new version. The agents belong to the service, which keeps running through it.
#[tauri::command]
pub async fn update_restart(app: AppHandle) -> Result<(), String> {
    restart(app).await
}

async fn restart(app: AppHandle) -> Result<(), String> {
    crate::windows::save(&app);
    let installed = install(&app).inspect_err(|e| {
        lock(&app.state::<Updates>()).error = Some(e.clone());
        publish(&app); // the notices show it: the native menu has no place for it
    })?;
    if !installed {
        return none_left(lock(&app.state::<Updates>()).phase);
    }
    app.restart()
}

/// The answer to a press that found no download to install. While an earlier press installs it the phase stays
/// `Ready`, and that press restarts Assieme or shows why it couldn't.
fn none_left(phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Ready => Ok(()),
        _ => Err("no update is downloaded".into()),
    }
}

/// The "Updated to" notice is dealt with (clicked, closed, or the window open for an hour): it does not come back.
#[tauri::command]
pub fn update_seen(app: AppHandle) {
    let current = app.package_info().version.to_string();
    remember(&app, &current);
    lock(&app.state::<Updates>()).updated = None;
    publish(&app);
}

/// Help › What's New, the Assieme menu's item, and the panel's "What's new": the change log in a window of its own.
#[tauri::command]
pub fn update_whats_new(app: AppHandle) {
    crate::windows::send_to_team_window(&app, "assieme-whats-new", ());
}

#[derive(Serialize, PartialEq, Debug)]
pub struct Release {
    version: String,
    /// "2026-12-13", as GitHub publishes it.
    date: String,
    /// Markdown.
    notes: String,
    /// The running version.
    installed: bool,
}

#[derive(Serialize)]
pub struct Releases {
    releases: Vec<Release>,
}

/// The published releases, newest first, without drafts and pre-releases; "v0.4.0" becomes "0.4.0".
fn releases(json: &[u8], current: &str) -> Result<Vec<Release>, String> {
    #[derive(Deserialize)]
    struct Raw {
        tag_name: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
        published_at: Option<String>,
        body: Option<String>,
    }
    let all: Vec<Raw> = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    Ok(all
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .map(|r| {
            let version = r.tag_name.trim_start_matches('v').to_string();
            Release {
                installed: version == current,
                version,
                date: r
                    .published_at
                    .unwrap_or_default()
                    .chars()
                    .take(10)
                    .collect(),
                notes: r.body.unwrap_or_default(),
            }
        })
        .collect())
}

/// The change log of every published release, from GitHub. curl ships with the Mac, so no HTTP library is added.
#[tauri::command]
pub async fn release_notes(app: AppHandle) -> Result<Releases, String> {
    let out = tauri::async_runtime::spawn_blocking(|| {
        std::process::Command::new("/usr/bin/curl")
            .args(["--fail", "--silent", "--location", "--max-time", "15"])
            .args(["--header", "Accept: application/vnd.github+json", RELEASES])
            .output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Couldn’t reach GitHub".into());
    }
    let current = app.package_info().version.to_string();
    releases(&out.stdout, &current).map(|releases| Releases { releases })
}

#[cfg(test)]
mod tests {
    use super::{Inner, Phase, install_kept, iso, menu_label, none_left, releases, updated};
    use std::cell::RefCell;

    #[test]
    fn an_update_that_fails_to_install_is_kept_for_another_try() {
        let kept = RefCell::new(Some("0.5.0"));
        let swap = |u| kept.replace(u);
        let failed = install_kept(swap, |_| Err("no room".into()));
        assert_eq!(failed, Err("no room".to_string()));
        assert_eq!(*kept.borrow(), Some("0.5.0"));
        assert_eq!(install_kept(swap, |_| Ok(())), Ok(true));
        assert_eq!(install_kept(swap, |_| Ok(())), Ok(false), "installed once");
    }

    #[test]
    fn a_second_restart_during_an_install_is_no_error() {
        assert_eq!(none_left(Phase::Ready), Ok(()), "the first one restarts");
        assert!(none_left(Phase::Idle).is_err());
    }

    #[test]
    fn asking_during_the_hourly_check_gets_its_answer() {
        let mut g = Inner::default();
        assert!(g.begin(false));
        assert!(!g.begin(true), "one check at a time");
        assert_eq!(
            menu_label(g.phase, g.asked, g.answer),
            ("Checking for Updates…", false)
        );
        g.phase = Phase::Downloading;
        assert!(!g.begin(true));
        assert!(g.phase == Phase::Downloading && g.asked);
        g.phase = Phase::Ready;
        g.asked = false;
        assert!(!g.begin(true) && !g.asked);
    }

    #[test]
    fn the_notice_shows_only_after_a_restart_into_another_version() {
        assert_eq!(updated(None, "0.5.0"), None); // first launch
        assert_eq!(updated(Some("0.5.0"), "0.5.0"), None); // already dealt with
        assert_eq!(updated(Some("0.4.0"), "0.5.0"), Some("0.5.0".into()));
    }

    #[test]
    fn the_menu_item_answers_a_check_by_hand_in_place() {
        use Phase::*;
        let at = |p, asked, a| menu_label(p, asked, a);
        assert_eq!(at(Idle, false, None), ("Check for Updates…", true));
        assert_eq!(at(Checking, true, None), ("Checking for Updates…", false));
        assert_eq!(
            at(Downloading, true, None),
            ("Checking for Updates…", false)
        ); // still the person's check
        assert_eq!(
            at(Latest, false, Some(Latest)),
            ("Assieme is up to date", false)
        );
        assert_eq!(at(Latest, false, None), ("Check for Updates…", true)); // 5 s later
        assert_eq!(
            at(Failed, false, Some(Failed)),
            ("Couldn’t reach GitHub", false)
        );
        assert_eq!(at(Failed, false, None), ("Check for Updates…", true));
        // the hourly check says nothing, before or after
        assert_eq!(at(Downloading, false, None), ("Check for Updates…", true));
        assert_eq!(at(Latest, false, None), ("Check for Updates…", true));
        // once downloaded it stays "Restart to Update", over any answer
        assert_eq!(at(Ready, false, None), ("Restart to Update", true));
        assert_eq!(at(Ready, false, Some(Latest)), ("Restart to Update", true));
    }

    #[test]
    fn times_are_iso() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_797_873_455_410), "2026-12-21T17:17:35Z");
        assert_eq!(iso(951_782_400_000 + 86_399_000), "2000-02-29T23:59:59Z");
    }

    #[test]
    fn releases_skip_drafts_and_drop_the_v() {
        let json = br#"[
            {"tag_name":"v0.5.0","draft":true,"published_at":"2026-12-20T10:00:00Z","body":"x"},
            {"tag_name":"v0.4.0","published_at":"2026-12-13T10:00:00Z","body":"Smarter\nText"},
            {"tag_name":"v0.3.1","prerelease":true,"published_at":"2026-11-30T10:00:00Z","body":null},
            {"tag_name":"0.3.0","published_at":"2026-11-29T08:00:00Z","body":null}
        ]"#;
        let got = releases(json, "0.4.0").unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(
            (got[0].version.as_str(), got[0].date.as_str()),
            ("0.4.0", "2026-12-13")
        );
        assert_eq!(got[0].notes, "Smarter\nText");
        assert!(got[0].installed && !got[1].installed);
        assert_eq!(
            (got[1].version.as_str(), got[1].notes.as_str()),
            ("0.3.0", "")
        );
        assert!(releases(b"not json", "0.4.0").is_err());
    }
}
