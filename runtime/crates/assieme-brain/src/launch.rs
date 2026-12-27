//! Each agent's command line: its CLI, model, read-only settings, the status hook and the team tools.
//!
//! The brief is not on the command line: it is sent after the agent's first turn ends.
//!
//! What the permission, tool and container modules (session D2) give a command line comes through [`d2`].
use crate::prelude::*;
use crate::util::lock;
use regex::Regex;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::sync::mpsc;
use std::time::Duration;

/// Agent kind -> its program.
pub const CLIS: &[(&str, &str)] = &[
    ("claude", "claude"),
    ("codex", "codex"),
    ("gemini", "gemini"),
    ("opencode", "opencode"),
    ("cursor", "cursor-agent"),
    ("antigravity", "agy"),
];

pub const CURSOR_OURS: &str = ".cursor/assieme-permissions.json";

/// A model name's pattern.
pub const MODEL: &str = r"^[A-Za-z0-9][A-Za-z0-9._-]*$";

pub const NAMES: &[(&str, &str)] = &[
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("gemini", "Gemini CLI"),
    ("opencode", "OpenCode"),
    ("cursor", "Grok Build"),
    ("antigravity", "Antigravity"),
];

/// Thinking effort each CLI accepts (claude --effort; codex model_reasoning_effort). Codex models list their own.
/// The variables an MCP server needs to know which agent it serves; Codex and Cursor pass on only those named.
pub const PASSED_VARS: [&str; 4] = ["ASM_SESSION", "ASM_TERMINAL_ID", "XDG_STATE_HOME", "ASSIEME_BRIDGE"];

pub fn efforts(agent: &str) -> &'static [&'static str] {
    match agent {
        "claude" | "antigravity" => &["low", "medium", "high", "xhigh", "max"],
        "codex" => &["low", "medium", "high", "xhigh", "max", "ultra"],
        _ => &[], // no thinking-effort flag
    }
}

pub fn cli_of(agent: &str) -> Option<&'static str> {
    CLIS.iter().find(|(k, _)| *k == agent).map(|(_, v)| *v)
}

pub fn name_of(agent: &str) -> String {
    NAMES.iter().find(|(k, _)| *k == agent).map_or_else(|| agent.to_string(), |(_, v)| v.to_string())
}

static MODEL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(MODEL).expect("a fixed pattern"));

/// The problem with an agent's model or effort, in words, or None.
pub fn check_model_effort(agent: &str, model: Option<&str>, effort: Option<&str>) -> Option<String> {
    if model.is_some_and(|m| !m.is_empty() && !MODEL_RE.is_match(m)) {
        return Some("Model names use letters, digits, dots and dashes.".into());
    }
    match effort {
        Some(e) if !e.is_empty() && !efforts(agent).contains(&e) => {
            Some(format!("{} has no thinking effort \"{e}\".", name_of(agent)))
        }
        _ => None,
    }
}

/// What session D2's modules give a command line, by the names `launch` and its callers use.
pub mod d2 {
    pub use crate::container::{problem as container_problem, run_argv as container_run_argv};
    pub use crate::permissions::{
        FULL, antigravity, blocks_push, check_owns, check_rule, check_rules, claude, claude_read_only, codex_args,
        cursor, full, grok, grok_read_only, levels, opencode, read_only, table, write_codex_rules, write_gemini_policy,
    };
    pub use crate::tools::{extension_servers, off as tools_off, skill_paths};
}

/// The kinds whose agents pick up their last conversation when started again (`--continue`, `resume --last`). Of the
/// `cursor` kind only Grok Build does, and a container has the Cursor CLI.
pub fn resumes(agent: &str, container: bool) -> bool {
    matches!(agent, "claude" | "codex") || agent == "cursor" && !container && crate::setup::has_grok()
}

/// The kind whose program has this file name.
pub fn kind_of(program: &str) -> Option<&'static str> {
    if program == "grok" {
        return Some("cursor");
    }
    CLIS.iter().find(|(_, v)| *v == program).map(|(k, _)| *k)
}

/// Programs that must be on this Mac: a container brings its own agent.
pub fn missing_clis(roles: &[Role]) -> Vec<String> {
    let set: BTreeSet<&str> = roles
        .iter()
        .filter(|r| !r.container)
        .filter_map(|r| cli_of(&r.agent))
        .filter(|c| crate::setup::agent_path(c).is_none())
        .collect();
    set.into_iter().map(String::from).collect()
}

/// Claude Code event -> what `asm hook` is told: a state it reports, or "event" (sent to the brain only). Notification
/// never sets a state: it also fires after a minute of plain idling.
const HOOKS: [(&str, &str); 9] = [
    ("SessionStart", "idle"),
    ("UserPromptSubmit", "working"),
    ("Stop", "idle"),
    ("PermissionRequest", "blocked"),
    ("PostToolUseFailure", "event"),
    ("Notification", "event"),
    ("StopFailure", "idle"), // runs in place of Stop when an error ended the turn
    ("PreCompact", "event"),
    ("PreToolUse", "gate claude"), // asks the brain before each tool call; allows it when no answer comes in time
];

/// The program that runs hooks and the team tools: this one, unless a container's own is named.
fn asm_exe(exe: Option<&str>) -> String {
    exe.map(String::from)
        .unwrap_or_else(|| std::env::current_exe().map_or_else(|_| "asm".into(), |p| p.to_string_lossy().into_owned()))
}

/// `exe` runs it: this program on the Mac, the image's own in a container.
pub fn hook_command(state: &str, exe: Option<&str>) -> String {
    format!("{} hook {state}", shlex::try_quote(&asm_exe(exe)).map_or_else(|_| "asm".into(), |q| q.into_owned()))
}

/// What marks an entry in an agent's settings as Assieme's own.
static OURS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"hook (idle|working|blocked|event|gate|lines)\b").expect("a fixed pattern"));

fn is_ours(entry: &Value) -> bool {
    OURS.is_match(&entry.to_string())
}

fn mcp(exe: Option<&str>) -> Value {
    json!({"command": asm_exe(exe), "args": ["mcp"]})
}

fn test_for(role: &Role, cwd: Option<&str>) -> Option<Vec<String>> {
    cwd.filter(|_| role.level.is_some()).and_then(|c| crate::review::test_command(Path::new(c)))
}

fn limits(role: &Role, cwd: Option<&str>) -> BTreeSet<String> {
    // Step 32: the ids turned off for this agent, as `tools` reads them from what its kind has installed. Locked
    // items are never in it; a role that never chose anything gets nothing off.
    if role.tools_off.is_empty() && role.tools_new {
        return BTreeSet::new();
    }
    let items = tool_items(&role.agent, cwd, own(role));
    d2::tools_off(role, &items)
}

fn tool_items(kind: &str, cwd: Option<&str>, own_copy: bool) -> Vec<Value> {
    crate::agenttools::find(kind, cwd, own_copy)["items"].as_array().cloned().unwrap_or_default()
}

fn off_of(off: &BTreeSet<String>, kind: &str) -> Vec<String> {
    let prefix = format!("{kind}:");
    off.iter().filter_map(|i| i.strip_prefix(&prefix)).map(String::from).collect() // sorted: a BTreeSet
}

/// The agent works in its own copy, so settings files in its folder are its alone.
fn own(role: &Role) -> bool {
    role.checkout == "branch" && role.worktree.is_none()
}

fn strings<S: AsRef<str>>(v: &[S]) -> Vec<String> {
    v.iter().map(|s| s.as_ref().to_string()).collect()
}

/// The status line that tells the brain how much of the plan is used. A session's `--settings` win over the person's own
/// files, so the line they set up there goes along: its other keys stay and its command runs after `--then`. Their files
/// are only read. None when it can't be quoted: their own line then works as before.
fn status_line(cwd: Option<&str>, exe: Option<&str>) -> Option<Value> {
    let project = cwd.filter(|c| !c.is_empty()).map(|c| Path::new(c).join(".claude"));
    let files = project.iter().flat_map(|d| [d.join("settings.local.json"), d.join("settings.json")]);
    let user = Path::new(&crate::rules::home()).join(".claude/settings.json");
    let own = files.chain([user]).map(|f| crate::quiet::read_json(&f, Value::Null)["statusLine"].take());
    let mut line = own.into_iter().find(Value::is_object).unwrap_or_else(|| json!({}));
    let mut command = hook_command("usage", exe);
    if let Some(theirs) = line["command"].as_str().filter(|c| !c.trim().is_empty()) {
        command = format!("{command} --then {}", shlex::try_quote(theirs).ok()?);
    }
    (line["type"], line["command"]) = (json!("command"), json!(command));
    Some(line)
}

