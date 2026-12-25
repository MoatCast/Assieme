//! Settings → Your assistants (step 18a): Assieme installed into each app the way that app expects, and removed.
//!
//! - Claude Code: a plugin from a local marketplace Assieme writes (`plugin`), with its ask hook.
//! - The Claude app: an extension (.mcpb), opened so the app shows its own install window; listed there as a connector.
//! - Codex in the ChatGPT app: a plugin from the same marketplace, with per-tool approval.
//!
//! The public plugin (from Anthropic's directory or GitHub) counts as installed too, but the app never updates it.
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

/// The version of Assieme an app has installed and turned on: the one this app wrote, or else a public one.
fn installed_version(app: &str, exe: Option<&str>) -> Option<String> {
    if app == "claude-app" {
        return app_version(&support());
    }
    let copies = plugins(app, exe?);
    let ours = copies.iter().position(|(_, v)| crate::plugin::by_app(v)).unwrap_or(0);
    copies.into_iter().nth(ours).map(|(_, version)| version)
}

/// The id (`assieme@<marketplace>`) and version of each Assieme plugin turned on in Claude Code or Codex.
fn plugins(app: &str, exe: &str) -> Vec<(String, String)> {
    match app {
        "claude-code" => cli(&[exe, "plugin", "list", "--json"]).map(|l| claude_code_plugins(&l)).unwrap_or_default(),
        // `codex plugin list` refuses to run while any configured marketplace is broken, so its own files are read
        _ => codex_plugins(&codex_home()),
    }
}

/// From `claude plugin list --json`.
fn claude_code_plugins(list: &str) -> Vec<(String, String)> {
    let all: Vec<Value> = serde_json::from_str(list).unwrap_or_default();
    let on = all.iter().filter(|p| p["enabled"] != false);
    on.filter_map(|p| Some((p["id"].as_str()?, p["version"].as_str()?)))
        .filter(|(id, _)| market_of(id).is_some())
        .map(|(id, version)| (id.into(), version.into()))
        .collect()
}

/// The marketplace an Assieme plugin's id names.
fn market_of(id: &str) -> Option<&str> {
    id.strip_prefix(NAME)?.strip_prefix('@')
}

fn codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME").map_or_else(|| Path::new(&crate::rules::home()).join(".codex"), PathBuf::from)
}

/// From Codex's config (turned on) and its plugin cache (the version folder).
fn codex_plugins(home: &Path) -> Vec<(String, String)> {
    let config = std::fs::read_to_string(home.join("config.toml")).ok().and_then(|c| c.parse::<toml::Table>().ok());
    let Some(all) = config.as_ref().and_then(|c| c.get("plugins")?.as_table()) else { return vec![] };
    let on = all.iter().filter(|(_, p)| p.get("enabled").and_then(toml::Value::as_bool) == Some(true));
    on.filter_map(|(id, _)| {
        let cached = std::fs::read_dir(home.join("plugins/cache").join(market_of(id)?).join(NAME)).ok()?;
        let newest =
            cached.flatten().filter(|e| e.path().is_dir()).max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
        Some((id.clone(), newest?.file_name().to_string_lossy().into_owned()))
    })
    .collect()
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
        if installed_version(app, Some(&path)).is_none_or(|v| v == want || !crate::plugin::by_app(&v)) {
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

fn status(problem: Option<(&str, String)>) -> Value {
    let exe = crate::plugin::exe();
    let (want, mine) = (crate::plugin::version(&exe), ours(&market(), Path::new(&exe)));
    let rows = APPS.map(|(app, label, kind)| {
        let exe = cli_of(app).and_then(crate::setup::agent_path);
        let exe = exe.as_deref().and_then(Path::to_str);
        let available = if cli_of(app).is_some() { exe.is_some() } else { support().is_dir() };
        let version = available.then(|| installed_version(app, exe)).flatten();
        let installed = version.is_some();
        let outdated = version.is_some_and(|v| v != want && (app == "claude-app" || crate::plugin::by_app(&v))) && mine;
        let mut problem = problem.as_ref().filter(|(a, _)| *a == app).map(|(_, p)| p.clone());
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
        cli(&["open", built["extension"].as_str().unwrap_or_default()])?; // the app's own install window
        let current = installed_version(app, None).is_some_and(|v| v == crate::plugin::version(&crate::plugin::exe()));
        return Ok((!current).then(|| FINISH_IN_APP.to_string()));
    };
    let Some(exe) = crate::setup::agent_path(name) else {
        return Ok(Some(format!(
            "{} isn’t installed on this Mac.",
            if app == "codex" { "Codex" } else { "Claude Code" }
        )));
    };
    let exe = exe.to_string_lossy();
    quiet(&[&exe, "plugin", "marketplace", "add", &market.to_string_lossy()]); // already added: fine
    // installed in another version: Claude Code updates it in place ("Install again"); Codex's add does either
    if app == "claude-code" && plugins(app, &exe).iter().any(|(id, _)| id == PLUGIN) {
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
        for (id, _) in plugins(app, &exe) {
            cli(&[&exe, "plugin", if app == "claude-code" { "uninstall" } else { "remove" }, &id])?;
        }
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
        let one = |id: &str| vec![(id.to_string(), "1.0.0".to_string())];
        assert_eq!(claude_code_plugins(&list), one(PLUGIN));
        let mut off: Vec<Value> = serde_json::from_str(&list).unwrap();
        off[1]["enabled"] = json!(false);
        assert_eq!(claude_code_plugins(&json!(off).to_string()), []);
        off[1]["enabled"] = json!(true);
        off[1]["id"] = json!("assieme@anthropic-plugin-directory");
        assert_eq!(claude_code_plugins(&json!(off).to_string()), one("assieme@anthropic-plugin-directory"));
        off.remove(1);
        assert_eq!(claude_code_plugins(&json!(off).to_string()), []);

        let dir = tempfile::tempdir().unwrap();
        let codex = dir.path().join("codex");
        std::fs::create_dir_all(codex.join("plugins/cache/assieme/assieme/1.0.0")).unwrap();
        assert_eq!(codex_plugins(&codex), [], "no config");
        let on = "[plugins.\"assieme@assieme\"]\nenabled = true\n";
        std::fs::write(codex.join("config.toml"), on).unwrap();
        assert_eq!(codex_plugins(&codex), one(PLUGIN));
        std::fs::write(codex.join("config.toml"), on.replace("true", "false")).unwrap();
        assert_eq!(codex_plugins(&codex), []);
        std::fs::create_dir_all(codex.join("plugins/cache/public/assieme/1.0.0")).unwrap();
        std::fs::write(codex.join("config.toml"), on.replace("@assieme", "@public")).unwrap();
        assert_eq!(codex_plugins(&codex), one("assieme@public"));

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
