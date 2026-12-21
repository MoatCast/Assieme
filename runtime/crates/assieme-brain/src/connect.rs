//! Settings → Your assistants (step 18a): Assieme installed into each app the way that app expects, and removed.
//!
//! - Claude Code: a plugin from a local marketplace Assieme writes (`plugin`), with its ask hook.
//! - The Claude app: an extension (.mcpb), opened so the app shows its own install window; listed there as a connector.
//! - Codex in the ChatGPT app: a plugin from the same marketplace, with per-tool approval.
//!
//! The old Connect button added plain `mcp` entries instead; installing removes them so an app never runs Assieme twice.
//! The Claude app rewrites its config file from memory while open (seen on 8 November 2026), so its old entry is only
//! removed with the app closed.
use crate::prelude::*;
use serde_json::json;
use std::process::Command;
use std::time::Duration;

const NAME: &str = "assieme";
const PLUGIN: &str = "assieme@assieme";
const TIMEOUT: Duration = Duration::from_secs(60);
const APPS: [(&str, &str, &str); 3] = [
    ("claude-code", "Claude Code", "plugin"),
    ("claude-app", "The Claude app", "connector"),
    ("codex", "Codex in the ChatGPT app", "plugin, experimental"),
];
const FINISH_IN_APP: &str = "Finish in the Claude app’s install window.";
const QUIT_APP: &str = "Quit the Claude app, then open Settings here again to remove its old Assieme entry.";
const REMOVE_IN_APP: &str = "Remove it in the Claude app: Settings → Extensions → Assieme.";
const APP_OUTDATED: &str = "An older version is installed. Install it again to update.";

fn cli_of(app: &str) -> Option<&'static str> {
    match app {
        "claude-code" => Some("claude"),
        "codex" => Some("codex"),
        _ => None,
    }
}

fn support() -> PathBuf {
    PathBuf::from(crate::rules::home()).join("Library/Application Support/Claude")
}

fn load(path: &Path) -> Option<Map<String, Value>> {
    match crate::quiet::read_json(path, Value::Null) {
        Value::Object(o) => Some(o),
        _ => None,
    }
}

/// Whether it ran and succeeded; its stdout.
fn exec(args: &[&str]) -> Result<std::process::Output, String> {
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..]);
    crate::setup::run(cmd, None, TIMEOUT).map_err(|e| e.to_string())?.ok_or_else(|| "it took too long".to_string())
}

fn cli(args: &[&str]) -> Result<String, String> {
    let out = exec(args)?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into());
    }
    let said =
        String::from_utf8_lossy(if out.stderr.is_empty() { &out.stdout } else { &out.stderr }).trim().to_string();
    Err(if said.is_empty() { "it failed".into() } else { said.chars().take(200).collect() })
}

/// A step that may already be done (a marketplace added before, nothing to remove).
fn quiet(args: &[&str]) -> bool {
    exec(args).is_ok_and(|o| o.status.success())
}

fn desktop_open() -> bool {
    quiet(&["pgrep", "-x", "Claude"])
}

/// The version of the plugin an app has installed and turned on.
fn installed_version(app: &str, exe: Option<&str>) -> Option<String> {
    match (app, exe) {
        ("claude-code", Some(exe)) => claude_code_version(&cli(&[exe, "plugin", "list", "--json"]).ok()?),
        // `codex plugin list` refuses to run while any configured marketplace is broken, so its own files are read
        ("codex", Some(_)) => codex_version(&codex_home()),
        ("claude-app", _) => app_version(&support()),
        _ => None,
    }
}

/// From `claude plugin list --json`.
fn claude_code_version(list: &str) -> Option<String> {
    let plugins: Vec<Value> = serde_json::from_str(list).ok()?;
    let p = plugins.iter().find(|p| p["id"] == PLUGIN && p["enabled"] != false)?;
    p["version"].as_str().map(String::from)
}

fn codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME").map_or_else(|| Path::new(&crate::rules::home()).join(".codex"), PathBuf::from)
}