fn claude(role: &Role, cwd: Option<&str>, exe: Option<&str>) -> Vec<String> {
    // Its own team's message and report tools: asking the person about each one would defeat them.
    let test = test_for(role, cwd);
    let (allow, deny) = d2::claude(role, cwd.unwrap_or(""), test);
    let allow: Vec<String> = std::iter::once("mcp__assieme".to_string()).chain(allow).collect();
    let mut perms = json!({ "allow": allow });
    if !deny.is_empty() {
        perms["deny"] = json!(deny);
    }
    let hooks: Map<String, Value> = HOOKS
        .iter()
        .map(|(e, s)| (e.to_string(), json!([{"hooks": [{"type": "command", "command": hook_command(s, exe)}]}])))
        .collect();
    let mut settings = json!({"hooks": hooks, "permissions": perms});
    if d2::blocks_push(role) {
        settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"] = json!(hook_command("gate claude no-push", exe));
    }
    // a container has no brain to tell, and none of the programs the person's own line may run
    if !role.container
        && let Some(line) = status_line(cwd, exe)
    {
        settings["statusLine"] = line;
    }
    let off = limits(role, cwd);
    if !off_of(&off, "server").is_empty() {
        // removes the server and its tools for this session; no server settings are copied
        settings["deniedMcpServers"] = off_of(&off, "server").iter().map(|n| json!({"serverName": n})).collect();
    }
    if !off_of(&off, "plugin").is_empty() {
        settings["enabledPlugins"] =
            off_of(&off, "plugin").iter().map(|n| (n.clone(), json!(false))).collect::<Map<_, _>>().into();
    }
    if d2::read_only(role) {
        let (sandbox, set) = d2::claude_read_only(role, cwd.unwrap_or("."));
        if let Some(start) = settings["hooks"]["SessionStart"].as_array_mut() {
            start.push(json!({"hooks": [{"type": "command", "command": set}]}));
        }
        if let Some(sandbox) = sandbox {
            settings["sandbox"] = sandbox;
        }
    }
    // Claude Code sums up its first message when it makes room, and agents then forgot their lines (trial, 27 December
    // 2026). Codex keeps the person's messages word for word, so it gets no such hook.
    if let Some(start) = settings["hooks"]["SessionStart"].as_array_mut() {
        let hook = json!({"type": "command", "command": hook_command("lines", exe), "timeout": 5});
        start.push(json!({"matcher": "compact", "hooks": [hook]}));
    }
    let mut a = strings(&["claude", "--settings"]);
    a.push(settings.to_string());
    let mut server = mcp(exe);
    server["alwaysLoad"] = json!(true); // else Claude Code shows only the tools' names, and the agent guesses the fields
    a.push("--mcp-config".into());
    a.push(json!({"mcpServers": {"assieme": server}}).to_string());
    if let Some(m) = &role.model {
        a.extend(["--model".into(), m.clone()]);
    }
    if let Some(e) = &role.effort {
        a.extend(["--effort".into(), e.clone()]);
    }
    // auto: its classifier answers what the allow and deny rules leave open (deny rules hold in every mode), so a
    // team doesn't stop at a question per command; an asking role sends each one to the person
    a.extend(strings(&["--permission-mode", if role.ask { "default" } else { "auto" }]));
    if d2::read_only(role) {
        a.extend(strings(&["--disallowedTools", "Edit", "Write", "NotebookEdit"]));
    }
    if let Some(r) = resume(role) {
        // brought over (step 30): its first start picks up the conversation it had
        a.extend(["--resume".into(), r]);
    } else if role.cont {
        a.push("--continue".into()); // restarted from its details: its last conversation in this folder
    }
    if off.contains("skill:*") {
        a.push("--disable-slash-commands".into()); // Claude Code turns skills off only all together
    }
    a
}

/// The conversation to pick up: only in the folder it was had in. A copy made because that folder is gone starts
/// fresh, as the agents find their conversations by folder.
pub(crate) fn resume(role: &Role) -> Option<String> {
    let r = role.resume.as_ref().filter(|r| !r.is_empty())?;
    match &role.worktree {
        Some(w) if !w.is_empty() && !Path::new(w).is_dir() => None,
        _ => Some(r.clone()),
    }
}

/// Codex event, what `asm hook` is told, and Codex's trust-key label for it.
const CODEX_EVENTS: [(&str, &str, &str); 9] = [
    ("SessionStart", "idle", "session_start"),
    ("UserPromptSubmit", "working", "user_prompt_submit"),
    ("Stop", "idle", "stop"),
    ("PermissionRequest", "blocked", "permission_request"),
    ("PreToolUse", "gate codex", "pre_tool_use"),
    ("PostToolUse", "event", "post_tool_use"),
    ("PreCompact", "event", "pre_compact"),
    ("PostCompact", "event", "post_compact"),
    ("PostModelRequest", "event", "post_model_request"),
];

/// Codex's trust fingerprint for one command hook: sha256 of its normalized identity as sorted, compact JSON.
/// `event` is Codex's snake_case label (`session_start`), as in its `hook_event_key_label` (codex-rs/hooks).
pub fn codex_hook_hash(event: &str, command: &str) -> String {
    let mut ident = json!({"event_name": event, "hooks": [{"type": "command", "command": command, "timeout": 600, "async": false}]});
    ident.sort_all_objects(); // as Codex does: this crate's serde_json keeps insertion order
    let digest = Sha256::digest(ident.to_string());
    format!("sha256:{}", crate::util::hex(&digest))
}

fn toml_key(name: &str) -> String {
    if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        name.to_string()
    } else {
        json!(name).to_string()
    }
}

/// Servers and plugins turned off for this run. Codex splits a `-c` key on its dots, so a plugin id (name@market)
/// goes in bare; one with a dot couldn't be named, and stays on.
fn codex_off(off: &BTreeSet<String>) -> Vec<String> {
    let servers = off_of(off, "server").into_iter().map(|n| format!("mcp_servers.{}.enabled=false", toml_key(&n)));
    let plugins = off_of(off, "plugin").into_iter().filter(|p| !p.contains('.') && !p.contains('"'));
    servers.chain(plugins.map(|p| format!("plugins.{p}.enabled=false"))).flat_map(|v| ["-c".to_string(), v]).collect()
}

fn codex(role: &Role, exe: Option<&str>, cwd: Option<&str>) -> Vec<String> {
    let mut a = strings(&["codex"]);
    match resume(role) {
        Some(r) => a.extend(["resume".into(), r]),
        None if role.cont => a.extend(strings(&["resume", "--last"])),
        None => {}
    }
    let mut c = |v: String| a.extend(["-c".to_string(), v]);
    c("check_for_update_on_startup=false".into()); // its update screen would stop the start-up
    // Its sandbox keeps .git read-only, so each commit is a request to step outside it: Codex's own reviewer answers
    // (auto_review needs on-request), or the person, in Assieme, for an asking role.
    c("approval_policy=\"on-request\"".into());
    c(format!("approvals_reviewer=\"{}\"", if role.ask { "user" } else { "auto_review" }));
    let mut trust = vec![];
    for (e, s, label) in CODEX_EVENTS {
        // Codex runs PermissionRequest hooks before its auto reviewer answers: only an asking role waits for the person
        let s = if s == "blocked" && !role.ask { "event" } else { s };
        // A JSON string is a valid TOML basic string.
        c(format!("hooks.{e}=[{{hooks=[{{type=\"command\",command={}}}]}}]", json!(hook_command(s, exe))));
        let key = json!(format!("/<session-flags>/config.toml:{label}:0:0"));
        let hash = json!(codex_hook_hash(label, &hook_command(s, exe)));
        trust.push(format!("{key}={{trusted_hash={hash}}}"));
    }
    // Trust these hooks for this run only, so a first Codex team doesn't stop at "Hooks need review". Any
    // other hook (the person's, a project's, a plugin's) still goes through Codex's own review.
    c(format!("hooks.state={{{}}}", trust.join(",")));
    // Codex hands MCP servers a short list of variables: these say which agent this is.
    let m = mcp(exe);
    c(format!("mcp_servers.assieme.command={}", m["command"]));
    c(format!("mcp_servers.assieme.args={}", m["args"]));
    c(format!("mcp_servers.assieme.env_vars={}", json!(PASSED_VARS)));
    c("mcp_servers.assieme.default_tools_approval_mode=\"approve\"".into());
    // else Codex shows the model only the server's name, and it rarely looks the tools up; known since Codex 0.150
    c("mcp_servers.assieme.omit_tools_from=[\"deferred\"]".into());
    if let Some(m) = &role.model {
        a.extend(["-m".into(), m.clone()]);
    }
    if let Some(e) = &role.effort {
        a.extend(["-c".into(), format!("model_reasoning_effort={}", json!(e))]);
    }
    let off = cwd.map_or_else(BTreeSet::new, |c| limits(role, Some(c)));
    a.extend(codex_off(&off));
    let paths = match cwd {
        Some(c) if !off_of(&off, "skill").is_empty() => d2::skill_paths("codex", c),
        _ => BTreeMap::new(),
    };
    let skills: Vec<String> =
        off.iter().filter_map(|i| paths.get(i).map(|p| format!("{{path={},enabled=false}}", json!(p)))).collect();
    if !skills.is_empty() {
        a.extend(["-c".into(), format!("skills.config=[{}]", skills.join(","))]);
    }
    a.extend(d2::codex_args(role)); // its program rules are a file in its worktree (team writes it)
    if role.checkout == "read-only" && !a.iter().any(|x| x == "--sandbox") {
        a.extend(strings(&["--sandbox", "read-only"]));
    }
    a
}

fn read_json_object(path: &Path) -> Result<Option<Map<String, Value>>, ()> {
    match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
        Ok(b) => match serde_json::from_slice::<Value>(&b) {
            Ok(Value::Object(m)) => Ok(Some(m)),
            _ => Err(()),
        },
    }
}

fn write_pretty(path: &Path, data: &Map<String, Value>) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = serde_json::to_string_pretty(data).unwrap_or_default();
    let _ = std::fs::write(path, text);
}

fn tracked(cwd: &str, rel: &str) -> bool {
    crate::worktree::run(cwd, &["ls-files", "--error-unmatch", rel]).ok
}

