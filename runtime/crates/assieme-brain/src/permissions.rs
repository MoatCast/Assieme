//! What each agent may do: four levels and the person's own rules, written as each agent's own settings.
use crate::prelude::*;
use regex::Regex;
use serde_json::json;

pub const GEMINI_POLICY: &str = ".gemini/policies/assieme.toml";
pub const RULES_FILE: &str = ".codex/rules/assieme.rules";

type Program = Vec<String>;

fn prog(words: &[&str]) -> Program {
    words.iter().map(|w| w.to_string()).collect()
}

fn progs(list: &[&[&str]]) -> Vec<Program> {
    list.iter().map(|p| prog(p)).collect()
}

// Where git usually lives on a Mac, so `/usr/bin/git push` is denied as well as `git push`.
const GIT_PATHS: [&str; 5] = [
    "/usr/bin/git",
    "/opt/homebrew/bin/git",
    "/usr/local/bin/git",
    "/Library/Developer/CommandLineTools/usr/bin/git",
    "/Applications/Xcode.app/Contents/Developer/usr/bin/git",
];
const GIT_PUSH: [&[&str]; 3] = [&["git", "push"], &["git", "tag"], &["git", "merge"]];
// What changes GitHub without git, so the push block does not reach it. Reading stays open: `gh pr view`, `gh api` with
// no method. shortcut: `gh api` also writes when it is given fields and no method, as reading with GraphQL does.
const GH_CHANGES: [&[&str]; 9] = [
    &["gh", "pr", "merge"],
    &["gh", "repo", "edit"],
    &["gh", "repo", "delete"],
    &["gh", "repo", "archive"],
    &["gh", "repo", "rename"],
    &["gh", "release", "create"],
    &["gh", "release", "edit"],
    &["gh", "release", "delete"],
    &["gh", "release", "upload"],
];
/// What `gh api` is given to change something.
fn gh_methods() -> Vec<Program> {
    ["POST", "PUT", "PATCH", "DELETE"]
        .iter()
        .flat_map(|m| [prog(&["-X", m]), vec![format!("-X{m}")], prog(&["--method", m]), vec![format!("--method={m}")]])
        .collect()
}
// The state folder is ~/.local/state/assieme on macOS and Linux alike (`quiet::state_dir`), unless XDG_STATE_HOME moves it.
// The last two are Assieme's own (`OWN_KEYS`).
pub(crate) const SECRET_PATHS: [&str; 9] = [
    "~/.ssh/**",
    "~/.aws/**",
    "~/.config/gcloud/**",
    "~/.azure/**",
    "~/.gnupg/**",
    "~/.netrc",
    "~/Library/Keychains/**",
    "~/.local/state/assieme/reviewer-pair.json",
    "~/.local/state/assieme/brain.key",
];
/// Closed at every level, also to an agent whose person opened the others (`Role::secrets`).
const OWN_KEYS: usize = 2;
// The brain's own commands, which read its key, under each name the runtime has. An agent's tools reach the brain without
// them; `server::in_agent_terminal` refuses the calls that get past these rules.
const ASM_BRAIN: [&[&str]; 7] = [
    &["asm", "call"],
    &["asm", "mcp"],
    &["asm", "cli"],
    &["assieme-core", "call"],
    &["assieme-core", "mcp"],
    &["assieme-core", "cli"],
    &["assieme"],
];
// Allowing one of these would allow everything run through it.
const LAUNCHERS: [&str; 12] =
    ["bash", "sh", "zsh", "fish", "env", "sudo", "xargs", "eval", "exec", "nohup", "time", "command"];
// These run whatever they are given: allowed only with what they run (`python3 scripts/check.py`, `make lint`).
const RUNNERS: [&str; 16] = [
    "python",
    "python3",
    "node",
    "npx",
    "uvx",
    "pnpm",
    "bunx",
    "bun",
    "deno",
    "perl",
    "ruby",
    "osascript",
    "make",
    "npm",
    "yarn",
    "uv",
];
const RUNS_ANYTHING: [&str; 4] = ["dlx", "exec", "x", "run"];

/// The brain's own commands: refused at every level, so no level lists them.
const BRAIN: &str = "brain";

/// Each item: its key, the words the editors show, its note, and where an agent kind covers less than the note says.
const ITEMS: [(&str, &str, &str); 12] = [
    ("edit_owned", "Edit files it owns", ""),
    ("tests", "Run tests, 2 CPU cores kept free", ""),
    ("commit", "Commit to its own branch", ""),
    ("message", "Message its team", ""),
    ("read", "Read the project and its history", ""),
    ("edit", "Edit files or commit", ""),
    ("push", "Push, tags, merge", "you merge in Review"),
    ("install", "Install packages or new dependencies", ""),
    ("download", "Download models or datasets", ""),
    ("kill", "Close programs by name (pkill, killall)", "it can still stop one by its process ID"),
    ("secrets", "Read secrets (~/.ssh, cloud keys, keychain)", "its file tools and commands that name them"),
    ("network", "Direct network calls", ""),
];
const SECRETS_NOTES: [(&str, &str); 5] = [
    ("codex", "only the keychain command, for now"),
    ("gemini", "its file tools only, for now"),
    ("opencode", "its file tools only, for now"),
    ("cursor", "its file tools only, for now"),
    ("antigravity", "its file tools only, for now"),
];

/// id, title, about, summary, allowed, blocked.
type Level = (&'static str, &'static str, &'static str, &'static str, &'static [&'static str], &'static [&'static str]);
const LEVEL_INFO: [Level; 4] = [
    (
        "safe",
        "Safe",
        "Edit its files, test, commit locally",
        "Safe: edit its files, run tests, commit locally.",
        &["edit_owned", "tests", "commit", "message"],
        &["push", "kill", "install", "download", "secrets", "network"],
    ),
    (
        "read-only",
        "Read only",
        "For reviewers and researchers",
        "Read only: read and run tests, never edit.",
        &["read", "tests", "message"],
        &["push", "edit", "kill", "install", "download", "secrets", "network"],
    ),
    (
        "trusted",
        "Trusted",
        "Also install packages and go online",
        "Trusted: also install packages and go online. Never push.",
        &["edit_owned", "tests", "commit", "message", "install", "download", "network"],
        &["push", "kill", "secrets"],
    ),
    (
        FULL,
        "Full control",
        "Also push, release and close programs",
        "Full control: also push, release and close programs. If it leads the team, it merges approved work.",
        &["edit_owned", "tests", "commit", "message", "install", "download", "network", "push", "kill"],
        &["secrets"],
    ),
];
/// Also decides, merges and pushes without asking (`preset::merges` says which agent of a team merges).
pub const FULL: &str = "full";

pub fn full(role: &Role) -> bool {
    role.level.as_deref() == Some(FULL)
}

/// The programs a level opens with an item. Deleting or changing a repository on GitHub cannot be undone: the agent's own
/// check decides about it at Full control too.
fn opened(key: &str) -> Vec<Program> {
    let mut all = programs(key);
    if key == "push" {
        all.retain(|p| p[0] != "gh" || matches!(p[1].as_str(), "pr" | "release") && p[2] != "delete");
    }
    all
}

/// The programs an item stands for (none: handled by the agent's own switches).
fn programs(key: &str) -> Vec<Program> {
    let git_push = |paths: &[&str]| -> Vec<Program> {
        paths.iter().flat_map(|g| GIT_PUSH.iter().map(move |p| [&[*g], &p[1..]].concat())).map(|p| prog(&p)).collect()
    };
    match key {
        "commit" | "edit" => progs(&[&["git", "add"], &["git", "commit"]]),
        "read" => progs(&[&["git", "status"], &["git", "diff"], &["git", "log"], &["git", "show"]]),
        "push" => {
            let gh = GH_CHANGES.iter().map(|p| prog(p));
            let gh_api = gh_methods().into_iter().map(|m| [prog(&["gh", "api"]), m].concat());
            GIT_PUSH.iter().map(|p| prog(p)).chain(git_push(&GIT_PATHS)).chain(gh).chain(gh_api).collect()
        }
        BRAIN => {
            let asm_paths: Vec<String> = [Some(crate::quiet::shim_dir().join("asm")), std::env::current_exe().ok()]
                .into_iter()
                .flatten()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            let asm = ASM_BRAIN.iter().map(|p| prog(p));
            let asm_abs =
                asm_paths.iter().flat_map(|a| ["call", "mcp", "cli"].map(|sub| [a.as_str(), sub])).map(|p| prog(&p));
            asm.chain(asm_abs).collect()
        }
        "install" => progs(&[
            &["npm", "install"],
            &["npm", "ci"],
            &["npm", "i"],
            &["npm", "add"],
            &["pnpm", "add"],
            &["pnpm", "install"],
            &["yarn", "add"],
            &["yarn", "install"],
            &["pip", "install"],
            &["pip3", "install"],
            &["uv", "add"],
            &["uv", "pip", "install"],
            &["poetry", "add"],
            &["cargo", "add"],
            &["cargo", "install"],
            &["brew", "install"],
            &["gem", "install"],
            &["go", "get"],
        ]),
        "download" => progs(&[
            &["wget"],
            &["git", "clone"],
            &["git", "lfs"],
            &["huggingface-cli", "download"],
            &["hf", "download"],
        ]),
        // a pattern such as `pkill -f cat` matches every app on a Mac (`cat` is in /Applications)
        "kill" => progs(&[&["pkill"], &["killall"], &["/usr/bin/pkill"], &["/usr/bin/killall"]]),
        "secrets" => progs(&[&["security"]]),
        "network" => progs(&[&["curl"], &["nc"], &["ssh"], &["scp"], &["telnet"], &["ftp"]]),
        _ => vec![],
    }
}