/// From Codex's config (turned on) and its plugin cache (the version folder).
fn codex_version(home: &Path) -> Option<String> {
    let config = std::fs::read_to_string(home.join("config.toml")).ok()?.parse::<toml::Table>().ok()?;
    if config.get("plugins")?.get(PLUGIN)?.get("enabled")?.as_bool() != Some(true) {
        return None;
    }
    let cached = std::fs::read_dir(home.join("plugins/cache").join(NAME).join(NAME)).ok()?;
    let newest =
        cached.flatten().filter(|e| e.path().is_dir()).max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    newest.map(|e| e.file_name().to_string_lossy().into_owned())
}

/// From the Claude app's list of extensions, unless it is turned off in its settings.
fn app_version(support: &Path) -> Option<String> {
    let all = load(&support.join("extensions-installations.json"))?;
    let (id, e) = all
        .get("extensions")?
        .as_object()?
        .iter()
        .find(|(id, e)| id.starts_with("local.mcpb.") && e["manifest"]["name"] == NAME)?;
    let settings = load(&support.join("Claude Extensions Settings").join(format!("{id}.json")));
    if settings.is_some_and(|s| s.get("isEnabled") == Some(&Value::Bool(false))) {
        return None;
    }
    e["manifest"]["version"].as_str().or(e["version"].as_str()).map(String::from)
}

fn market() -> PathBuf {
    crate::quiet::state_dir().join("assistants-plugin")
}

/// Whether the plugin in `market` was written by this `asm`: another copy of Assieme (a build being tested, say) never
/// takes over the person's plugin.
fn ours(market: &Path, exe: &Path) -> bool {
    let Some(mcp) = load(&market.join("plugin/.mcp.json")) else { return false };
    let named = mcp.get("mcpServers").and_then(|s| s[NAME]["command"].as_str()).map(PathBuf::from);
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    named.is_some_and(|n| real(&n).is_some() && real(&n) == real(exe))
}

/// At the brain's start: a plugin written by this `asm` follows its version, and the apps that have it update.
/// A failure is told on stderr and tried again at the next start.
pub fn refresh() {
    let (market, exe) = (market(), crate::plugin::exe());
    if !ours(&market, Path::new(&exe)) {
        return;
    }
    let want = crate::plugin::version(&exe);
    let written = load(&market.join("plugin/.claude-plugin/plugin.json"))
        .and_then(|p| p.get("version").and_then(Value::as_str).map(String::from));
    if written.as_deref() != Some(want.as_str())
        && let Err(e) = crate::plugin::build(&market)
    {
        eprintln!("assieme: rewriting the assistants' plugin failed: {}", e.message);
        return;
    }
    for (app, steps) in [
        ("claude-code", &[&["plugin", "marketplace", "update", NAME][..], &["plugin", "update", PLUGIN]][..]),
        ("codex", &[&["plugin", "add", PLUGIN][..]][..]),
    ] {
        let Some(path) = cli_of(app).and_then(crate::setup::agent_path) else { continue };
        let path = path.to_string_lossy();
        if installed_version(app, Some(&path)).is_none_or(|v| v == want) {
            continue;
        }
        for step in steps {
            if let Err(e) = cli(&[&[path.as_ref()], *step].concat()) {
                eprintln!("assieme: updating the plugin in {app} failed: {e}");
                break;
            }
        }
    }
}

fn desktop_config() -> PathBuf {
    support().join("claude_desktop_config.json")
}

/// The old Connect button's entry in the Claude app's config, removed only while the app is closed.
fn drop_old_app_entry() -> Result<Option<String>, String> {
    let Some(mut data) = load(&desktop_config()) else { return Ok(None) };
    if !data.get("mcpServers").and_then(Value::as_object).is_some_and(|s| s.contains_key(NAME)) {
        return Ok(None);
    }
    if desktop_open() {
        return Ok(Some(QUIT_APP.into()));
    }
    data["mcpServers"].as_object_mut().map(|s| s.remove(NAME));
    crate::quiet::write_json(&desktop_config(), &Value::Object(data)).map_err(|e| e.to_string())?;
    Ok(None)
}