/// Assieme's entries into a settings file in the agent's own folder: the project's own entries stay, ours are
/// replaced, never doubled. Kept out of the agent's commits (excluded, or skip-worktree when the project tracks
/// it). A file that isn't plain JSON is left alone: that agent's status then comes from its screen only. Returns
/// the data.
fn merge(cwd: &str, rel: &str, ours: &Map<String, Value>) -> Option<Map<String, Value>> {
    let path = Path::new(cwd).join(rel);
    let mut data = read_json_object(&path).ok()?.unwrap_or_default();
    if !data.get("hooks").is_none_or(Value::is_object) {
        return None;
    }
    for (key, value) in ours {
        if key == "hooks" {
            let hooks = data.entry("hooks").or_insert_with(|| json!({}));
            for (event, entries) in value.as_object().into_iter().flatten() {
                let mut list: Vec<Value> = hooks.get(event).and_then(Value::as_array).cloned().unwrap_or_default();
                list.retain(|e| !is_ours(e));
                list.extend(entries.as_array().cloned().unwrap_or_default());
                hooks[event] = Value::Array(list);
            }
        } else if value.is_object() && data.get(key).is_none_or(Value::is_object) {
            let mut mine = data.get(key).and_then(Value::as_object).cloned().unwrap_or_default();
            mine.extend(value.as_object().cloned().unwrap_or_default());
            data.insert(key.clone(), Value::Object(mine));
        } else {
            data.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    let was_tracked = tracked(cwd, rel);
    write_pretty(&path, &data);
    if was_tracked {
        crate::worktree::run(cwd, &["update-index", "--skip-worktree", rel]);
    } else {
        crate::worktree::exclude(cwd, &format!("/{rel}"));
    }
    Some(data)
}

/// Kinds that read their settings from the agent's folder only when told it is trusted: Assieme asks first.
pub const ASKS_TRUST: &[&str] = &["gemini", "cursor", "antigravity"];

type Built = (Vec<String>, BTreeMap<String, String>);

fn hook_entry(state: &str, exe: Option<&str>) -> Value {
    json!([{"hooks": [{"type": "command", "command": hook_command(state, exe)}]}])
}

fn gemini(role: &Role, cwd: &str, exe: Option<&str>, trusted: bool) -> Built {
    // Gemini CLI takes system settings only from files root owns: these go in the agent's own folder.
    let off = limits(role, Some(cwd));
    let items = if off.is_empty() { vec![] } else { tool_items("gemini", Some(cwd), false) };
    let mut ours = Map::new();
    ours.insert(
        "hooks".into(),
        json!({"SessionStart": hook_entry("idle", exe), "BeforeAgent": hook_entry("working", exe),
               "AfterAgent": hook_entry("idle", exe),
               "Notification": [{"matcher": "ToolPermission", "hooks": hook_entry("blocked", exe)[0]["hooks"]}]}),
    );
    let mut server = mcp(exe);
    server["trust"] = json!(true); // its own team tools, without asking each time
    ours.insert("mcpServers".into(), json!({"assieme": server}));
    if own(role) {
        // skills off: the project's own list (as committed) plus this agent's, so one turned back on returns
        let mut want: BTreeSet<String> = committed(cwd, ".gemini/settings.json", &["skills", "disabled"])
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        want.extend(off_of(&off, "skill"));
        let want: Vec<String> = want.into_iter().collect();
        let mut have = gemini_disabled(cwd);
        have.sort();
        if want != have {
            ours.insert("skills".into(), json!({"disabled": want}));
        }
    }
    merge(cwd, ".gemini/settings.json", &ours);
    let mut a = strings(&["gemini"]);
    if let Some(m) = &role.model {
        a.extend(["-m".into(), m.clone()]);
    }
    if role.checkout == "read-only" || role.level.as_deref() == Some("read-only") {
        a.extend(strings(&["--approval-mode", "plan"]));
    }
    let test = test_for(role, Some(cwd));
    if let Some(policy_file) = d2::write_gemini_policy(cwd, role, test) {
        // its level and the person's rules; the workspace policy folder isn't read yet, so it is named here
        crate::worktree::exclude(cwd, &format!("/{}", crate::permissions::GEMINI_POLICY));
        a.extend(["--policy".into(), policy_file]);
    }
    let kind_of = |i: &Value, t: &str| i["type"] == t && !off.contains(i["id"].as_str().unwrap_or(""));
    let name = |i: &Value| i["name"].as_str().unwrap_or("").to_string();
    if !off_of(&off, "server").is_empty() {
        // these take lists, so they go last; an extension's own servers stay allowed with it
        let kept = d2::extension_servers()
            .into_iter()
            .filter(|(ext, _)| !off.contains(&format!("extension:{ext}")))
            .flat_map(|(_, names)| names);
        a.push("--allowed-mcp-server-names".into());
        a.extend(items.iter().filter(|i| kind_of(i, "server")).map(name));
        a.extend(kept);
        a.push("assieme".into());
    }
    if !off_of(&off, "extension").is_empty() {
        let names: Vec<String> = items.iter().filter(|i| kind_of(i, "extension")).map(name).collect();
        a.push("-e".into());
        a.extend(if names.is_empty() { vec!["none".to_string()] } else { names });
    }
    let env = if trusted {
        BTreeMap::from([("GEMINI_CLI_TRUST_WORKSPACE".to_string(), "true".to_string())])
    } else {
        BTreeMap::new()
    };
    (a, env)
}

/// A value from the project's own version of a settings file (as committed), or null: never Assieme's edits.
fn committed(cwd: &str, rel: &str, keys: &[&str]) -> Value {
    let got = crate::worktree::run(cwd, &["show", &format!("HEAD:{rel}")]);
    let Ok(mut data) = serde_json::from_str::<Value>(if got.ok { &got.out } else { "{}" }) else { return Value::Null };
    for k in keys {
        data = data.get(*k).cloned().unwrap_or(Value::Null);
    }
    data
}

fn gemini_disabled(cwd: &str) -> Vec<String> {
    read_json_object(&Path::new(cwd).join(".gemini/settings.json"))
        .ok()
        .flatten()
        .and_then(|m| m.get("skills")?.get("disabled")?.as_array().cloned())
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// The status plugin OpenCode loads: written beside the state files, as it is compiled into the binary.
const OPENCODE_PLUGIN: &str = include_str!("../assets/opencode_status.js");

fn opencode_plugin() -> String {
    let path = crate::quiet::state_dir().join("opencode_status.js");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(OPENCODE_PLUGIN) {
        let _ = std::fs::create_dir_all(crate::quiet::state_dir());
        let _ = std::fs::write(&path, OPENCODE_PLUGIN);
    }
    format!("file://{}", path.display())
}

static OPENCODE_MAJOR: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());

/// OpenCode's major version from `--version` ("opencode v2.3.0" or "1.19.5"); 1 when it can't tell.
fn opencode_major(path: &str) -> u32 {
    if let Some(v) = lock(&OPENCODE_MAJOR).get(path) {
        return *v;
    }
    let (tx, rx) = mpsc::channel();
    let program = path.to_string();
    std::thread::spawn(move || {
        let _ =
            tx.send(std::process::Command::new(program).arg("--version").stdin(std::process::Stdio::null()).output());
    });
    let major = rx
        .recv_timeout(Duration::from_secs(10))
        .ok()
        .and_then(Result::ok)
        .and_then(|o| {
            let out = String::from_utf8_lossy(&o.stdout).into_owned();
            Regex::new(r"(\d+)\.\d+").ok()?.captures(&out)?[1].parse().ok()
        })
        .unwrap_or(1);
    lock(&OPENCODE_MAJOR).insert(path.to_string(), major);
    major
}

fn opencode(role: &Role, cwd: &str, exe: Option<&str>) -> Built {
    // OpenCode reads a whole config from its environment; the status plugin calls our hook.
    let m = mcp(exe);
    let mut config = json!({"plugin": [opencode_plugin()],
        "mcp": {"assieme": {"type": "local", "command": [m["command"], m["args"][0]], "enabled": true}}});
    if role.checkout == "read-only" {
        config["permission"] = json!({"edit": "deny"});
    }
    let test = test_for(role, Some(cwd));
    if let Some(Value::Object(mut perms)) = d2::opencode(role, cwd, test) {
        if role.checkout == "read-only" {
            perms.insert("edit".into(), json!("deny"));
        }
        config["permission"] = Value::Object(perms);
    }
    let mut a = strings(&["opencode"]);
    if let Some(m) = &role.model {
        a.extend(["-m".into(), m.clone()]);
    }
    let found = crate::setup::agent_path("opencode")
        .map_or_else(|| "opencode".to_string(), |p| p.to_string_lossy().into_owned());
    if opencode_major(&found) >= 2 {
        a.push("--standalone".into()); // one shared server on a fixed port otherwise
    }
    let hook = [asm_exe(exe), "hook".to_string()];
    let env = BTreeMap::from([
        ("OPENCODE_CONFIG_CONTENT".to_string(), config.to_string()),
        ("ASSIEME_HOOK".to_string(), json!(hook).to_string()),
    ]);
    (a, env)
}

const CURSOR_CLI: &str = ".cursor/cli.json";
const CURSOR_HOOKS: &str = ".cursor/hooks.json";
const GROK_HOOKS: &str = ".grok/hooks/assieme.json";
const MERGED: [&str; 5] = [".gemini/settings.json", CURSOR_HOOKS, ".cursor/mcp.json", ".agents/hooks.json", GROK_HOOKS];

fn empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.values().all(empty),
        _ => false,
    }
}