pub fn levels() -> Vec<String> {
    LEVEL_INFO.iter().map(|l| l.0.to_string()).collect()
}

/// For the editors: the levels in order and the items' words.
pub fn table() -> Value {
    let level =
        |l: &Level| json!({"id": l.0, "title": l.1, "about": l.2, "summary": l.3, "allowed": l.4, "blocked": l.5});
    let item = |(k, words, note): &(&str, &str, &str)| {
        let notes = if *k == "secrets" { SECRETS_NOTES.iter().copied().collect() } else { BTreeMap::new() };
        (k.to_string(), json!({"words": words, "note": note, "notes": notes}))
    };
    json!({"levels": LEVEL_INFO.iter().map(level).collect::<Vec<_>>(), "items": ITEMS.iter().map(item).collect::<Map<_, _>>()})
}

/// Paths inside the project; a problem in words, or None.
pub fn check_owns(owns: &[String]) -> Option<String> {
    static OWNED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._/*@+-][A-Za-z0-9._/*@+ -]*$").expect("a fixed pattern"));
    owns.iter()
        .find(|p| !OWNED.is_match(p) || p.starts_with('/') || p.split('/').any(|s| s == ".."))
        .map(|p| format!("\"{p}\" is not a path inside the project."))
}

/// A rule's program words, cleaned; an error in words when it can't be a rule.
pub fn check_rule(decision: Option<&Value>, program: Option<&Value>) -> Result<Program, String> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._/+@=:,%~-]+$").expect("a fixed pattern")); // no spaces, globs, quotes
    let decision = decision.and_then(Value::as_str);
    if !matches!(decision, Some("block" | "allow")) {
        return Err("A rule either blocks or allows a program.".into());
    }
    let list = program.and_then(Value::as_array).filter(|a| (1..=6).contains(&a.len()));
    let Some(list) = list else {
        return Err("A rule names a program and at most a few of its first words.".into());
    };
    let words: Program = list.iter().map(|w| w.as_str().map_or_else(|| w.to_string(), String::from)).collect();
    if !words.iter().all(|w| WORD.is_match(w)) {
        return Err("A rule names a program and its first words, without spaces, wildcards or shell symbols.".into());
    }
    if decision == Some("allow") {
        let name = words[0].rsplit('/').next().unwrap_or_default();
        let named: Program = std::iter::once(name.to_string()).chain(words[1..].iter().cloned()).collect();
        if GIT_PUSH.iter().any(|f| f.iter().zip(&named).all(|(a, b)| a == b)) {
            return Err("Only Full control lets an agent push. At the other levels, you merge in Review.".into());
        }
        if GH_CHANGES.iter().any(|f| named.iter().map(String::as_str).take(f.len()).eq(f.iter().copied())) {
            return Err(
                "Only Full control lets an agent merge and publish releases on GitHub. At the other levels, you merge in Review."
                    .into(),
            );
        }
        if ["pkill", "killall"].contains(&name) {
            return Err("Only Full control lets an agent close programs by name: it can close your other apps.".into());
        }
        if ASM_BRAIN.iter().any(|f| f.iter().zip(&named).all(|(a, b)| a == b)) {
            return Err("Calling the brain directly stays blocked at every level. Use the Assieme app.".into());
        }
        if LAUNCHERS.contains(&name) {
            return Err(format!("Allowing {} would allow anything run through it. Name the program itself.", words[0]));
        }
        if RUNNERS.contains(&name)
            && words[1..].iter().all(|w| w.starts_with('-') || RUNS_ANYTHING.contains(&w.as_str()))
        {
            return Err(format!(
                "Allowing {} would allow anything it runs. Add what it runs, like {name} lint or {name} scripts/check.py.",
                words.join(" ")
            ));
        }
    }
    Ok(words)
}

pub fn check_rules(rules: &[Value]) -> Option<String> {
    rules.iter().find_map(|r| match r.as_object() {
        None => Some("A rule needs a decision and a program.".into()),
        Some(o) => check_rule(o.get("decision"), o.get("program")).err(),
    })
}

/// The ways a program is run: a script path also as ./path, its full path in the worktree, bash path and sh path.
fn variants(program: &[String], cwd: &str) -> Vec<Program> {
    let first = &program[0];
    if !first.contains('/') || first.starts_with(['/', '~']) {
        return vec![program.to_vec()];
    }
    let p = first.strip_prefix("./").unwrap_or(first);
    let mut paths = vec![p.to_string(), format!("./{p}")];
    if !cwd.is_empty() {
        paths.push(Path::new(cwd).join(p).to_string_lossy().into_owned());
    }
    let run = |lead: &[&str], x: &String| -> Program {
        lead.iter().map(|s| s.to_string()).chain([x.clone()]).chain(program[1..].iter().cloned()).collect()
    };
    paths
        .iter()
        .map(|x| run(&[], x))
        .chain(["bash", "sh"].iter().flat_map(|sh| paths.iter().map(|x| run(&[sh], x))))
        .collect()
}

fn bash(program: &[String]) -> String {
    format!("Bash({}:*)", program.join(" "))
}

fn uniq(v: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    v.into_iter().filter(|x| seen.insert(x.clone())).collect()
}

/// What the role's level allows and blocks; both empty without one.
fn items(role: &Role) -> (Vec<&'static str>, Vec<&'static str>) {
    let Some(level) = LEVEL_INFO.iter().find(|l| Some(l.0) == role.level.as_deref()) else { return (vec![], vec![]) };
    let (mut allowed, mut blocked) = (level.4.to_vec(), level.5.to_vec());
    if full(role) {
        if role.checkout == "read-only" {
            // a lead: it merges and pushes the others' work, and edits none itself
            allowed.retain(|k| !["edit_owned", "commit"].contains(k));
            allowed.push("read");
            blocked.push("edit");
        }
        if role.secrets {
            blocked.retain(|k| *k != "secrets");
        }
    }
    blocked.push(BRAIN);
    (allowed, blocked)
}

/// The files a level with these blocked items keeps closed.
fn closed_paths(blocked: &[&str]) -> &'static [&'static str] {
    if blocked.contains(&"secrets") { &SECRET_PATHS } else { &SECRET_PATHS[SECRET_PATHS.len() - OWN_KEYS..] }
}

/// (allow, deny) for Claude Code's settings; empty for a role without a level.
pub fn claude(role: &Role, cwd: &str, test: Option<Vec<String>>) -> (Vec<String>, Vec<String>) {
    if role.level.is_none() {
        return (vec![], vec![]);
    }
    let (allowed, blocked) = items(role);
    let (mut allow, mut deny) = (vec![], vec![]);
    let base = if cwd.is_empty() { ".".to_string() } else { format!("/{}", cwd.trim_end_matches('/')) }; // `//abs`: absolute
    let home = crate::rules::home();
    for key in &allowed {
        if *key == "edit_owned" {
            allow.extend(role.owns.iter().map(|p| format!("Edit({base}/{})", p.strip_prefix("./").unwrap_or(p))));
            if role.owns.is_empty() {
                allow.push(format!("Edit({base}/**)"));
            }
        } else if let (&"tests", Some(t)) = (key, &test) {
            allow.push(bash(t));
        }
        allow.extend(opened(key).iter().map(|p| bash(p)));
    }
    for key in &blocked {
        deny.extend(programs(key).iter().map(|p| bash(p)));
        if *key == "push" {
            // the method often comes after the address
            deny.extend(gh_methods().iter().map(|m| format!("Bash(gh api * {}*)", m.join(" "))));
        }
    }
    let closed = closed_paths(&blocked);
    deny.extend(closed.iter().map(|p| format!("Read({p})")));
    // shortcut: a path built another way (a variable, a glob) still gets through; step 16 checks every command.
    for p in closed {
        let rel = p[2..].trim_end_matches("/**");
        deny.extend(["~", "$HOME", &home].iter().map(|h| format!("Bash(* {h}/{rel}*)")));
    }
    for r in &role.rules {
        let (list, words) =
            if r["decision"] == "allow" { (&mut allow, &r["program"]) } else { (&mut deny, &r["program"]) };
        let program: Program = serde_json::from_value(words.clone()).unwrap_or_default();
        list.extend(variants(&program, cwd).iter().map(|v| bash(v)));
    }
    (allow, deny) // a deny always wins in Claude Code, so a block rule beats the level's allow
}

/// The agent may not change files: its level or its checkout says so.
pub fn read_only(role: &Role) -> bool {
    role.checkout == "read-only" || role.level.as_deref() == Some("read-only")
}

/// What a read-only agent never writes to (its copy, then the project's `.git`), what it still may (its tests' folder in
/// `temp`, Vite's), and the part of the tests' folder that is its own.
fn read_only_folders(temp: &Path, cwd: &str) -> (Vec<PathBuf>, Vec<PathBuf>, PathBuf) {
    let scratch = temp.join("assieme-tests");
    let own = scratch.join(cwd.trim_start_matches('/')); // one per copy: environments differ
    let (mut closed, mut open) = (vec![crate::worktree::real(cwd)], vec![scratch]);
    let git = crate::worktree::run(cwd, &["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    if git.ok {
        let git = crate::worktree::real(&git.out);
        // Vite writes its settings here before Vitest runs a test; a copy uses the project's node_modules
        open.extend(git.parent().map(|project| project.join("node_modules/.vite-temp")));
        closed.push(git);
    }
    (closed, open, own)
}

/// Claude Code's `sandbox` settings for a read-only role, and the shell command that sets its tests' folders. Turning
/// its edit tools off leaves the shell, where any program can write. macOS refuses writes to the agent's copy and the
/// project's `.git`, and those anywhere else outside temporary folders. One of them, `scratch`, holds what Cargo, Go and
/// uv write to run tests; a test command that must write inside the project fails.
/// shortcut: commands the person's own settings exclude from the sandbox, and MCP servers, still run outside it.
pub fn claude_read_only(role: &Role, cwd: &str) -> (Option<Value>, String) {
    // a container has its own /tmp, and Docker mounts its copy read-only (`container::run_argv`)
    let temp =
        if role.container { "/tmp".into() } else { crate::worktree::real(&std::env::temp_dir().to_string_lossy()) };
    let (closed, open, own) = read_only_folders(&temp, cwd);
    let quote = |s: &str| shlex::try_quote(s).map_or_else(|_| "''".into(), |q| q.into_owned());
    let folders =
        [("CARGO_TARGET_DIR", "cargo"), ("GOCACHE", "go"), ("UV_CACHE_DIR", "uv"), ("UV_PROJECT_ENVIRONMENT", "venv")];
    let exports = folders.map(|(name, dir)| format!("export {name}={}", quote(&own.join(dir).to_string_lossy())));
    // for a SessionStart hook: only shell commands read this file, where `env` would also reach the person's MCP servers
    let set = format!("echo {} >> \"$CLAUDE_ENV_FILE\"", quote(&exports.join("; ")));
    if role.container {
        return (None, set);
    }
    let _ = std::fs::create_dir_all(&open[0]); // the sandbox can't, and on Linux allows only a folder that exists
    let sandbox = json!({
        "enabled": true,
        "failIfUnavailable": true,
        "allowUnsandboxedCommands": false, // no retry outside it, and a project's own settings can't widen it
        "network": {"allowLocalBinding": true}, // tests start local servers
        "filesystem": {"denyWrite": closed, "allowWrite": open}, // a deny wins over an allow
    });
    (Some(sandbox), set)
}

/// Codex's sandbox for the level; empty for a role without one.
pub fn codex_args(role: &Role) -> Vec<String> {
    let Some(level) = &role.level else { return vec![] };
    if level == "read-only" || role.checkout == "read-only" {
        return prog(&["--sandbox", "read-only"]);
    }
    // A team agent runs like Claude Code's auto mode: outside the sandbox, which kept builds from writing their
    // caches and temporary files. Its rules still forbid, and anything they send for approval goes to the auto reviewer.
    if !role.ask {
        return prog(&["--sandbox", "danger-full-access"]);
    }
    let mut a = prog(&["--sandbox", "workspace-write"]);
    if level == "trusted" || full(role) {
        a.extend(prog(&["-c", "sandbox_workspace_write.network_access=true"]));
    }
    a
}

/// A rule's program as a JSON list with `, ` between its words, as Codex rules files write it.
fn dumps(program: &[String]) -> String {
    format!("[{}]", program.iter().map(|w| json!(w).to_string()).collect::<Vec<_>>().join(", "))
}

/// (forbidden, allowed) rule lines for one role.
fn codex_lines(role: &Role, cwd: &str) -> (Vec<String>, Vec<String>) {
    if role.level.is_none() {
        return (vec![], vec![]);
    }
    let (allowed, blocked) = items(role);
    let rule = |p: &[String], decision: &str, why: &str| {
        format!("prefix_rule(pattern={}, decision=\"{decision}\", justification={})", dumps(p), json!(why))
    };
    let (mut forbid, mut allow) = (vec![], vec![]);
    for key in &blocked {
        let next =
            if *key == "kill" { "To stop a program that you started, use its process ID." } else { NO_WAY_ROUND };
        let why = refused(words(key), next);
        forbid.extend(programs(key).iter().map(|p| rule(p, "forbidden", &why)));
    }
    // Tests and reading run inside the sandbox; commits need .git, which the sandbox keeps read-only.
    for key in allowed.iter().filter(|k| ["commit", "install", "download", "network", "push", "kill"].contains(k)) {
        allow.extend(opened(key).iter().map(|p| rule(p, "allow", words(key))));
    }
    for r in &role.rules {
        let program: Program = serde_json::from_value(r["program"].clone()).unwrap_or_default();
        let why = r["words"].as_str().filter(|w| !w.is_empty()).unwrap_or("your rule");
        for v in variants(&program, cwd) {
            if r["decision"] == "block" {
                forbid.push(rule(&v, "forbidden", &refused(why.trim_end_matches('.'), NO_WAY_ROUND)));
            } else {
                allow.push(rule(&v, "allow", why));
            }
        }
    }
    (forbid, allow)
}

/// Codex loads every .rules file in the folder, so each agent there gets all of them: one file holds every agent's
/// blocks and only the allows they all have, so no agent is widened by another's rules.
fn codex_rules(roles: &[&Role], cwd: &str) -> Option<String> {
    if roles.iter().all(|r| r.level.is_none()) {
        return None;
    }
    let lines: Vec<_> = roles.iter().map(|r| codex_lines(r, cwd)).collect();
    let forbid = uniq(lines.iter().flat_map(|l| l.0.clone()));
    let allow = uniq(lines[0].1.clone()).into_iter().filter(|x| lines[1..].iter().all(|l| l.1.contains(x)));
    let names = roles.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ");
    let head = format!("# Written by Assieme for {names} when it starts. Change it in Assieme, not here.");
    Some(format!("{}\n", [head].into_iter().chain(forbid).chain(allow).collect::<Vec<_>>().join("\n")))
}

/// Write (or, when no agent there has a level, remove) a rules file: `path`'s folder is made as needed.
fn write_or_remove(path: &Path, text: Option<String>) -> bool {
    let Some(text) = text else {
        let _ = std::fs::remove_file(path);
        return false;
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).and_then(|()| std::fs::write(path, text)).is_ok()
}

/// Write (or remove) the rules file for the Codex agents in this folder.
pub fn write_codex_rules(cwd: &str, roles: &[&Role]) {
    write_or_remove(&Path::new(cwd).join(RULES_FILE), codex_rules(roles, cwd));
}

/// Why the rules file in `cwd` (an agent's own folder) refuses `command`, or None. Codex checks each program of a plain
/// script, but takes one with a redirection, a variable or a loop as a single command, which no rule matches
/// (measured with 0.179.0): this finds the programs in it.
/// shortcut: a program named by a variable, or run inside double quotes or by another program, still gets through.
pub fn codex_refusal(cwd: &Path, command: &str) -> Option<String> {
    let text = std::fs::read_to_string(cwd.join(RULES_FILE)).ok()?;
    let rules: Vec<(Program, String)> = text
        .lines()
        .filter_map(|l| {
            let (pattern, why) = l
                .strip_prefix("prefix_rule(pattern=")?
                .strip_suffix(')')?
                .split_once(", decision=\"forbidden\", justification=")?;
            Some((serde_json::from_str(pattern).ok()?, serde_json::from_str(why).ok()?))
        })
        .collect();
    refusal(&rules, command)
}

fn refusal(rules: &[(Program, String)], command: &str) -> Option<String> {
    let (program, why) = refused_in(rules, command, 0)?;
    Some(format!("Assieme's rules for this agent block `{}`: {why}", program.join(" ")))
}

/// The agent's level keeps it from pushing and merging.
pub fn blocks_push(role: &Role) -> bool {
    items(role).1.contains(&"push")
}

/// Why a Claude Code agent whose level blocks pushing may not run `command`, or None. Claude Code's own deny rules match
/// how a command starts, so `git -C dir push` gets past them.
pub fn push_refusal(command: &str) -> Option<String> {
    let why = refused(words("push"), NO_WAY_ROUND);
    let rules: Vec<_> = programs("push").into_iter().map(|p| (p, why.clone())).collect();
    refusal(&rules, command)
}

/// The checkout `dir` is in: its top folder, and the git folder it shares with the project's other checkouts.
fn checkout_at(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let top = dir.ancestors().find(|d| d.join(".git").exists())?;
    let git = top.join(".git");
    let shared = match std::fs::read_to_string(&git) {
        Ok(text) => PathBuf::from(text.trim().strip_prefix("gitdir: ")?.split("/worktrees/").next()?),
        Err(_) => git, // a folder: the project's own checkout, or a repository of its own
    };
    Some((top.to_path_buf(), crate::worktree::real(&shared.to_string_lossy())))
}

/// What the word after git's own options runs, when it is an alias: a git command, or `!` and a shell command.
fn alias_of(dir: &Path, options: &[String], word: &str) -> Option<String> {
    const COMMON: &str = "add apply blame branch cat-file check-ignore checkout cherry-pick clean clone commit config describe \
        diff fetch for-each-ref grep init log ls-files ls-tree merge merge-base mv pull push rebase reflog remote reset \
        restore rev-list rev-parse revert rm show show-ref stash status submodule switch tag update-ref version worktree";
    if COMMON.split_whitespace().any(|c| c == word) || !word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None; // git lets no alias take the name of one of its own commands
    }
    let name = format!("alias.{word}");
    let set = options.windows(2).filter(|o| o[0] == "-c").find_map(|o| o[1].strip_prefix(&name)?.strip_prefix('='));
    let own = || Some(crate::worktree::run(&dir.to_string_lossy(), &["config", "--get", &name])).filter(|o| o.ok);
    set.map(String::from).or_else(|| Some(own()?.out)).filter(|a| !a.is_empty())
}

/// Why an agent whose level blocks merging may not run `command`, or None: it changes commits in the project folder or in
/// another agent's copy, where merging would be refused, or it hides a refused command behind an alias. `own`: the
/// agent's copy. `at`: where the command runs.
/// shortcut: a folder named by a variable isn't followed, and `(cd x)` counts for what comes after it as well.
pub fn history_refusal(own: &Path, at: &Path, command: &str) -> Option<String> {
    history_in(&checkout_at(own)?, at, command, 0)
}

fn history_in(own: &(PathBuf, PathBuf), at: &Path, command: &str, depth: u8) -> Option<String> {
    const CHANGES: [&str; 11] =
        ["am", "checkout", "cherry-pick", "clean", "commit", "pull", "rebase", "reset", "restore", "revert", "switch"];
    let to = |from: &Path, dir: &str| {
        let dir = dir.strip_prefix('~').map_or_else(|| dir.to_string(), |d| format!("{}{d}", crate::rules::home()));
        let there = crate::worktree::real(&from.join(dir).to_string_lossy());
        if there.is_dir() { there } else { from.to_path_buf() }
    };
    let say = |what: &str| {
        Some(format!(
            "Assieme's rules for this agent block `git {what}. {NO_WAY_ROUND} Finish the rest, then say what was refused."
        ))
    };
    readings(command).iter().find_map(|text| {
        let mut dir = crate::worktree::real(&at.to_string_lossy());
        crate::shell::segments(text)?.iter().find_map(|segment| {
            let (_, words, script) = started(segment);
            if let Some(script) = script.filter(|_| depth < 3) {
                return history_in(own, &dir, script, depth + 1);
            }
            let args = words.get(1..)?;
            match crate::util::base_name(words.first()?) {
                "cd" => {
                    dir = to(&dir, args.first().map_or("~", String::as_str));
                    return None;
                }
                "git" => {}
                _ => return None,
            }
            let rest = after_git_options(args);
            let options = &args[..args.len() - rest.len()];
            let (word, rest) = rest.split_first()?;
            let there = options.windows(2).filter(|o| o[0] == "-C").fold(dir.clone(), |d, o| to(&d, &o[1]));
            if let Some(alias) = alias_of(&there, options, word).filter(|_| depth < 3) {
                let whole = alias.strip_prefix('!').map_or_else(|| format!("git {alias}"), String::from);
                let whole = format!("{whole} {}", shlex::try_join(rest.iter().map(String::as_str)).unwrap_or_default());
                return push_refusal(&whole).or_else(|| history_in(own, &there, &whole, depth + 1));
            }
            let forced = word == "branch" && rest.iter().any(|a| a == "-f" || a == "--force");
            if word == "update-ref" || forced {
                return say(&format!(
                    "{word}{}`: it can move a branch that is not this agent's",
                    if forced { " -f" } else { "" }
                ));
            }
            if !CHANGES.contains(&word.as_str()) {
                return None;
            }
            // `--git-dir` is given as `--git-dir=x` or as two words
            let git_dir = options.iter().enumerate().find_map(|(i, o)| {
                o.strip_prefix("--git-dir=")
                    .or_else(|| (o == "--git-dir").then(|| options.get(i + 1))?.map(String::as_str))
            });
            let elsewhere = match git_dir {
                Some(d) => {
                    crate::worktree::real(&there.join(d).to_string_lossy()) == own.1 && own.0.join(".git") != own.1
                }
                None => checkout_at(&there).is_some_and(|(top, shared)| shared == own.1 && top != own.0),
            };
            if !elsewhere {
                return None;
            }
            say(&format!(
                "{word}` outside its own copy: the project folder and the other agents' copies are not its to change"
            ))
        })
    })
}

const NO_WAY_ROUND: &str = "Do not get the same result another way.";

/// What an item stands for, in words.
fn words(key: &str) -> &'static str {
    ITEMS.iter().find(|i| i.0 == key).map_or("Use Assieme's own commands", |i| i.1)
}

/// The words an agent gets with a refusal: they say what to do next, as the team rules do.
fn refused(why: &str, next: &str) -> String {
    format!("{why}. {next} Finish the rest, then say what was refused.")
}

/// The parser drops a comment's line end with it, which would join the next line to this one. So a command is read both
/// ways, as a ` #` inside quotes is no comment.
fn readings(command: &str) -> [std::borrow::Cow<'_, str>; 2] {
    static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)[ \t]#.*$").expect("a fixed pattern"));
    [COMMENT.replace_all(command, ""), command.into()]
}

/// What a segment starts: its words, the same behind `sudo`, `env` and the like, and the script a shell is given.
fn started(segment: &[String]) -> (&[String], &[String], Option<&String>) {
    static BEFORE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(if|then|elif|else|while|until|do|!|\{|nohup|\w+=.*)$").expect("a fixed pattern")
    });
    let mut words = &segment[segment.iter().take_while(|w| BEFORE.is_match(w)).count()..];
    if words.first().is_some_and(|w| w == "xargs") {
        let own = |w: &&String| w.starts_with('-') || w.bytes().all(|b| b.is_ascii_digit());
        words = &words[1 + words[1..].iter().take_while(own).count()..];
    }
    let real = crate::shell::core(words);
    let script = match real.first().map(|w| crate::util::base_name(w)) {
        Some("bash" | "sh" | "zsh") => {
            real.iter().position(|w| w.starts_with('-') && !w.starts_with("--") && w.ends_with('c')).map(|i| i + 1)
        }
        Some("eval") => Some(1),
        _ => None,
    };
    (words, real, script.and_then(|i| real.get(i)))
}

fn refused_in<'a>(rules: &'a [(Program, String)], command: &str, depth: u8) -> Option<&'a (Program, String)> {
    readings(command).iter().filter_map(|t| crate::shell::segments(t)).flatten().find_map(|segment| {
        let (words, real, script) = started(&segment);
        [words, real]
            .into_iter()
            .find_map(|w| rules.iter().find(|r| runs(w, &r.0)))
            .or_else(|| script.filter(|_| depth < 3).and_then(|c| refused_in(rules, c, depth + 1)))
    })
}

/// What git's own options leave of its arguments: `-C dir push` runs `push`.
/// An alias hides what it runs here: `history_refusal` follows it.
fn after_git_options(mut args: &[String]) -> &[String] {
    const WITH_VALUE: [&str; 7] =
        ["-C", "-c", "--git-dir", "--work-tree", "--namespace", "--config-env", "--attr-source"];
    while let Some(option) = args.first().filter(|a| a.starts_with('-')) {
        let own = if WITH_VALUE.contains(&option.as_str()) { 2 } else { 1 };
        args = args.get(own..).unwrap_or_default();
    }
    args
}

/// Whether `words` run `program`, by its name or its path. `gh api` takes its method anywhere.
fn runs(words: &[String], program: &[String]) -> bool {
    let (Some(first), Some(name)) = (words.first(), program.first()) else { return false };
    let rest = &program[1..];
    (first == name || crate::util::base_name(first) == name)
        && (words[1..].starts_with(rest)
            || (crate::util::base_name(name) == "git" && after_git_options(&words[1..]).starts_with(rest))
            || (name == "gh"
                && rest.len() > 1
                && rest[0] == "api"
                && words.get(1) == rest.first()
                && words[2..].windows(rest.len() - 1).any(|w| w == &rest[1..])))
}

/// (allow, deny, allowed items, blocked items): the level's programs, then the person's rules, for the kinds whose
/// rules are plain command prefixes.
type Lists = (Vec<Program>, Vec<Program>, Vec<&'static str>, Vec<&'static str>);
fn program_lists(role: &Role, cwd: &str, test: Option<Vec<String>>) -> Lists {
    let (allowed, blocked) = items(role);
    let mut allow: Vec<Program> = allowed.iter().flat_map(|k| opened(k)).collect();
    allow.extend(test.filter(|_| allowed.contains(&"tests")));
    let mut deny: Vec<Program> = blocked.iter().flat_map(|k| programs(k)).collect();
    for r in &role.rules {
        let program: Program = serde_json::from_value(r["program"].clone()).unwrap_or_default();
        let list = if r["decision"] == "allow" { &mut allow } else { &mut deny };
        list.extend(variants(&program, cwd));
    }
    (allow, deny, allowed, blocked)
}

fn closed_dirs(blocked: &[&str]) -> Vec<String> {
    closed_paths(blocked)
        .iter()
        .map(|p| format!("{}/{}", crate::rules::home(), p[2..].trim_end_matches("/**")))
        .collect()
}

/// OpenCode's `permission` rules, or None for a role without a level. Anything not named asks the person.
pub fn opencode(role: &Role, cwd: &str, test: Option<Vec<String>>) -> Option<Value> {
    role.level.as_ref()?;
    let (allow, deny, allowed, blocked) = program_lists(role, cwd, test);
    let mut bash = Map::from_iter([("*".to_string(), json!("ask"))]);
    // OpenCode's last matching pattern wins: the map keeps insertion order (preserve_order), so denies come last.
    for (decision, list) in [("allow", allow), ("deny", deny)] {
        for p in list {
            let line = p.join(" ");
            bash.insert(format!("{line} *"), json!(decision));
            bash.insert(line, json!(decision));
        }
    }
    let mut out = json!({"bash": bash, "edit": if allowed.contains(&"read") { "deny" } else { "allow" },
        "webfetch": if allowed.contains(&"network") { "allow" } else { "deny" }, "external_directory": "ask"});
    let denied = closed_paths(&blocked).iter().map(|p| (p.to_string(), json!("deny")));
    out["read"] = Value::Object(Map::from_iter([("*".to_string(), json!("allow"))].into_iter().chain(denied)));
    Some(out)
}

/// Gemini CLI's policy rules (TOML), or None for a role without a level. A deny outranks any allow; anything not
/// named asks the person. Read only runs in Gemini's plan mode, which never edits.
fn gemini_policy(role: &Role, cwd: &str, test: Option<Vec<String>>) -> Option<String> {
    role.level.as_ref()?;
    let (allow, deny, _, blocked) = program_lists(role, cwd, test);
    let mut out =
        vec![format!("# Written by Assieme for {} when it starts. Change it in Assieme, not here.\n", role.name)];
    let mut rule = |decision: &str, priority: u32, fields: &[(&str, String)]| {
        let lines = fields.iter().map(|(k, v)| format!("{k} = {}", json!(v)));
        out.push(format!(
            "[[rule]]\n{}\ndecision = \"{decision}\"\npriority = {priority}\n",
            lines.collect::<Vec<_>>().join("\n")
        ));
    };
    let shell = |p: &Program| [("toolName", "run_shell_command".to_string()), ("commandPrefix", p.join(" "))];
    for p in &allow {
        rule("allow", 500, &shell(p));
    }
    for p in &deny {
        rule("deny", 900, &shell(p));
    }
    if blocked.contains(&"network") {
        rule("deny", 900, &[("toolName", "web_fetch".into())]);
    }
    for d in closed_dirs(&blocked) {
        rule("deny", 900, &[("toolName", "*".into()), ("argsPattern", regex::escape(&d))]); // its file tools
    }
    Some(out.join("\n"))
}

/// The policy file in the agent's own folder, kept out of git; its path, or None (and no file) without a level.
pub fn write_gemini_policy(cwd: &str, role: &Role, test: Option<Vec<String>>) -> Option<String> {
    let path = Path::new(cwd).join(GEMINI_POLICY);
    let text = gemini_policy(role, cwd, test);
    (write_or_remove(&path, text)).then(|| path.to_string_lossy().into_owned())
}

/// Cursor's `permissions` {allow, deny}, or None for a role without a level. A deny always wins in Cursor.
pub fn cursor(role: &Role, cwd: &str, test: Option<Vec<String>>) -> Option<Value> {
    role.level.as_ref()?;
    let (allow, deny, allowed, blocked) = program_lists(role, cwd, test);
    // Cursor matches a command by its first word, and its arguments after a colon.
    let shell = |p: &Program| match p.len() {
        1 => format!("Shell({})", p[0]),
        _ => format!("Shell({}:{}*)", p[0], p[1..].join(" ")),
    };
    let mut deny: Vec<String> = deny.iter().map(shell).collect();
    if blocked.contains(&"network") {
        deny.push("WebFetch(*)".into());
    }
    deny.extend(closed_paths(&blocked).iter().map(|p| format!("Read({}/{})", crate::rules::home(), &p[2..])));
    if allowed.contains(&"read") {
        deny.push("Write(**)".into());
    }
    Some(json!({"allow": uniq(allow.iter().map(shell)), "deny": uniq(deny)}))
}

/// Grok Build's `--allow` and `--deny` rules, its own team's tools among them. A deny always wins; anything not named
/// asks the person. Measured with 2.0.25: a `Read` rule also holds for shell commands that name the path, and `Edit`
/// for shell commands known to write, but not for a program that writes (`read_only_folders`).
pub fn grok(role: &Role, cwd: &str, test: Option<Vec<String>>) -> (Vec<String>, Vec<String>) {
    let (mut allow, mut deny) = (vec!["MCPTool(assieme__*)".to_string()], vec![]);
    if role.level.is_some() {
        let (yes, no, allowed, blocked) = program_lists(role, cwd, test);
        allow.extend(yes.iter().map(|p| bash(p)));
        deny.extend(no.iter().map(|p| bash(p)));
        if allowed.contains(&"edit_owned") {
            allow.extend(role.owns.iter().map(|p| format!("Edit({cwd}/{})", p.strip_prefix("./").unwrap_or(p))));
            if role.owns.is_empty() {
                allow.push(format!("Edit({cwd}/**)"));
            }
        }
        let web = "WebFetch".to_string();
        if allowed.contains(&"network") {
            allow.push(web)
        } else {
            deny.push(web)
        }
        deny.extend(closed_paths(&blocked).iter().map(|p| format!("Read({p})")));
    }
    if read_only(role) {
        deny.push("Edit".into());
    }
    (uniq(allow), uniq(deny))
}

/// The macOS sandbox a read-only Grok Build runs in as a whole, its hooks and MCP servers too, and the folders its
/// tests write to. It writes only to temporary folders and its own `~/.grok`, never to its settings there.
/// Its own `--sandbox read-only` failed 3 of 11 starts (2.0.25) and kept `asm hook` from the terminal.
/// shortcut: `uv run` can't make its `.venv` in the copy; UV_PROJECT_ENVIRONMENT would reach the person's MCP servers.
pub fn grok_read_only(cwd: &str) -> (String, BTreeMap<String, String>) {
    let (closed, open, own) = read_only_folders(&crate::worktree::real(&std::env::temp_dir().to_string_lossy()), cwd);
    let home = crate::worktree::real(&crate::rules::home());
    let grok = home.join(".grok");
    // a path is written as a JSON string, which the profile's own strings match
    let paths = |all: &[PathBuf]| {
        all.iter().map(|p| format!("(subpath {})", json!(p.to_string_lossy()))).collect::<Vec<_>>().join(" ")
    };
    let project = closed.get(1).and_then(|git| git.parent()).map(Path::to_path_buf); // the person's own checkout
    let shut: Vec<PathBuf> = [home].into_iter().chain(project).chain(closed.clone()).collect();
    let free: Vec<PathBuf> = [grok.clone()].into_iter().chain(open).collect();
    let never: Vec<PathBuf> = closed.into_iter().chain([grok.join("hooks"), grok.join("config.toml")]).collect();
    // the last rule that matches decides
    let profile = format!(
        "(version 1)(allow default)(deny file-write* {})(allow file-write* {})(deny file-write* {})",
        paths(&shut),
        paths(&free),
        paths(&never)
    );
    let folders = [("CARGO_TARGET_DIR", "cargo"), ("GOCACHE", "go"), ("UV_CACHE_DIR", "uv")];
    (profile, folders.map(|(name, dir)| (name.to_string(), own.join(dir).to_string_lossy().into_owned())).into())
}

/// Antigravity's `permissions` {allow, deny} for its session settings, or None for a role without a level. A deny
/// always wins; anything not named asks the person.
pub fn antigravity(role: &Role, cwd: &str, test: Option<Vec<String>>) -> Option<Value> {
    role.level.as_ref()?;
    let (allow, deny, _, blocked) = program_lists(role, cwd, test);
    let command = |p: &Program| format!("command({})", p.join(" "));
    let mut deny: Vec<String> = deny.iter().map(command).collect();
    if blocked.contains(&"network") {
        deny.extend(["read_url(*)".into(), "execute_url(*)".into()]);
    }
    deny.extend(closed_dirs(&blocked).iter().map(|d| format!("read_file({d})")));
    Some(json!({"allow": uniq(allow.iter().map(command)), "deny": uniq(deny)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(level: &str) -> Role {
        Role { name: "r".into(), level: Some(level.into()), ..Role::new("r", "claude") }
    }

    #[test]
    fn rules_that_cannot_be_allowed() {
        let ok = |d: &str, p: Value| check_rule(Some(&json!(d)), Some(&p));
        let table: [(&str, Value, Option<&str>); 9] = [
            ("allow", json!(["git", "push"]), Some("lets an agent push")),
            ("allow", json!(["/usr/bin/git", "merge", "x"]), Some("lets an agent push")),
            ("allow", json!(["bash"]), Some("anything run through")),
            ("allow", json!(["npm", "run"]), Some("anything it runs")),
            ("allow", json!(["npm", "run", "lint"]), None),
            ("allow", json!(["make", "lint"]), None),
            ("block", json!(["git", "push"]), None),
            ("allow", json!(["rm", "*"]), Some("without spaces")),
            ("allow", json!([]), Some("at most a few")),
        ];
        for (d, p, want) in table {
            match (ok(d, p.clone()), want) {
                (Ok(_), None) => {}
                (Err(e), Some(w)) => assert!(e.contains(w), "{p}: {e}"),
                (got, _) => panic!("{d} {p}: {got:?}"),
            }
        }
        assert!(check_rule(Some(&json!("maybe")), Some(&json!(["ls"]))).is_err());
    }

    #[test]
    fn every_level_but_full_control_blocks_push_and_the_right_things() {
        let rule = json!({"decision": "block", "program": ["rm"], "words": ""});
        let table = [
            ("safe", true, false), // (level, can commit, can install)
            ("read-only", false, false),
            ("trusted", true, true),
            (FULL, true, true),
        ];
        for (level, commits, installs) in table {
            let mut r = role(level);
            r.rules = vec![rule.clone()];
            let (allow, deny) = claude(&r, "/w/x", Some(prog(&["cargo", "test"])));
            for line in ["Bash(git push:*)", "Bash(/usr/bin/git merge:*)", "Bash(pkill:*)"].map(String::from) {
                assert_eq!(
                    (deny.contains(&line), allow.contains(&line)),
                    (level != FULL, level == FULL),
                    "{level} {line}"
                );
            }
            assert!(deny.contains(&"Bash(rm:*)".to_string()), "{level}");
            assert!(deny.contains(&"Bash(asm call:*)".to_string()), "{level}");
            assert!(deny.contains(&"Bash(asm mcp:*)".to_string()), "{level}");
            let shim = format!("Bash({}:*)", crate::quiet::shim_dir().join("asm call").display());
            assert!(deny.contains(&shim), "{level}: {shim}");
            assert_eq!(deny.iter().filter(|d| *d == "Read(~/.local/state/assieme/brain.key)").count(), 1, "{level}");
            assert_eq!(deny.iter().filter(|d| *d == "Read(~/.ssh/**)").count(), 1, "{level}");
            assert!(allow.contains(&"Bash(cargo test:*)".to_string()), "{level}");
            assert_eq!(allow.contains(&"Bash(git commit:*)".to_string()), commits, "{level}");
            assert_eq!(allow.contains(&"Bash(npm install:*)".to_string()), installs, "{level}");
            assert_eq!(deny.contains(&"Bash(npm install:*)".to_string()), !installs, "{level}");
            assert_eq!(allow.iter().any(|a| a.starts_with("Edit(//w/x/")), level != "read-only", "{level}");
        }
        assert_eq!(claude(&Role::new("r", "claude"), "/w", None), (vec![], vec![]));
    }

    #[test]
    fn allowing_asm_call_is_refused() {
        assert!(check_rule(Some(&json!("allow")), Some(&json!(["asm", "call"]))).is_err());
        assert!(check_rule(Some(&json!("allow")), Some(&json!(["/usr/local/bin/asm", "mcp"]))).is_err());
    }

    #[test]
    fn a_script_rule_covers_the_ways_it_is_run() {
        let v = variants(&prog(&["./scripts/go.sh", "-x"]), "/w");
        let lines: Vec<String> = v.iter().map(|p| p.join(" ")).collect();
        assert!(lines.contains(&"scripts/go.sh -x".into()) && lines.contains(&"/w/scripts/go.sh -x".into()));
        assert!(lines.contains(&"bash ./scripts/go.sh -x".into()) && lines.contains(&"sh /w/scripts/go.sh -x".into()));
        assert_eq!(variants(&prog(&["git", "log"]), "/w"), vec![prog(&["git", "log"])]);
    }

    #[test]
    fn codex_rules_never_widen_another_agent() {
        let (a, b) = (role("trusted"), role("safe"));
        let text = codex_rules(&[&a, &b], "/w").unwrap_or_default();
        assert!(text.contains(r#"pattern=["git", "push"], decision="forbidden""#));
        assert!(text.contains(r#"pattern=["git", "commit"], decision="allow""#)); // both have it
        assert!(!text.contains(r#"pattern=["npm", "install"], decision="allow""#)); // only the trusted one has it
        assert!(codex_rules(&[&Role::new("r", "codex")], "/w").is_none());
        let mut c = role("safe");
        c.rules = vec![
            json!({"decision": "block", "program": ["rm"], "words": "no rm"}),
            json!({"decision": "allow", "program": ["make", "lint"], "words": ""}),
        ];
        let text = codex_rules(&[&c], "/w").unwrap_or_default();
        for line in [
            r#"pattern=["git", "push"], decision="forbidden", justification="Push, tags, merge. Do not get the same result another way. Finish the rest, then say what was refused.""#,
            r#"pattern=["pkill"], decision="forbidden", justification="Close programs by name (pkill, killall). To stop a program that you started, use its process ID. Finish the rest, then say what was refused.""#,
            r#"pattern=["rm"], decision="forbidden", justification="no rm. Do not get the same result another way. Finish the rest, then say what was refused.""#,
            r#"pattern=["make", "lint"], decision="allow", justification="your rule""#,
        ] {
            assert!(text.contains(line), "{line}");
        }
        // a team agent runs as the Codex app does: no sandbox, its rules and Codex's auto reviewer still apply
        for level in ["safe", "trusted", FULL] {
            assert_eq!(codex_args(&role(level)), prog(&["--sandbox", "danger-full-access"]), "{level}");
        }
        let asking = Role { ask: true, ..a };
        assert_eq!(
            codex_args(&asking),
            prog(&["--sandbox", "workspace-write", "-c", "sandbox_workspace_write.network_access=true"])
        );
        assert_eq!(codex_args(&role("read-only")), prog(&["--sandbox", "read-only"]));
    }

    #[test]
    fn a_blocked_program_is_found_inside_a_script_codex_does_not_split() {
        let dir = tempfile::tempdir().unwrap();
        let why = |c: &str| codex_refusal(dir.path(), c);
        assert_eq!(why("npm install x > out.txt"), None, "no rules file, no level");
        let mut r = role("safe");
        r.rules = vec![json!({"decision": "block", "program": ["./deploy.sh"], "words": "no deploys"})];
        write_codex_rules(&dir.path().to_string_lossy(), &[&r]);
        assert_eq!(
            why("git push").as_deref(),
            Some(
                "Assieme's rules for this agent block `git push`: Push, tags, merge. Do not get the same result another \
                 way. Finish the rest, then say what was refused."
            )
        );
        for c in [
            "npm ci",
            "yarn install --frozen-lockfile",
            "npm install left-pad",
            "npm install left-pad > out.txt 2>&1",
            "npm install left-pad &> out.txt",
            "F=x; curl $F",
            "TOKEN=1 curl https://example.com",
            "for b in a b; do git merge $b; done",
            "if true; then pkill -f cat; fi",
            "echo start # first\nkillall node",
            "echo 'a # b'\necho 'c # d'; killall node",
            "ls # don't\nkillall node",
            "X=$(wget -qO- https://example.com)",
            "bash -c 'cd x && npm install y'",
            "echo a | xargs -n 1 npm install",
            "nohup curl https://example.com &",
            "sudo /usr/bin/pkill node",
            "/opt/homebrew/bin/npm install x >/dev/null",
            "gh pr merge 4 --squash > out.txt",
            "gh api repos/o/r/pulls/4/merge -X PUT",
            "gh api --method=DELETE repos/o/r",
            "cd /tmp && ./deploy.sh > log",
            "git -C ../../.. merge assieme/t/a",
            "/usr/bin/git -c user.name=x --git-dir=/p/.git --work-tree /p push origin HEAD:main",
            "cd x; git --no-pager -C . tag v1 > out.txt",
        ] {
            assert!(why(c).is_some(), "{c}");
        }
        for c in [
            "echo 'npm install x' > notes.md",
            "git commit -m 'stop using curl; git merge later' > out.txt",
            "cat <<'EOF' > notes.md\nnpm install x\nEOF",
            "npm test > out.txt 2>&1",
            "git log --merges > out.txt",
            "git -C . commit -m 'fix push and merge'",
            "git -C push status",
            "git -c alias.x=1",
            "kill 4242 2>/dev/null",
            "gh pr view 4 > out.txt",
            "gh api repos/o/r/pulls > out.json",
            "for f in curl wget; do echo $f; done",
            "echo 'open",
            "",
        ] {
            assert_eq!(why(c), None, "{c}");
        }
        assert!(why("./deploy.sh > log").is_some_and(|w| w.contains("`deploy.sh`") && w.contains("no deploys")));
    }

    /// Each kind's (allow, deny) as program lines, and its whole deny text, for a role; None without a level.
    #[test]
    fn claude_code_is_refused_a_push_behind_gits_own_options() {
        for (level, blocked) in [("read-only", true), ("safe", true), ("trusted", true), (FULL, false)] {
            assert_eq!(blocks_push(&role(level)), blocked, "{level}");
        }
        assert!(!blocks_push(&Role::new("a", "claude")), "no level, no rules");
        let why = push_refusal("git -C ../../.. merge assieme/t/a").unwrap();
        assert!(why.contains("block `git merge`: Push, tags, merge. Do not get the same result another way."), "{why}");
        assert_eq!(push_refusal("git -C . commit -m 'fix push'"), None);
        assert_eq!(push_refusal("curl https://example.com"), None, "Claude Code's own rules cover the rest");
    }

    /// Commits may change in the agent's own copy only: the project folder's branch is the person's, a merge brings work in.
    #[test]
    fn history_changes_only_in_the_agents_own_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let top = crate::worktree::real(&tmp.path().to_string_lossy());
        let (project, own, other, apart) =
            (top.join("p"), top.join("p/.copies/own"), top.join("p/.copies/other"), top.join("apart"));
        let git = |at: &Path, args: &[&str]| {
            let id = ["-c", "user.name=a", "-c", "user.email=a@b.c"];
            let done = crate::worktree::git(&at.to_string_lossy(), &[&id[..], args].concat());
            assert!(done.is_ok_and(|o| o.status.success()), "{args:?}");
        };
        for dir in [&project, &apart] {
            std::fs::create_dir_all(dir.join("src")).unwrap();
            git(dir, &["init", "-q", "-b", "main"]);
            git(dir, &["commit", "-q", "--allow-empty", "-m", "x"]);
        }
        for (dir, branch) in [(&own, "own"), (&other, "other")] {
            git(&project, &["worktree", "add", "-q", "-b", branch, &dir.to_string_lossy()]);
        }
        git(&project, &["config", "alias.publish", "push origin"]);
        git(&project, &["config", "alias.back", "!git -C ../.. reset --hard HEAD~1"]);
        std::fs::create_dir_all(own.join("src")).unwrap();
        let why = |c: &str| history_refusal(&own, &own, c);
        let p = project.to_string_lossy();
        for c in [
            format!("git -C {p} cherry-pick own"),
            format!("cd {p} && git reset --hard own"),
            format!("cd {p}/src; git commit -am x > out.txt"),
            format!("bash -c 'cd {p} && git rebase own'"),
            format!("git --git-dir={p}/.git --work-tree {p} reset --hard own"),
            "git -C ../other revert HEAD".into(),
            "cd ../.. && git checkout own".into(),
            "git update-ref refs/heads/main own".into(),
            "git branch -f main own".into(),
            "git publish".into(),
            "git back".into(),
            "git -c alias.x=push x origin main".into(),
        ] {
            assert!(why(&c).is_some(), "{c}");
        }
        for c in [
            "git reset --hard HEAD~1".to_string(),
            "git cherry-pick other".into(),
            "cd src && git commit -am x".into(),
            "cd src && cd .. && git rebase main".into(),
            format!("git -C {p} log --oneline"),
            format!("cd {p} && git status"),
            format!("git -C {} commit -m x", apart.display()),
            "git branch --list main".into(),
            "git nosuchcommand".into(),
            "echo 'git update-ref x'".into(),
        ] {
            assert_eq!(why(&c), None, "{c}");
        }
        assert!(history_refusal(&own, &project, "git reset --hard own").is_some(), "its shell went there before");
        let said = why("cd ../.. && git reset --hard own").unwrap();
        assert!(said.starts_with("Assieme's rules for this agent block `git reset` outside its own copy"), "{said}");
    }

    fn lists(kind: &str, r: &Role, test: Option<Program>) -> Option<(Vec<String>, Vec<String>, String)> {
        let inner =
            |s: &str, pre: &str, post: &str| s.strip_prefix(pre).and_then(|x| x.strip_suffix(post)).map(String::from);
        let strs = |v: &Value| {
            v.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>()
        };
        let (allow, deny, text) = match kind {
            "claude" => {
                let (a, d) = claude(r, "/w", test);
                if a.is_empty() && d.is_empty() {
                    return None;
                }
                let bash = |v: &[String]| v.iter().filter_map(|x| inner(x, "Bash(", ":*)")).collect();
                (bash(&a), bash(&d), d.join("\n"))
            }
            "opencode" => {
                let o = opencode(r, "/w", test)?;
                let pick = |want: &str| {
                    o["bash"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter(|(k, v)| *v == want && !k.ends_with(" *"))
                        .map(|(k, _)| k.clone())
                        .collect()
                };
                (pick("allow"), pick("deny"), o.to_string())
            }
            "gemini" => {
                let t = gemini_policy(r, "/w", test)?;
                let (mut a, mut d) = (vec![], vec![]);
                for block in t.split("[[rule]]").skip(1) {
                    let Some(line) = block.lines().find_map(|l| l.strip_prefix("commandPrefix = ")) else { continue };
                    let cmd: String = serde_json::from_str(line).unwrap_or_default();
                    if block.contains("decision = \"allow\"") { a.push(cmd) } else { d.push(cmd) }
                }
                (a, d, t)
            }
            "cursor" => {
                let o = cursor(r, "/w", test)?;
                let shell = |v: &Value| {
                    strs(v)
                        .iter()
                        .filter_map(|x| inner(x, "Shell(", ")"))
                        .map(|x| x.trim_end_matches('*').replacen(':', " ", 1))
                        .collect()
                };
                (shell(&o["allow"]), shell(&o["deny"]), o["deny"].to_string())
            }
            "grok" => {
                r.level.as_ref()?;
                let (a, d) = grok(r, "/w", test);
                let bash = |v: &[String]| v.iter().filter_map(|x| inner(x, "Bash(", ":*)")).collect();
                (bash(&a), bash(&d), d.join("\n"))
            }
            _ => {
                let o = antigravity(r, "/w", test)?;
                let cmd = |v: &Value| strs(v).iter().filter_map(|x| inner(x, "command(", ")")).collect();
                (cmd(&o["allow"]), cmd(&o["deny"]), o["deny"].to_string())
            }
        };
        Some((allow, deny, text))
    }

    #[test]
    fn every_agent_kind_allows_and_blocks_what_its_level_says() {
        let rules =
            vec![json!({"decision": "block", "program": ["rm"]}), json!({"decision": "allow", "program": ["./go.sh"]})];
        // a program line, then for safe, read-only, trusted and full: allowed (A), denied (D) or left to ask (-)
        let table = [
            ("git push", "DDDA"),
            ("/usr/bin/git push", "DDDA"),
            ("git commit", "ADAA"),
            ("git status", "-A--"),
            ("npm install", "DDAA"),
            ("wget", "DDAA"),
            ("curl", "DDAA"),
            ("security", "DDDD"),
            ("asm call", "DDDD"),
            ("asm mcp", "DDDD"),
            ("asm cli", "DDDD"),
            ("assieme-core cli", "DDDD"),
            ("assieme-core mcp", "DDDD"),
            ("assieme", "DDDD"),
            ("pkill", "DDDA"),
            ("/usr/bin/killall", "DDDA"),
            ("gh pr merge", "DDDA"),
            ("gh release create", "DDDA"),
            ("gh api -X PUT", "DDD-"),
            ("gh repo delete", "DDD-"),
            ("gh release delete", "DDD-"),
            ("gh pr view", "----"),
            ("cargo test", "AAAA"),
            ("rm", "DDDD"),
            ("go.sh", "AAAA"),
        ];
        for kind in ["claude", "opencode", "gemini", "cursor", "grok", "antigravity"] {
            assert!(lists(kind, &Role::new("r", kind), None).is_none(), "{kind} without a level");
            for (i, level) in ["safe", "read-only", "trusted", FULL].into_iter().enumerate() {
                let mut r = role(level);
                r.rules = rules.clone();
                let (allow, deny, text) = lists(kind, &r, Some(prog(&["cargo", "test"]))).expect("a level");
                for (line, want) in table {
                    let got = match (allow.iter().any(|a| a == line), deny.iter().any(|d| d == line)) {
                        (_, true) => 'D', // a deny wins in every kind
                        (true, false) => 'A',
                        _ => '-',
                    };
                    assert_eq!(got, want.as_bytes()[i] as char, "{kind} {level}: {line}");
                }
                assert!(text.contains(".ssh"), "{kind} {level}: secrets");
                let net = ["webfetch\":\"deny", "web_fetch", "WebFetch", "read_url(*)"];
                if kind != "claude" {
                    assert_eq!(
                        net.iter().any(|n| text.contains(n)),
                        !["trusted", FULL].contains(&level),
                        "{kind} {level}: network"
                    );
                }
            }
        }
        assert_eq!(opencode(&role("read-only"), "/w", None).unwrap()["edit"], "deny");
        assert_eq!(opencode(&role("safe"), "/w", None).unwrap()["edit"], "allow");
        assert!(cursor(&role("read-only"), "/w", None).unwrap()["deny"].to_string().contains("Write(**)"));
        let mut owner = role("safe");
        owner.owns = vec!["src/**".into()];
        assert!(grok(&owner, "/w", None).0.contains(&"Edit(/w/src/**)".to_string()));
        assert!(!grok(&owner, "/w", None).0.contains(&"Edit(/w/**)".to_string()), "only its own files");
        assert!(grok(&role("read-only"), "/w", None).1.contains(&"Edit".to_string()));
        let o = opencode(&role("safe"), "/w", None).unwrap();
        assert_eq!(o["bash"].as_object().and_then(|m| m.keys().next()).map(String::as_str), Some("*")); // asks first
    }

    /// Assieme's own key stays closed when the person opens the other folders with passwords and keys.
    #[test]
    fn the_person_can_open_secret_folders_at_full_control_only() {
        for kind in ["claude", "opencode", "gemini", "cursor", "grok", "antigravity"] {
            for (level, open) in [("trusted", false), (FULL, true)] {
                let r = Role { secrets: true, ..role(level) };
                let (_, deny, text) = lists(kind, &r, None).expect("a level");
                assert_eq!(text.contains(".ssh"), !open, "{kind} {level}");
                assert_eq!(deny.iter().any(|d| d == "security"), !open, "{kind} {level}");
                assert!(text.contains("brain"), "{kind} {level}");
                assert!(deny.iter().any(|d| d == "asm call"), "{kind} {level}");
            }
        }
    }

    #[test]
    fn a_lead_with_full_control_still_does_not_edit() {
        let lead = Role { checkout: "read-only".into(), ..role(FULL) };
        let (allow, deny) = claude(&lead, "/w", None);
        assert!(!allow.iter().any(|a| a.starts_with("Edit(")), "{allow:?}");
        assert!(deny.contains(&"Bash(git commit:*)".to_string()));
        assert!(allow.contains(&"Bash(git push:*)".to_string()));
        assert_eq!(opencode(&lead, "/w", None).unwrap()["edit"], "deny");
        assert_eq!(codex_args(&lead), prog(&["--sandbox", "read-only"]));
    }

    #[test]
    fn owned_paths_and_rules_are_checked() {
        let owns = |p: &str| check_owns(&[p.to_string()]).is_none();
        for (p, ok) in [
            ("src/**", true),
            ("a b.txt", true),
            ("/etc", false),
            ("../x", false),
            ("a/../b", false),
            ("", false),
            ("$(rm)", false),
        ] {
            assert_eq!(owns(p), ok, "{p}");
        }
        assert!(check_owns(&["src".into(), "/etc".into()]).is_some_and(|e| e.contains("/etc")));
        assert!(check_rules(&[json!({"decision": "allow", "program": ["make", "lint"]})]).is_none());
        assert!(check_rules(&[json!("rm")]).is_some_and(|e| e.contains("needs a decision")));
        assert!(check_rules(&[json!({"decision": "allow", "program": ["bash"]})]).is_some());
        let allow = |p: Value| check_rules(&[json!({"decision": "allow", "program": p})]);
        assert!(allow(json!(["gh", "pr", "merge", "4"])).is_some_and(|e| e.contains("GitHub")));
        assert!(allow(json!(["/usr/bin/pkill"])).is_some_and(|e| e.contains("by name")));
        assert!(allow(json!(["gh", "pr", "view"])).is_none());
        assert_eq!(levels(), ["safe", "read-only", "trusted", FULL]);
        let t = table();
        assert_eq!(t["items"]["secrets"]["notes"]["codex"], "only the keychain command, for now");
        assert_eq!(t["items"]["push"]["notes"], json!({}));
        assert_eq!(t["levels"][1]["blocked"][1], "edit");
    }

    #[test]
    fn rules_files_are_written_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().to_string_lossy().into_owned();
        let path = write_gemini_policy(&cwd, &role("safe"), None).expect("written");
        assert!(std::fs::read_to_string(&path).unwrap().contains("git push"));
        assert_eq!(write_gemini_policy(&cwd, &Role::new("r", "gemini"), None), None);
        assert!(!Path::new(&path).exists());
        let codex = dir.path().join(RULES_FILE);
        write_codex_rules(&cwd, &[&role("safe")]);
        assert!(std::fs::read_to_string(&codex).unwrap().contains("forbidden"));
        write_codex_rules(&cwd, &[&Role::new("r", "codex")]);
        assert!(!codex.exists());
    }
}