fn status(problem: Option<(&str, String)>) -> Value {
    let exe = crate::plugin::exe();
    let (want, mine) = (crate::plugin::version(&exe), ours(&market(), Path::new(&exe)));
    let rows = APPS.map(|(app, label, kind)| {
        let exe = cli_of(app).and_then(crate::setup::agent_path);
        let exe = exe.as_deref().and_then(Path::to_str);
        let available = if cli_of(app).is_some() { exe.is_some() } else { support().is_dir() };
        let version = available.then(|| installed_version(app, exe)).flatten();
        let installed = version.is_some();
        let outdated = version.is_some_and(|v| v != want) && mine;
        let mut problem = problem.as_ref().filter(|(a, _)| *a == app).map(|(_, p)| p.clone());
        if app == "claude-app" && installed && problem.is_none() {
            problem = drop_old_app_entry().unwrap_or(None);
        }
        if app == "claude-app" && outdated && problem.is_none() {
            problem = Some(APP_OUTDATED.into());
        }
        let mut row = json!({"app": app, "label": label, "kind": kind, "available": available, "installed": installed,
            "outdated": outdated});
        if let Some(p) = problem {
            row["problem"] = json!(p);
        }
        row
    });
    json!({"apps": rows})
}

fn check(params: &Value) -> Result<(&'static str, &'static str), BrainError> {
    let app = params["app"].as_str().unwrap_or_default();
    APPS.iter().find(|a| a.0 == app).map(|a| (a.0, a.1)).ok_or_else(|| BrainError::new(format!("No app named {app}.")))
}

fn install(app: &str) -> Result<Option<String>, String> {
    let market = market();
    let built = crate::plugin::build(&market).map_err(|e| e.message)?;
    let Some(name) = cli_of(app) else {
        if !support().is_dir() {
            return Ok(Some("The Claude app isn’t installed on this Mac.".into()));
        }
        let problem = drop_old_app_entry()?;
        cli(&["open", built["extension"].as_str().unwrap_or_default()])?; // the app's own install window
        let current = installed_version(app, None).is_some_and(|v| v == crate::plugin::version(&crate::plugin::exe()));
        return Ok(problem.or_else(|| (!current).then(|| FINISH_IN_APP.to_string())));
    };
    let Some(exe) = crate::setup::agent_path(name) else {
        return Ok(Some(format!(
            "{} isn’t installed on this Mac.",
            if app == "codex" { "Codex" } else { "Claude Code" }
        )));
    };
    let exe = exe.to_string_lossy();
    let scope: &[&str] = if app == "claude-code" { &["--scope", "user"] } else { &[] };
    if quiet(&[&exe, "mcp", "get", NAME]) {
        cli(&[&[&exe, "mcp", "remove"], scope, &[NAME]].concat())?; // the old Connect button's entry
    }
    quiet(&[&exe, "plugin", "marketplace", "add", &market.to_string_lossy()]); // already added: fine
    // installed in another version: Claude Code updates it in place ("Install again"); Codex's add does either
    if app == "claude-code" && installed_version(app, Some(&exe)).is_some() {
        cli(&[&exe, "plugin", "marketplace", "update", NAME])?;
        cli(&[&exe, "plugin", "update", PLUGIN])?;
    } else {
        cli(&[&exe, "plugin", if app == "claude-code" { "install" } else { "add" }, PLUGIN])?;
    }
    Ok(None)
}

fn remove(app: &str) -> Result<Option<String>, String> {
    let Some(name) = cli_of(app) else { return Ok(Some(REMOVE_IN_APP.into())) }; // the app owns its extensions
    if let Some(exe) = crate::setup::agent_path(name) {
        let exe = exe.to_string_lossy();
        cli(&[&exe, "plugin", if app == "claude-code" { "uninstall" } else { "remove" }, PLUGIN])?;
        quiet(&[&exe, "plugin", "marketplace", "remove", NAME]);
    }
    Ok(None)
}