/// Take Assieme's entries back out of the settings files `merge` and `cursor_permissions` wrote into a folder
/// (step 30's Undo, for a folder brought over from another tool): its hooks, its `assieme` server and team key,
/// and its Cursor rules. The project's own entries stay; a file left with nothing in it was Assieme's alone and
/// goes.
pub fn unmerge(cwd: &str) {
    take_out(cwd, &MERGED);
    take_out(cwd, &[CURSOR_CLI]);
    let _ = std::fs::remove_file(Path::new(cwd).join(CURSOR_OURS));
}

fn take_out(cwd: &str, files: &[&str]) {
    for rel in files.iter().copied() {
        let path = Path::new(cwd).join(rel);
        let Ok(Some(mut data)) = read_json_object(&path) else { continue };
        data.remove("assieme");
        if let Some(Value::Object(servers)) = data.get_mut("mcpServers") {
            servers.remove("assieme");
        }
        if let Some(Value::Object(hooks)) = data.get_mut("hooks") {
            for entries in hooks.values_mut() {
                let kept: Vec<Value> =
                    entries.as_array().into_iter().flatten().filter(|e| !is_ours(e)).cloned().collect();
                *entries = Value::Array(kept);
            }
        }
        if rel == CURSOR_CLI {
            let ours = read_json_object(&Path::new(cwd).join(CURSOR_OURS)).ok().flatten().unwrap_or_default();
            if let Some(Value::Object(perms)) = data.get_mut("permissions") {
                for key in ["allow", "deny"] {
                    if let Some(list) = perms.get(key).and_then(Value::as_array) {
                        let mine = ours.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
                        let kept: Vec<Value> = list.iter().filter(|x| !mine.contains(x)).cloned().collect();
                        perms.insert(key.into(), Value::Array(kept));
                    }
                }
            }
        }
        for key in ["mcpServers", "hooks"] {
            if let Some(Value::Object(m)) = data.get_mut(key) {
                m.retain(|_, v| {
                    !matches!(v, Value::Null)
                        && !v.as_array().is_some_and(Vec::is_empty)
                        && v.as_object().is_none_or(|o| !o.is_empty())
                });
                if m.is_empty() {
                    data.remove(key);
                }
            }
        }
        if tracked(cwd, rel) {
            crate::worktree::run(cwd, &["update-index", "--no-skip-worktree", rel]);
            let was = crate::worktree::run(cwd, &["show", &format!("HEAD:{rel}")]);
            if serde_json::from_str::<Value>(&was.out).ok() == Some(Value::Object(data.clone())) {
                // nothing but ours had changed: the file goes back byte for byte
                crate::worktree::run(cwd, &["checkout", "--", rel]);
                continue;
            }
        } else if empty(&Value::Object(data.clone())) || data.keys().eq(["version"]) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        write_pretty(&path, &data);
    }
}

/// Our rules into the project's `.cursor/cli.json`, beside its own: last time's are taken out first (kept in a side
/// file), so a rule the person removed doesn't linger. Both files stay out of the agent's commits.
fn cursor_permissions(cwd: &str, ours: &Value) {
    let (path, side) = (Path::new(cwd).join(CURSOR_CLI), Path::new(cwd).join(CURSOR_OURS));
    let before = read_json_object(&side).ok().flatten().unwrap_or_default();
    let has = ["allow", "deny"].iter().any(|k| ours.get(*k).and_then(Value::as_array).is_some_and(|a| !a.is_empty()));
    if !has && before.is_empty() {
        return;
    }
    let Ok(found) = read_json_object(&path) else { return }; // not plain JSON: left alone
    let mut data = found.unwrap_or_default();
    if !data.get("permissions").is_none_or(Value::is_object) {
        return;
    }
    let perms = data.entry("permissions").or_insert_with(|| json!({}));
    for key in ["allow", "deny"] {
        let old: Vec<Value> = before.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let mut list: Vec<Value> = perms
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|x| !old.contains(x))
            .cloned()
            .collect();
        list.extend(ours.get(key).and_then(Value::as_array).cloned().unwrap_or_default());
        let mut seen: Vec<Value> = vec![];
        list.retain(|x| {
            if seen.contains(x) {
                false
            } else {
                seen.push(x.clone());
                true
            }
        });
        perms[key] = Value::Array(list);
    }
    let was_tracked = tracked(cwd, CURSOR_CLI);
    write_pretty(&path, &data);
    let _ = std::fs::write(&side, ours.to_string());
    crate::worktree::exclude(cwd, &format!("/{CURSOR_OURS}"));
    if was_tracked {
        crate::worktree::run(cwd, &["update-index", "--skip-worktree", CURSOR_CLI]);
    } else {
        crate::worktree::exclude(cwd, &format!("/{CURSOR_CLI}"));
    }
}

/// The team tools beside the project's own servers in `.cursor/mcp.json`, which the Cursor CLI and Grok Build both read,
/// without the servers turned off for this agent. Returns the file's data as it was with Assieme's entry.
fn cursor_servers(role: &Role, cwd: &str, exe: Option<&str>, passed: &[&str]) -> Option<Map<String, Value>> {
    // Cursor hands MCP servers none of the terminal's variables: these say which agent this is (as Codex's env_vars).
    let env: Map<String, Value> = passed.iter().map(|n| (n.to_string(), json!(format!("${{env:{n}}}")))).collect();
    let mut server = mcp(exe);
    server["env"] = Value::Object(env);
    let ours = json!({"mcpServers": {"assieme": server}});
    let mcp_data = merge(cwd, ".cursor/mcp.json", ours.as_object().expect("an object"));
    if let Some(mut data) = mcp_data.clone().filter(|_| own(role)) {
        // its own copy only: shared-folder servers are locked
        let off = off_of(&limits(role, Some(cwd)), "server");
        let before: BTreeSet<String> =
            data["mcpServers"].as_object().into_iter().flatten().map(|(k, _)| k.clone()).collect();
        if let Some(Value::Object(servers)) = data.get_mut("mcpServers") {
            for (n, v) in committed(cwd, ".cursor/mcp.json", &["mcpServers"]).as_object().into_iter().flatten() {
                // one turned back on returns
                if !servers.contains_key(n) && !off.contains(n) {
                    servers.insert(n.clone(), v.clone());
                }
            }
            for n in &off {
                servers.remove(n);
            }
            let now: BTreeSet<String> = servers.keys().cloned().collect();
            if now != before {
                // the file is already kept out of git by `merge`
                write_pretty(&Path::new(cwd).join(".cursor/mcp.json"), &data);
            }
        }
    }
    mcp_data
}

/// Grok Build 2, measured with 2.0.25. It tells the terminal itself whether it works, asks or is idle, so its hooks only
/// tell the brain. `default` asks the person about whatever its level leaves open; it starts in auto-review otherwise.
fn grok(role: &Role, cwd: &str, trusted: bool) -> Built {
    let events = ["SessionStart", "UserPromptSubmit", "Stop", "StopFailure", "Notification"];
    let hooks: Map<String, Value> = events.iter().map(|e| (e.to_string(), hook_entry("event", None))).collect();
    merge(cwd, GROK_HOOKS, json!({ "hooks": hooks }).as_object().expect("an object"));
    // what the Cursor CLI left in this folder: Grok Build reports its hooks as errors and obeys its deny rules
    if read_json_object(&Path::new(cwd).join(CURSOR_HOOKS)).ok().flatten().is_some_and(|d| is_ours(&Value::Object(d))) {
        take_out(cwd, &[CURSOR_HOOKS]);
    }
    cursor_permissions(cwd, &json!({}));
    // an unset variable would arrive as the text "${env:NAME}"; the terminal has this process's ASM_SESSION and state
    let set = |n: &&str| *n == "ASM_TERMINAL_ID" || std::env::var_os(n).is_some_and(|v| !v.is_empty());
    let passed: Vec<&str> = PASSED_VARS.into_iter().filter(|n| *n != "ASSIEME_BRIDGE" && set(n)).collect();
    cursor_servers(role, cwd, None, &passed);
    let mut a = strings(&["cursor-agent"]); // `setup::agent_path` finds Grok Build under either name
    if trusted {
        a.push("--trust".into());
    }
    a.extend(strings(&["--permission-mode", "default"]));
    let (allow, deny) = d2::grok(role, cwd, test_for(role, Some(cwd)));
    a.extend(allow.into_iter().flat_map(|r| ["--allow".to_string(), r]));
    a.extend(deny.into_iter().flat_map(|r| ["--deny".to_string(), r]));
    if let Some(m) = &role.model {
        a.extend(["--model".into(), m.clone()]);
    }
    if let Some(r) = resume(role) {
        a.extend(["--resume".into(), r]);
    } else if role.cont {
        a.push("--continue".into());
    }
    // its own service: a shared one could have been started outside this agent's sandbox
    (a, BTreeMap::from([(GROK_ALONE.0.to_string(), GROK_ALONE.1.to_string())]))
}

/// Set for every Grok Build agent, and for no other: what tells it from the Cursor CLI in a terminal's command.
pub const GROK_ALONE: (&str, &str) = ("GROK_SHARED_DAEMON", "0");

fn cursor(role: &Role, cwd: &str, exe: Option<&str>, trusted: bool) -> Built {
    // Cursor reads hooks and MCP servers only from files, so they go in the agent's own folder.
    let hook = |s: &str| json!([{"command": hook_command(s, exe)}]);
    let obj = |v: Value| v.as_object().cloned().unwrap_or_default();
    merge(
        cwd,
        CURSOR_HOOKS,
        &obj(json!({"version": 1, "hooks": {
        "sessionStart": hook("idle"), "beforeSubmitPrompt": hook("working"), "stop": hook("idle")}})),
    );
    let mcp_data = cursor_servers(role, cwd, exe, &PASSED_VARS);
    let test = test_for(role, Some(cwd));
    let mut ours = d2::cursor(role, cwd, test).unwrap_or_else(|| json!({"allow": [], "deny": []}));
    let mut allow = vec![json!("Mcp(assieme:*)")]; // its own team's tools: asking about each would defeat them
    allow.extend(ours["allow"].as_array().cloned().unwrap_or_default());
    ours["allow"] = Value::Array(allow);
    cursor_permissions(cwd, &ours);
    // Approving MCP servers approves them all: only when Assieme's is the only one there.
    let alone = mcp_data
        .is_some_and(|d| d["mcpServers"].as_object().is_some_and(|m| m.len() == 1 && m.contains_key("assieme")));
    let mut a = strings(&["cursor-agent"]);
    if alone {
        a.push("--approve-mcps".into());
    }
    if trusted {
        a.push("--trust".into());
    }
    if let Some(m) = &role.model {
        a.extend(["--model".into(), m.clone()]);
    }
    if role.checkout == "read-only" {
        a.extend(strings(&["--mode", "plan"]));
    }
    (a, BTreeMap::new())
}

const AGY_SERVER: &str = "assieme_assieme";

fn antigravity(role: &Role, cwd: &str, exe: Option<&str>, trusted: bool) -> Built {
    // Hooks from the agent's own folder (`.agents/hooks.json`); its level, the person's rules and a trusted folder
    // in settings for this session only, never saved. Its team tools come from Assieme's plugin (`antigravity`).
    let hook = |s: &str| json!([{"type": "command", "command": hook_command(s, exe)}]);
    merge(
        cwd,
        ".agents/hooks.json",
        json!({"assieme": {"SessionStart": hook("idle"), "PreInvocation": hook("working"), "Stop": hook("idle")}})
            .as_object()
            .expect("an object"),
    );
    let mut session = json!({"toolPermission": "request-review", "showFeedbackSurvey": false}); // anything not named asks
    let test = test_for(role, Some(cwd));
    let mut perms = d2::antigravity(role, cwd, test).unwrap_or_else(|| json!({"allow": []}));
    // Its own team's tools, as for Claude Code: asking the person about each message would defeat them. The plugin's
    // server is named "<plugin>_<server>".
    let mut allow = vec![json!(format!("mcp({AGY_SERVER}/*)"))];
    allow.extend(perms["allow"].as_array().cloned().unwrap_or_default());
    perms["allow"] = Value::Array(allow);
    session["permissions"] = perms;
    if role.level.is_some() {
        session["agentMode"] = json!(""); // not the person's auto mode: anything a rule doesn't name asks them
    }
    if trusted {
        session["trustedWorkspaces"] = json!([cwd]);
    }
    let mut a = vec!["agy".to_string(), "--settings".to_string(), session.to_string()];
    if let Some(m) = &role.model {
        a.extend(["--model".into(), m.clone()]);
    }
    if let Some(e) = &role.effort {
        a.extend(["--effort".into(), e.clone()]);
    }
    if role.checkout == "read-only" || role.level.as_deref() == Some("read-only") {
        a.extend(strings(&["--mode", "plan"]));
    }
    (a, BTreeMap::new())
}

/// An empty prefix matches every remote; pushes go to a git-remote helper (quiet.install writes it) that refuses.
/// Fetch is untouched.
pub const BLOCK_PUSH: [(&str, &str); 3] = [
    ("GIT_CONFIG_COUNT", "1"),
    ("GIT_CONFIG_KEY_0", "url.assieme-push-blocked://.pushInsteadOf"),
    ("GIT_CONFIG_VALUE_0", ""),
];

/// Cargo's own default is every core, for each agent.
pub const RUST_JOBS: (&str, &str) = ("CARGO_BUILD_JOBS", "4");

/// Tools whose own default is every core, and whose variable gives way to a number on the command line: `pytest -n auto`
/// and Go. Codex did not leave cores free when it was told to (26 December 2026). Vitest, nextest, CMake and `cargo test`
/// are left out: their variable also replaces a lower number the project's settings chose, or makes a serial build
/// parallel.
const ALL_CORES: [&str; 2] = ["PYTEST_XDIST_AUTO_NUM_WORKERS", "GOMAXPROCS"];

/// [`ALL_CORES`] with two cores left free, on a Mac: a remote Linux machine's own limits are in its environment, which
/// these would replace.
pub fn core_limits() -> impl Iterator<Item = (String, String)> {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let here = ALL_CORES.into_iter().filter(|_| cfg!(target_os = "macos"));
    here.map(move |k| (k.to_string(), cores.saturating_sub(2).max(1).to_string()))
}

const UNKNOWN_GROK: &str = "Assieme does not recognise the installed version of Grok Build, so it cannot guarantee this \
     agent's permissions and did not start it. Assieme works with Grok Build 2 and with the older Cursor CLI.";