/// `assistants.status`, `assistants.install`, `assistants.remove`.
pub fn handlers() -> Handlers {
    let act = |verb: &'static str, f: fn(&str) -> Result<Option<String>, String>| -> crate::server::Handler {
        Box::new(move |params, _| {
            let (app, label) = check(&params)?;
            let problem = f(app).unwrap_or_else(|e| Some(format!("{label} couldn’t {verb} it: {e}")));
            Ok(status(problem.map(|p| (app, p))))
        })
    };
    vec![
        ("assistants.status", Box::new(|_, _| Ok(status(None)))),
        ("assistants.install", act("install", install)),
        ("assistants.remove", act("remove", remove)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_assieme_that_installed_the_plugin_refreshes_it() {
        let dir = tempfile::tempdir().unwrap();
        let (market, exe) = (dir.path().join("market"), dir.path().join("asm"));
        std::fs::write(&exe, "").unwrap();
        assert!(!ours(&market, &exe), "no market folder");
        let names = |program: &Path| {
            let mcp = json!({"mcpServers": {NAME: {"command": program, "args": ["mcp"]}}});
            std::fs::create_dir_all(market.join("plugin")).unwrap();
            std::fs::write(market.join("plugin/.mcp.json"), mcp.to_string()).unwrap();
        };
        let other = dir.path().join("other-asm");
        std::fs::write(&other, "").unwrap();
        names(&other);
        assert!(!ours(&market, &exe), "another program");
        std::os::unix::fs::symlink(&exe, dir.path().join("link")).unwrap();
        names(&dir.path().join("link"));
        assert!(ours(&market, &exe), "the same file");
    }

    #[test]
    fn installed_version() {
        let recorded =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/claude_plugin_list.json"));
        let list = recorded.unwrap();
        assert_eq!(claude_code_version(&list).as_deref(), Some("1.0.0"));
        let mut off: Vec<Value> = serde_json::from_str(&list).unwrap();
        off[1]["enabled"] = json!(false);
        assert_eq!(claude_code_version(&json!(off).to_string()), None);
        off.remove(1);
        assert_eq!(claude_code_version(&json!(off).to_string()), None);

        let dir = tempfile::tempdir().unwrap();
        let codex = dir.path().join("codex");
        std::fs::create_dir_all(codex.join("plugins/cache/assieme/assieme/1.0.0")).unwrap();
        assert_eq!(codex_version(&codex), None, "no config");
        let on = "[plugins.\"assieme@assieme\"]\nenabled = true\n";
        std::fs::write(codex.join("config.toml"), on).unwrap();
        assert_eq!(codex_version(&codex).as_deref(), Some("1.0.0"));
        std::fs::write(codex.join("config.toml"), on.replace("true", "false")).unwrap();
        assert_eq!(codex_version(&codex), None);

        let support = dir.path().join("Claude");
        assert_eq!(app_version(&support), None);
        let installs = json!({"extensions": {"local.mcpb.assieme.assieme": {"id": "local.mcpb.assieme.assieme",
            "version": "1.0.0", "manifest": {"name": NAME, "version": "1.0.0"}}}});
        std::fs::create_dir_all(support.join("Claude Extensions Settings")).unwrap();
        std::fs::write(support.join("extensions-installations.json"), installs.to_string()).unwrap();
        assert_eq!(app_version(&support).as_deref(), Some("1.0.0"));
        let settings = support.join("Claude Extensions Settings/local.mcpb.assieme.assieme.json");
        std::fs::write(&settings, r#"{"isEnabled": false}"#).unwrap();
        assert_eq!(app_version(&support), None, "turned off");
        std::fs::write(&settings, r#"{"isEnabled": true}"#).unwrap();
        assert_eq!(app_version(&support).as_deref(), Some("1.0.0"));
    }
}