/// The command line. The agent is started by full path, so the PATH the person's shell has isn't relied on.
/// `cwd`: the agent's folder, for its permissions' paths and for the kinds that read their settings from files.
/// A container role runs inside `docker run`; `terminal` names the container, `bridge` is the port its team tools
/// reach the brain on. `trusted`: the person said yes to this project, for the kinds in ASKS_TRUST.
/// Every role without Full control is kept from pushing, and each builds Rust with [`RUST_JOBS`]. On this Mac each also
/// gets [`core_limits`]; a container has its own number of cores.
pub fn argv(
    role: &Role,
    cwd: Option<&str>,
    terminal: Option<&str>,
    bridge: Option<&str>,
    trusted: bool,
) -> Result<Vec<String>, BrainError> {
    let here;
    let cwd = match cwd {
        Some(c) => c,
        None if ASKS_TRUST.contains(&role.agent.as_str()) => {
            // they write settings files: never into whatever folder this process is in
            return Err(BrainError::new(format!("{} needs the agent's own folder.", name_of(&role.agent))));
        }
        None => {
            here = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            &here
        }
    };
    let block = BLOCK_PUSH.into_iter().filter(|_| !d2::full(role));
    let mut base: BTreeMap<String, String> =
        block.into_iter().chain([RUST_JOBS]).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    if !role.container {
        base.extend(core_limits());
    }
    let build = |exe: Option<&str>| -> Result<Built, BrainError> {
        Ok(match role.agent.as_str() {
            "claude" => (claude(role, Some(cwd), exe), BTreeMap::new()),
            "codex" => (codex(role, exe, Some(cwd)), BTreeMap::new()),
            "gemini" => gemini(role, cwd, exe, trusted),
            "opencode" => opencode(role, cwd, exe),
            // a container's image has the Cursor CLI; without either program the start fails as for any other
            "cursor" => match crate::setup::agent_path("cursor-agent").filter(|_| !role.container) {
                Some(p) => match crate::setup::cursor_program(&p) {
                    Some(crate::setup::Cursor::Grok) => grok(role, cwd, trusted),
                    Some(crate::setup::Cursor::Old) => cursor(role, cwd, exe, trusted),
                    None => return Err(BrainError::new(UNKNOWN_GROK)),
                },
                None => cursor(role, cwd, exe, trusted),
            },
            "antigravity" => antigravity(role, cwd, exe, trusted),
            other => return Err(BrainError::new(format!("Unknown agent {other:?}."))),
        })
    };
    if role.container {
        let (a, extra) = build(Some("asm"))?;
        let env: BTreeMap<String, String> = base.into_iter().chain(extra).collect();
        return Ok(d2::container_run_argv(role, &a, &env, cwd, terminal.unwrap_or(&role.name), bridge));
    }
    let (mut a, extra) = build(None)?;
    if let Some(found) = crate::setup::agent_path(&a[0]) {
        a[0] = found.to_string_lossy().into_owned();
    }
    let mut env: BTreeMap<String, String> = base.into_iter().chain(extra).collect();
    if Path::new(&a[0]).is_absolute() {
        // An npm-installed agent is a `#!/usr/bin/env node` script whose node sits beside it, and the core may be
        // older than this brain, with a shorter PATH. Quiet send's folder stays first, as the core sets it.
        // quiet send's folder, `quiet::shim_dir()`: the state folder's `bin`
        let shim = crate::quiet::state_dir().join("bin").to_string_lossy().into_owned();
        let folder = Path::new(&a[0]).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let current = std::env::var("PATH").unwrap_or_default();
        let rest = current.split(':').filter(|p| !p.is_empty() && *p != shim && *p != folder);
        env.insert(
            "PATH".into(),
            [shim.as_str(), folder.as_str()].into_iter().chain(rest).collect::<Vec<_>>().join(":"),
        );
    }
    if env.contains_key(GROK_ALONE.0) && d2::read_only(role) {
        if !cfg!(target_os = "macos") {
            return Err(BrainError::new("Grok Build runs read only on a Mac only, where macOS keeps it from writing."));
        }
        let (profile, tests) = d2::grok_read_only(cwd);
        env.extend(tests);
        a.splice(0..0, ["/usr/bin/sandbox-exec".to_string(), "-p".to_string(), profile]);
    }
    if env.is_empty() {
        return Ok(a);
    }
    let mut out = vec!["/usr/bin/env".to_string()];
    out.extend(env.iter().map(|(k, v)| format!("{k}={v}")));
    out.extend(a);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worktree::run;

    #[cfg(target_os = "macos")]
    #[test]
    fn an_agent_on_this_mac_leaves_two_cores_free() {
        let _env = crate::util::lock(&crate::testkit::ENV);
        let free = std::thread::available_parallelism().unwrap().get().saturating_sub(2).max(1);
        for (container, limited) in [(false, true), (true, false)] {
            let role = Role { container, ..Role::new("builder", "codex") };
            let got = argv(&role, Some("/w"), None, None, true).unwrap().join(" ");
            for name in ALL_CORES {
                assert_eq!(got.contains(&format!("{name}={free} ")), limited, "container {container}: {got}");
                assert!(limited || !got.contains(name), "{got}");
            }
        }
    }

    #[test]
    fn every_agent_starts_with_a_limit_on_rust_build_jobs_and_only_full_control_can_push() {
        let _env = crate::util::lock(&crate::testkit::ENV);
        for (level, blocked) in [(None, true), (Some("trusted"), true), (Some(d2::FULL), false)] {
            for container in [false, true] {
                let role = Role { level: level.map(String::from), container, ..Role::new("builder", "claude") };
                let got = argv(&role, Some("/w"), None, None, true).unwrap().join(" ");
                assert!(got.contains("CARGO_BUILD_JOBS=4"), "{got}");
                assert_eq!(got.contains("GIT_CONFIG_KEY_0=url.assieme-push-blocked"), blocked, "{level:?}: {got}");
            }
        }
    }

    /// Row 55: a Codex plugin turned off for an agent (its computer use, say) is off for that run only. Codex splits
    /// `-c` keys on dots, so the plugin id goes in bare, as `codex mcp list` showed works.
    #[test]
    fn codex_turns_off_servers_and_plugins_for_one_run() {
        let off: BTreeSet<String> =
            ["plugin:unified-computer-use@openai-bundled", "server:node_repl", "skill:x"].map(String::from).into();
        assert_eq!(
            codex_off(&off),
            strings(&[
                "-c",
                "mcp_servers.node_repl.enabled=false",
                "-c",
                "plugins.unified-computer-use@openai-bundled.enabled=false",
            ])
        );
    }

    #[test]
    fn codex_hook_trust_matches_what_codex_0_169_and_0_174_accept() {
        // Taken from a codex-cli 0.169.0 run that skipped "Hooks need review" for this hook (and showed it for "SessionStart").
        let want = "sha256:696abd07fc74736ff2d809abef82925e1ea697cd2e547d73317c677b0d407441";
        assert_eq!(codex_hook_hash("session_start", "true"), want);
        // codex-cli 0.174.0 with all nine hooks of `asm` at /usr/bin/true: 3 hooks to review (the person's own plugin's),
        // 12 without hooks.state. Its identity gained onFailure and additionalContextLimit, both left out when unset.
        let want = "sha256:40900121fa32eee0e5ae94d1e325a45c3dcde2dceb23223d92c06a775bdbe327";
        assert_eq!(codex_hook_hash("session_start", "/usr/bin/true hook idle"), want);
        let a = codex(&Role::default(), None, None).join(" ");
        assert!(a.contains("\"/<session-flags>/config.toml:session_start:0:0\"={trusted_hash="), "{a}");
    }

    #[test]
    fn team_agents_start_in_auto_mode_and_only_asking_ones_send_permissions_to_the_person() {
        for level in [None, Some("safe"), Some("trusted"), Some("read-only"), Some(d2::FULL)] {
            let role = Role { level: level.map(String::from), ..Role::new("b", "claude") };
            let a = claude(&role, None, Some("asm")).join(" ");
            assert!(a.contains("--permission-mode auto") && !a.contains("--permission-mode default"), "{level:?}: {a}");
            let role = Role { level: level.map(String::from), ..Role::new("b", "codex") };
            let c = codex(&role, Some("asm"), None).join(" ");
            assert!(c.contains("approvals_reviewer=\"auto_review\"") && c.contains("approval_policy=\"on-request\""));
        }
        let asks = Role { level: Some("safe".into()), ask: true, ..Role::new("b", "claude") };
        assert!(claude(&asks, None, Some("asm")).join(" ").contains("--permission-mode default"));
        let asks = Role { ask: true, ..Role::new("b", "codex") };
        assert!(codex(&asks, Some("asm"), None).join(" ").contains("approvals_reviewer=\"user\""));
    }

    #[test]
    fn a_codex_escalation_its_auto_reviewer_answers_is_not_a_question_for_the_person() {
        let hook = |role: &Role| {
            let a = codex(role, Some("asm"), None);
            a.into_iter().find(|x| x.starts_with("hooks.PermissionRequest=")).unwrap()
        };
        assert!(hook(&Role::new("b", "codex")).contains("asm hook event"));
        assert!(hook(&Role { ask: true, ..Role::new("b", "codex") }).contains("asm hook blocked"));
    }

    #[test]
    fn claude_gets_every_ladder_hook() {
        let a = claude(&Role::new("b", "claude"), None, Some("asm"));
        let at = a.iter().position(|x| x == "--settings").unwrap();
        let settings: Value = serde_json::from_str(&a[at + 1]).unwrap();
        let events: Vec<&str> = settings["hooks"].as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(events, HOOKS.map(|(e, _)| e));
        assert_eq!(events.len(), 9);
        assert_eq!(settings["hooks"]["StopFailure"][0]["hooks"][0]["command"], "asm hook idle");
        assert_eq!(settings["hooks"]["Stop"][0]["hooks"][0]["command"], "asm hook idle");
    }

    /// Loaded late, their first calls had guessed field names and were refused (real runs, 23 December 2026).
    #[test]
    fn claude_sees_the_team_tools_from_the_start() {
        let a = claude(&Role::new("b", "claude"), None, Some("asm"));
        let at = a.iter().position(|x| x == "--mcp-config").unwrap();
        let config: Value = serde_json::from_str(&a[at + 1]).unwrap();
        let want = json!({"mcpServers": {"assieme": {"command": "asm", "args": ["mcp"], "alwaysLoad": true}}});
        assert_eq!(config, want);
    }

    #[test]
    fn claude_gets_its_lines_again_after_making_room() {
        let mut role = Role::new("b", "claude");
        for level in [None, Some("read-only")] {
            role.level = level.map(String::from);
            let a = claude(&role, None, Some("asm"));
            let at = a.iter().position(|x| x == "--settings").unwrap();
            let settings: Value = serde_json::from_str(&a[at + 1]).unwrap();
            let last = settings["hooks"]["SessionStart"].as_array().unwrap().last().unwrap();
            let hook = json!({"type": "command", "command": "asm hook lines", "timeout": 5});
            assert_eq!(last, &json!({"matcher": "compact", "hooks": [hook]}), "{level:?}");
            assert!(is_ours(last));
        }
        assert!(!codex(&Role::new("b", "codex"), Some("asm"), None).join(" ").contains("hook lines"));
    }

    #[test]
    fn codex_sees_the_team_tools_from_the_start() {
        let a = codex(&Role::new("b", "codex"), Some("asm"), None);
        assert!(a.contains(&r#"mcp_servers.assieme.omit_tools_from=["deferred"]"#.into()), "{a:?}");
    }

    #[test]
    fn codex_gets_and_trusts_every_ladder_hook() {
        let a = codex(&Role::new("b", "codex"), Some("asm"), None);
        assert!(
            a.contains(&r#"hooks.PostModelRequest=[{hooks=[{type="command",command="asm hook event"}]}]"#.into()),
            "{a:?}"
        );
        let state = a.iter().find(|x| x.starts_with("hooks.state=")).unwrap();
        assert_eq!(state.matches("trusted_hash=").count(), 9, "{state}");
        for (label, command) in [
            ("post_model_request", "asm hook event"),
            ("session_start", "asm hook idle"),
            ("pre_tool_use", "asm hook gate codex"),
        ] {
            let entry = format!(
                r#""/<session-flags>/config.toml:{label}:0:0"={{trusted_hash="{}"}}"#,
                codex_hook_hash(label, command)
            );
            assert!(state.contains(&entry), "{entry} in {state}");
        }
    }

    #[test]
    fn claude_runs_the_gate_on_every_tool_call() {
        let a = claude(&Role::new("b", "claude"), None, Some("asm"));
        let at = a.iter().position(|x| x == "--settings").unwrap();
        let settings: Value = serde_json::from_str(&a[at + 1]).unwrap();
        let pre = &settings["hooks"]["PreToolUse"];
        assert_eq!(pre, &json!([{"hooks": [{"type": "command", "command": "asm hook gate claude"}]}]), "no matcher");
        for (level, command) in [("safe", "asm hook gate claude no-push"), ("full", "asm hook gate claude")] {
            let a = claude(&Role { level: Some(level.into()), ..Role::new("b", "claude") }, None, Some("asm"));
            let settings: Value =
                serde_json::from_str(&a[a.iter().position(|x| x == "--settings").unwrap() + 1]).unwrap();
            assert_eq!(settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"], command, "{level}");
        }
        // no entry of Assieme's sets an option that blocks the call when the hook fails
        for (_, list) in settings["hooks"].as_object().unwrap() {
            for h in list[0]["hooks"].as_array().unwrap() {
                assert_eq!(h.as_object().unwrap().keys().collect::<Vec<_>>(), ["type", "command"], "{h}");
            }
        }
        let c = codex(&Role::new("b", "codex"), Some("asm"), None);
        assert!(c.contains(&r#"hooks.PreToolUse=[{hooks=[{type="command",command="asm hook gate codex"}]}]"#.into()));
    }

    #[test]
    fn an_event_hook_is_ours() {
        assert!(is_ours(&json!({"command": "/A/asm hook gate claude"})));
        assert!(is_ours(&json!({"command": "/A/asm hook event"})));
        assert!(!is_ours(&json!({"command": "/A/asm hook eventually"})));
    }

    /// Its shell could still write files when only its edit tools were off (`touch probe.txt`, 22 December 2026).
    #[test]
    fn a_read_only_claude_agent_cannot_write_from_the_shell() {
        let (_d, p) = repo();
        let copy = format!("{p}/.assieme/worktrees/r");
        assert!(run(&p, &["worktree", "add", "-q", "--detach", &copy]).ok);
        let settings = |role: &Role| -> Value {
            let a = claude(role, Some(&copy), None);
            let at = a.iter().position(|x| x == "--settings").unwrap();
            serde_json::from_str(&a[at + 1]).unwrap()
        };
        let exports = |s: &Value| -> String {
            let all = s["hooks"]["SessionStart"].as_array().unwrap().iter();
            let mut commands = all.filter_map(|e| e["hooks"][0]["command"].as_str());
            commands.find(|c| c.contains("export ")).unwrap_or("").to_string()
        };
        let role = |level: Option<&str>, checkout: &str| Role {
            level: level.map(String::from),
            checkout: checkout.into(),
            ..Role::new("r", "claude")
        };
        for (level, checkout) in [(Some("read-only"), "read-only"), (Some("read-only"), "branch"), (None, "read-only")]
        {
            let s = settings(&role(level, checkout));
            let sandbox = &s["sandbox"];
            assert_eq!(sandbox["enabled"], true, "{level:?} {checkout}");
            assert_eq!(sandbox["failIfUnavailable"], true, "never runs without it");
            assert_eq!(sandbox["allowUnsandboxedCommands"], false, "no retry outside it");
            assert_eq!(sandbox["filesystem"]["denyWrite"], json!([copy, format!("{p}/.git")]));
            // its tests still run: their build output goes to a folder outside the project
            let scratch = sandbox["filesystem"]["allowWrite"][0].as_str().unwrap();
            assert!(!scratch.starts_with(&p) && Path::new(scratch).is_dir(), "the sandbox can't create it: {scratch}");
            // Vite writes its settings there before Vitest runs a test, and a copy uses the project's node_modules
            assert_eq!(sandbox["filesystem"]["allowWrite"][1], json!(format!("{p}/node_modules/.vite-temp")));
            for name in ["CARGO_TARGET_DIR", "GOCACHE", "UV_CACHE_DIR", "UV_PROJECT_ENVIRONMENT"] {
                assert!(exports(&s).contains(&format!("export {name}={scratch}/")), "{name}: {}", exports(&s));
            }
            assert!(s["env"].is_null(), "`env` would reach the person's own MCP servers, which uv may run");
        }
        for level in [None, Some("safe"), Some("trusted")] {
            let s = settings(&role(level, "branch"));
            assert!(s["sandbox"].is_null() && exports(&s).is_empty(), "{level:?}");
        }
        // in a container Docker holds it (`container::run_argv`)
        let boxed = settings(&Role { container: true, ..role(Some("read-only"), "read-only") });
        assert!(boxed["sandbox"].is_null() && exports(&boxed).contains("export CARGO_TARGET_DIR=/tmp/"));
    }

    fn repo() -> (tempfile::TempDir, String) {
        let d = tempfile::tempdir().unwrap();
        let p = std::fs::canonicalize(d.path()).unwrap().to_string_lossy().into_owned();
        for a in
            [vec!["init", "-q", "-b", "main"], vec!["config", "user.name", "T"], vec!["config", "user.email", "t@t"]]
        {
            assert!(run(&p, &a).ok);
        }
        std::fs::write(format!("{p}/f"), "x").unwrap();
        assert!(run(&p, &["add", "."]).ok && run(&p, &["commit", "-q", "-m", "x"]).ok);
        (d, p)
    }

    fn read(p: &str, rel: &str) -> Value {
        serde_json::from_str(&std::fs::read_to_string(format!("{p}/{rel}")).unwrap()).unwrap()
    }

    #[test]
    fn our_entries_replace_ours_and_leave_the_projects_own_and_come_out_again() {
        let (_d, p) = repo();
        std::fs::create_dir_all(format!("{p}/.gemini")).unwrap();
        let theirs = r#"{"theme":"dark","hooks":{"AfterAgent":[{"hooks":[{"command":"mine.sh"}]},{"hooks":[{"command":"/old/asm hook idle"}]}]}}"#;
        std::fs::write(format!("{p}/.gemini/settings.json"), theirs).unwrap();
        let ours = || json!({"hooks": {"AfterAgent": hook_entry("idle", Some("asm"))}, "mcpServers": {"assieme": mcp(Some("asm"))}});
        merge(&p, ".gemini/settings.json", ours().as_object().unwrap());
        merge(&p, ".gemini/settings.json", ours().as_object().unwrap());
        let after: Vec<Value> = read(&p, ".gemini/settings.json")["hooks"]["AfterAgent"].as_array().unwrap().clone();
        assert_eq!(after.len(), 2, "ours replaced, never doubled: {after:?}");
        merge(
            &p,
            ".cursor/hooks.json",
            json!({"version": 1, "hooks": {"stop": [{"command": hook_command("idle", None)}]}}).as_object().unwrap(),
        );
        unmerge(&p);
        assert_eq!(
            read(&p, ".gemini/settings.json")["hooks"]["AfterAgent"],
            json!([{"hooks": [{"command": "mine.sh"}]}])
        );
        assert!(
            !Path::new(&format!("{p}/.cursor/hooks.json")).exists()
                && !Path::new(&format!("{p}/.cursor/cli.json")).exists()
        );
    }

    #[test]
    fn a_tracked_settings_file_goes_back_byte_for_byte() {
        let (_d, p) = repo();
        std::fs::create_dir_all(format!("{p}/.gemini")).unwrap();
        let original = "{\"theme\":   \"dark\"}\n";
        std::fs::write(format!("{p}/.gemini/settings.json"), original).unwrap();
        assert!(run(&p, &["add", "."]).ok && run(&p, &["commit", "-q", "-m", "s"]).ok);
        merge(&p, ".gemini/settings.json", json!({"mcpServers": {"assieme": mcp(None)}}).as_object().unwrap());
        assert!(run(&p, &["status", "--porcelain"]).out.is_empty(), "skip-worktree hides our edit");
        unmerge(&p);
        assert_eq!(std::fs::read_to_string(format!("{p}/.gemini/settings.json")).unwrap(), original);
        assert!(run(&p, &["status", "--porcelain"]).out.is_empty());
    }

    fn status_line(role: &Role, cwd: &Path) -> Value {
        let a = claude(role, cwd.to_str(), Some("asm"));
        serde_json::from_str::<Value>(&a[a.iter().position(|x| x == "--settings").unwrap() + 1]).unwrap()["statusLine"]
            .clone()
    }

    #[test]
    fn a_claude_agent_reports_its_plan() {
        let _env = lock(&crate::testkit::ENV);
        let t = crate::testkit::Temp::new();
        // SAFETY: under ENV
        unsafe { std::env::set_var("HOME", &t.0) };
        let role = Role::new("b", "claude");
        assert_eq!(status_line(&role, &t.0), json!({"type": "command", "command": "asm hook usage"}));
        let boxed = Role { container: true, ..Role::new("b", "claude") };
        assert_eq!(status_line(&boxed, &t.0), Value::Null, "no brain to tell inside a container");
    }

    #[test]
    fn the_persons_own_status_line_stays() {
        let _env = lock(&crate::testkit::ENV);
        let t = crate::testkit::Temp::new();
        // SAFETY: under ENV
        unsafe { std::env::set_var("HOME", t.0.join("home")) };
        let cwd = t.0.join("proj");
        let put = |file: &Path, line: Value| {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, json!({"model": "opus", "statusLine": line}).to_string()).unwrap();
        };
        let role = Role::new("b", "claude");
        let line = |command: &str| json!({"type": "command", "command": command, "padding": 2, "refreshInterval": 5});
        let now = |own: &str| {
            let got = status_line(&role, &cwd);
            assert_eq!((&got["padding"], &got["refreshInterval"]), (&json!(2), &json!(5)), "{got}");
            let words = shlex::split(got["command"].as_str().unwrap()).unwrap();
            assert_eq!(words, ["asm", "hook", "usage", "--then", own]);
        };
        let users = t.0.join("home/.claude/settings.json");
        put(&users, line("jq -r '.model.display_name' | sed \"s/x/y/\""));
        now("jq -r '.model.display_name' | sed \"s/x/y/\"");
        put(&cwd.join(".claude/settings.json"), line("echo project"));
        now("echo project");
        put(&cwd.join(".claude/settings.local.json"), line("echo mine"));
        now("echo mine");
        let kept: Value = serde_json::from_slice(&std::fs::read(&users).unwrap()).unwrap();
        assert_eq!(kept["statusLine"]["command"], "jq -r '.model.display_name' | sed \"s/x/y/\"", "never written to");
    }

    /// A folder with programs that print `version`, first on PATH: what `argv` finds instead of the Mac's own.
    fn programs(all: &[(&str, &str)]) -> crate::testkit::Temp {
        use std::os::unix::fs::PermissionsExt;
        let t = crate::testkit::Temp::new();
        for (name, version) in all {
            let file = t.0.join(name);
            std::fs::write(&file, format!("#!/bin/sh\necho '{version}'\n")).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!("{}:/usr/bin:/bin", t.0.display());
        // SAFETY: callers hold ENV
        unsafe { std::env::set_var("PATH", path) };
        // SAFETY: as above
        unsafe { std::env::set_var("HOME", &t.0) };
        t
    }

    const GROK: &str = "grok 2.0.25 (0a1b2c3) [unified]";
    const OLD_CURSOR: &str = "2026.11.11-b912975";

    fn start(role: &Role, cwd: &str) -> Result<Vec<String>, BrainError> {
        argv(role, Some(cwd), Some("t1"), None, true)
    }

    fn after<'a>(a: &'a [String], flag: &str) -> Vec<&'a str> {
        a.windows(2).filter(|w| w[0] == flag).map(|w| w[1].as_str()).collect()
    }

    #[test]
    fn grok_build_starts_with_its_levels_rules_and_asks_about_the_rest() {
        let _env = lock(&crate::testkit::ENV);
        let t = programs(&[("grok", GROK), ("cursor-agent", OLD_CURSOR)]);
        let (_d, p) = repo();
        let role = |level: &str| Role { level: Some(level.into()), ..Role::new("b", "cursor") };
        let a = start(&role("safe"), &p).unwrap();
        assert!(a.contains(&t.0.join("grok").to_string_lossy().into_owned()), "Grok Build comes first: {a:?}");
        assert_eq!(after(&a, "--permission-mode"), ["default"], "it starts in auto-review otherwise");
        assert!(a.contains(&"--trust".to_string()) && a.contains(&"GROK_SHARED_DAEMON=0".to_string()));
        assert!(after(&a, "--allow").contains(&"MCPTool(assieme__*)"));
        assert!(after(&a, "--allow").contains(&format!("Edit({p}/**)").as_str()));
        for rule in ["Bash(git push:*)", "Bash(npm install:*)", "Bash(curl:*)", "WebFetch", "Read(~/.ssh/**)"] {
            assert!(after(&a, "--deny").contains(&rule), "{rule}");
        }
        let a = start(&role("trusted"), &p).unwrap();
        assert!(after(&a, "--allow").contains(&"WebFetch") && after(&a, "--allow").contains(&"Bash(npm install:*)"));
        assert!(after(&a, "--deny").contains(&"Bash(git push:*)") && !after(&a, "--deny").contains(&"WebFetch"));
        assert!(!a.contains(&"/usr/bin/sandbox-exec".to_string()), "only a read-only agent is held by macOS");
        let back = Role { resume: Some("c1fad17f".into()), ..role("safe") };
        assert_eq!(after(&start(&back, &p).unwrap(), "--resume"), ["c1fad17f"]);
        let back = Role { cont: true, ..role("safe") };
        assert!(start(&back, &p).unwrap().contains(&"--continue".to_string()));
    }

    #[test]
    fn grok_build_gets_its_hooks_and_team_tools_and_the_old_clis_go() {
        let _env = lock(&crate::testkit::ENV);
        // SAFETY: under ENV
        unsafe { std::env::remove_var("ASM_SESSION") };
        let _t = programs(&[("cursor-agent", OLD_CURSOR)]);
        let (_d, p) = repo();
        let role = Role { level: Some("safe".into()), ..Role::new("b", "cursor") };
        let old = start(&role, &p).unwrap();
        assert!(!old.contains(&"--permission-mode".to_string()), "the old CLI starts as before: {old:?}");
        assert!(Path::new(&format!("{p}/.cursor/hooks.json")).exists());
        let _t = programs(&[("grok", GROK)]);
        start(&role, &p).unwrap();
        assert!(!Path::new(&format!("{p}/.cursor/hooks.json")).exists(), "Grok Build reports these as errors");
        assert!(!read(&p, ".cursor/cli.json").to_string().contains("Shell("), "the old rules don't linger");
        let hooks = read(&p, ".grok/hooks/assieme.json")["hooks"].clone();
        for event in ["SessionStart", "UserPromptSubmit", "Stop", "StopFailure", "Notification"] {
            let command = hooks[event][0]["hooks"][0]["command"].as_str().unwrap_or("");
            assert!(command.ends_with(" hook event"), "Grok Build reports its own state: {event}: {command}");
        }
        // an unset variable would arrive as the text "${env:NAME}"
        let env = read(&p, ".cursor/mcp.json")["mcpServers"]["assieme"]["env"].clone();
        assert_eq!(env["ASM_TERMINAL_ID"], "${env:ASM_TERMINAL_ID}");
        assert!(env["ASSIEME_BRIDGE"].is_null() && env["ASM_SESSION"].is_null(), "{env}");
        assert!(run(&p, &["status", "--porcelain"]).out.is_empty(), "kept out of the agent's commits");
        unmerge(&p);
        assert!(!Path::new(&format!("{p}/.grok/hooks/assieme.json")).exists());
    }

    #[test]
    fn an_unknown_version_is_not_started() {
        let _env = lock(&crate::testkit::ENV);
        let (_d, p) = repo();
        let role = Role { level: Some("safe".into()), ..Role::new("b", "cursor") };
        for version in ["grok 3.0.0 (abc)", "hello", ""] {
            let _t = programs(&[("cursor-agent", version)]);
            let e = start(&role, &p).unwrap_err().to_string();
            assert!(e.contains("does not recognise the installed version of Grok Build"), "{version:?}: {e}");
        }
        // another program called grok doesn't stand in the old CLI's way
        let _t = programs(&[("grok", "0.0.34"), ("cursor-agent", OLD_CURSOR)]);
        assert!(start(&role, &p).unwrap().iter().any(|a| a.ends_with("/cursor-agent")));
    }

    /// Its rules only ask about `python3`, which can then write: macOS refuses it.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_read_only_grok_agent_cannot_write_from_the_shell() {
        let _env = lock(&crate::testkit::ENV);
        let t = programs(&[("grok", GROK)]);
        let (_d, p) = repo();
        let copy = format!("{p}/.assieme/worktrees/r");
        assert!(run(&p, &["worktree", "add", "-q", "--detach", &copy]).ok);
        let home = std::fs::canonicalize(&t.0).unwrap();
        std::fs::create_dir_all(home.join(".grok/hooks")).unwrap();
        let role = Role { level: Some("read-only".into()), checkout: "read-only".into(), ..Role::new("r", "cursor") };
        let a = start(&role, &copy).unwrap();
        assert!(after(&a, "--deny").contains(&"Edit"));
        let at = a.iter().position(|x| x == "/usr/bin/sandbox-exec").expect("held by macOS");
        assert_eq!(a[at + 1], "-p");
        assert!(a[at + 3].ends_with("/grok"), "around the whole program: {a:?}");
        let write = |file: String| {
            let script = "import sys; open(sys.argv[1], 'w').write('x')";
            let mut cmd = std::process::Command::new(&a[at]);
            cmd.args([a[at + 1].as_str(), a[at + 2].as_str(), "/usr/bin/python3", "-c", script, file.as_str()]);
            cmd.output().unwrap().status.success()
        };
        let home = home.display();
        for (file, may) in [
            (format!("{copy}/f"), false),
            (format!("{p}/f"), false),
            (format!("{p}/.git/x"), false),
            (format!("{home}/x"), false),
            (format!("{home}/.grok/hooks/x"), false),
            (format!("{home}/.grok/config.toml"), false),
            (format!("{home}/.grok/x"), true),
            ("/private/tmp/assieme-grok-test".into(), true),
        ] {
            assert_eq!(write(file.clone()), may, "{file}");
        }
        let _ = std::fs::remove_file("/private/tmp/assieme-grok-test");
        for level in ["safe", "trusted"] {
            let role = Role { level: Some(level.into()), checkout: "read-only".into(), ..Role::new("r", "cursor") };
            assert!(start(&role, &copy).unwrap().contains(&"/usr/bin/sandbox-exec".to_string()), "{level}");
        }
    }

    /// The command shown is the one that runs, whichever of the two programs is installed.
    #[test]
    fn signing_in_names_the_installed_program() {
        let _env = lock(&crate::testkit::ENV);
        let signin = || crate::setup::agents()["cursor"]["signin"].clone();
        // first: the login shell's PATH is kept for a minute
        let _t = programs(&[]);
        assert_eq!(signin(), "grok login", "what the install step brings");
        let _t = programs(&[("cursor-agent", OLD_CURSOR)]);
        assert_eq!(signin(), "cursor-agent login");
        let _t = programs(&[("grok", GROK), ("cursor-agent", OLD_CURSOR)]);
        assert_eq!(signin(), "grok login");
    }

    #[test]
    fn only_grok_build_goes_back_to_a_conversation() {
        let _env = lock(&crate::testkit::ENV);
        let _t = programs(&[("cursor-agent", OLD_CURSOR)]);
        assert!(!resumes("cursor", false) && resumes("claude", false) && !resumes("gemini", false));
        let _t = programs(&[("grok", GROK)]);
        assert!(resumes("cursor", false) && !resumes("cursor", true), "a container has the old CLI");
    }
}
