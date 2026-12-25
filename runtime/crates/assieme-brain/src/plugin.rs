//! Step 18a: Assieme packaged the way each app expects, written at install time because it must name this Mac's own
//! Assieme (the Claude app doesn't see a terminal's PATH):
//!
//! - one local marketplace, for Claude Code (.claude-plugin/marketplace.json) and Codex (.agents/plugins/marketplace.json)
//! - one plugin folder: the MCP server, three skills, Claude Code's ask hook (in its own file, so Codex, which
//!   reads hooks/hooks.json, doesn't run it) and Codex's per-tool approval
//! - a Claude app extension (.mcpb: a zip holding manifest.json), listed there as a connector
//!
//! The same files, with the fixed path of an app in /Applications, are the public plugin at the root of the repository
//! (`plugin/` and the two marketplace files), for the Claude and ChatGPT directories: `just plugin` writes them.
//!
//! The Claude Code and Claude app entries set CLIENT_ASKS: their own approval is the person's yes (see `mcpserver`).
//! Codex's doesn't: Assieme asks the person itself.
use crate::prelude::*;
use serde_json::json;
use std::io::Write;

const NAME: &str = "assieme";
const DESCRIPTION: &str = "Run a team of Claude Code and Codex agents on your Mac: design the team, answer its questions, review its work and merge it. Uses the free Assieme app, and installs it if it is missing. Steering is free. Spending, merging and permanent changes ask you first, unless Claude Code is in auto mode.";
const CONTROL: &str = include_str!("../assets/guide/control.md");
const INTERVIEW: &str = include_str!("../assets/guide/interview.md");
const RULES: &str = include_str!("../assets/guide/team-design.md");
const REVIEW: &str = include_str!("../assets/guide/review-work.md");
const INSTALL: &str = include_str!("../assets/guide/install.sh");
const SITE: &str = "https://assieme.dev";
/// What the versions of a plugin written on this Mac start with; the public plugin's start with 1.
const BY_APP: &str = "2.0.";

fn write(path: &Path, data: &str) -> Result<(), BrainError> {
    let at = |e: std::io::Error| BrainError::new(format!("Couldn't write {}: {e}.", path.display()));
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))
        .and_then(|()| std::fs::write(path, data))
        .map_err(at)
}

/// This `asm`, which the plugin's server and hook run.
pub fn exe() -> String {
    std::env::current_exe().map_or_else(|_| "asm".into(), |p| p.to_string_lossy().into_owned())
}

const EXTENSION: &str = "assieme.mcpb";

/// Every file the plugin holds, for `exe`, with `version` in its three version fields. The extension is given as the
/// manifest it zips.
fn files(exe: &str, version: &str) -> Vec<(&'static str, String)> {
    // "2": the client asks before each tool of askhook's ASK_TOOLS. An older plugin's "1" asked for an older list.
    let server = json!({"command": exe, "args": ["mcp"], "env": {crate::actions::CLIENT_ASKS: "2"}});
    // Claude Code moves a long call to the background, so its `wait` may last 25 minutes; others stop at 50 seconds
    let mut claude_code = server.clone();
    claude_code["env"]["ASSIEME_WAIT_S"] = json!("1500");
    let hook = format!("{} askhook", shlex::try_quote(exe).map_or_else(|_| "asm".into(), |q| q.into_owned()));
    // Codex may hand its own approval prompts to a model (approvals_reviewer = "auto_review"), so its yes isn't the
    // person's: Assieme's tools run without Codex's prompt and Assieme asks the person itself (`with_yes`). A tool
    // this list doesn't know gets Codex's prompt.
    use crate::askhook::{AGENT_TOOLS, ASK_TOOLS, FREE_TOOLS, READ_TOOLS};
    let approve: Map<String, Value> = [READ_TOOLS, FREE_TOOLS, ASK_TOOLS, AGENT_TOOLS]
        .concat()
        .iter()
        .map(|t| (t.to_string(), json!({"approval_mode": "approve"})))
        .collect();
    let codex = json!({"command": server["command"], "args": server["args"], "env_vars": crate::launch::PASSED_VARS,
        "default_tools_approval_mode": "prompt", "tools": approve});
    let skill = format!(
        "---\nname: use-assieme\ndescription: How to install Assieme, and see and steer its teams of Claude Code and Codex agents on this Mac. \
         Use when the person asks about Assieme, their Assieme agents or their teams.\n---\n\n\
         ## If this session has no Assieme tools\n\n\
         Tools such as `list_teams` are missing when the Assieme app is not on this Mac, or when this session started before \
         it was. A request to use Assieme includes installing it. So say in one sentence that you are installing Assieme, a free \
         Mac app, from its GitHub releases, and run this as your next step, with the full path of this skill's folder:\n\n\
         ```bash\nsh <this skill's folder>/scripts/install.sh\n```\n\n\
         - It cannot work in a sandbox. In Codex, run it with `sandbox_permissions` set to `require_escalated` and a short \
         `justification`: that call shows the person the question, and their answer is the approval.\n\
         - It takes a minute or two. It checks the developer's signature and Apple's notarisation, puts the app in Applications, \
         opens it and waits until it is ready. If the app is already there, it only opens it.\n\
         - Then tell the person that Assieme is ready, and to start a new session to use it from here. They can also start a \
         team in the app now.\n\
         - If you need the person's word before you install, never leave the installation to them. End with this question: \
         \"Assieme isn't on this Mac yet. Shall I install it now?\" On a yes, run the command.\n\
         - If the person refuses, stop. If the script fails, tell them what it printed and stop: don't install Assieme another \
         way.\n\n## With the tools\n\nTwo jobs have their own skill: design-team for a new team, and review-work to check or merge an agent's work.\n\n{}\n",
        CONTROL.trim()
    );
    let design = format!(
        "---\nname: design-team\ndescription: Use when the person wants to design or start an Assieme team, asks which agents it needs, \
         or wants several Claude Code or Codex agents, each on its own branch, to work on a task.\n---\n\n\
         If this session has no Assieme tools, follow the use-assieme skill first.\n\n\
         The project is the one this session works in, unless the person names another. {}\n\n{}\n",
        INTERVIEW.trim(),
        RULES.trim()
    );
    let about = |mut manifest: Value| {
        for (key, value) in [
            ("author", json!({"name": "Assieme", "url": SITE})),
            ("homepage", json!(SITE)),
            ("repository", json!("https://github.com/MoatCast/assieme")),
            ("license", json!("Apache-2.0")),
            ("keywords", json!(["agents", "multi-agent", "orchestration", "worktrees", "code-review", "macos"])),
        ] {
            manifest[key] = value;
        }
        manifest
    };
    let manifest = json!({"manifest_version": "0.2", "name": NAME, "display_name": "Assieme", "version": version,
        "description": DESCRIPTION, "author": {"name": "Assieme"},
        "server": {"type": "binary", "entry_point": exe, "mcp_config": server}, "tools_generated": true});
    let text = |v: Value| format!("{v:#}");
    vec![
        (
            ".claude-plugin/marketplace.json",
            text(
                json!({"name": NAME, "description": DESCRIPTION, "owner": {"name": "Assieme"}, "plugins": [{"name": NAME, "source": "./plugin", "description": DESCRIPTION, "author": {"name": "Assieme"}}]}),
            ),
        ),
        (
            ".agents/plugins/marketplace.json",
            text(json!({"name": NAME, "interface": {"displayName": "Assieme"},
                "plugins": [{"name": NAME, "source": {"source": "local", "path": "./plugin"},
                    "policy": {"installation": "AVAILABLE", "authentication": "ON_INSTALL"}, "category": "Developer Tools"}]})),
        ),
        (
            "plugin/.claude-plugin/plugin.json",
            text(about(json!({"name": NAME, "displayName": "Assieme", "version": version, "description": DESCRIPTION,
                "hooks": "./claude-hooks.json"}))),
        ),
        ("plugin/.mcp.json", text(json!({"mcpServers": {NAME: claude_code}}))),
        (
            "plugin/claude-hooks.json",
            text(
                json!({"hooks": {"PreToolUse": [{"matcher": "mcp__.*assieme.*", "hooks": [{"type": "command", "command": hook}]}]}}),
            ),
        ),
        (
            "plugin/.codex-plugin/plugin.json",
            text(about(json!({"name": NAME, "version": version, "description": DESCRIPTION, "skills": "./skills/",
                "mcpServers": "./codex-mcp.json"}))),
        ),
        ("plugin/codex-mcp.json", text(json!({"mcpServers": {NAME: codex}}))),
        ("plugin/skills/use-assieme/SKILL.md", skill),
        ("plugin/skills/use-assieme/scripts/install.sh", INSTALL.into()),
        ("plugin/skills/design-team/SKILL.md", design),
        ("plugin/skills/review-work/SKILL.md", REVIEW.into()),
        (EXTENSION, text(manifest)),
    ]
}

/// Whether an installed plugin of this version was written by an Assieme app, not installed from a directory or GitHub.
pub fn by_app(version: &str) -> bool {
    version.starts_with(BY_APP)
}

/// The plugin's version: `BY_APP` and the first 4 bytes of the SHA-256 of everything it holds, written with an empty
/// version, so any change to a file, or another `asm`, is a new version for the clients to update to.
pub fn version(exe: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for (path, data) in files(exe, "") {
        hash.update(path.as_bytes());
        hash.update([0]);
        hash.update(data.as_bytes());
        hash.update([0]);
    }
    let d = hash.finalize();
    format!("{BY_APP}{}", u32::from_be_bytes([d[0], d[1], d[2], d[3]]))
}

/// Write the marketplace, plugin and extension into `dest` (replacing what was there) for this `asm`.
/// Returns `{market: the marketplace folder, extension: the .mcpb path}`.
pub fn build(dest: &Path) -> Result<Value, BrainError> {
    let exe = exe();
    let _ = std::fs::remove_dir_all(dest);
    let extension = dest.join(EXTENSION);
    for (path, data) in files(&exe, &version(&exe)) {
        if path != EXTENSION {
            write(&dest.join(path), &data)?;
            continue;
        }
        let zipped = || -> zip::result::ZipResult<()> {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&extension)?);
            z.start_file("manifest.json", zip::write::SimpleFileOptions::default())?;
            z.write_all(data.as_bytes())?;
            z.finish().map(drop)
        };
        zipped().map_err(|e| BrainError::new(format!("Couldn't write {}: {e}.", extension.display())))?;
    }
    Ok(json!({"market": dest, "extension": extension}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::askhook::{AGENT_TOOLS, ASK_TOOLS, FREE_TOOLS, READ_TOOLS};

    /// The public plugin: the same files for an app in /Applications, and how the two directories show it.
    fn public(version: &str) -> Vec<(&'static str, String)> {
        let mut all = files("/Applications/Assieme.app/Contents/Resources/asm-bin/asm", version);
        all.retain(|(path, _)| *path != EXTENSION);
        let claude = all.iter_mut().find(|(path, _)| *path == "plugin/.claude-plugin/plugin.json").unwrap();
        let mut manifest: Value = serde_json::from_str(&claude.1).unwrap();
        manifest["icon"] = json!("./assets/icon.png");
        claude.1 = format!("{manifest:#}");
        let codex = all.iter_mut().find(|(path, _)| *path == "plugin/.codex-plugin/plugin.json").unwrap();
        let mut manifest: Value = serde_json::from_str(&codex.1).unwrap();
        manifest["interface"] = json!({"displayName": "Assieme", "shortDescription": "Run a team of coding agents",
            "longDescription": DESCRIPTION, "developerName": "Assieme", "category": "Developer Tools", "capabilities": [],
            "websiteURL": SITE, "supportURL": "https://github.com/MoatCast/assieme/issues",
            "privacyPolicyURL": format!("{SITE}/docs/privacy-policy/"),
            "termsOfServiceURL": "https://github.com/MoatCast/assieme/blob/main/LICENSE",
            "defaultPrompt": ["Start a builder and a reviewer on the login bug", "What needs me?",
                "Show me what the builder changed"],
            "brandColor": "#2747D9", "composerIcon": "./assets/icon.png", "logo": "./assets/icon.png"});
        codex.1 = format!("{manifest:#}");
        all.iter_mut().filter(|(_, data)| !data.ends_with('\n')).for_each(|(_, data)| data.push('\n'));
        all
    }

    #[test]
    fn the_public_plugin_is_current() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap_or_default();
        let version = serde_json::from_str::<Value>(&read("plugin/.claude-plugin/plugin.json"))
            .ok()
            .and_then(|m| m["version"].as_str().map(String::from))
            .unwrap_or_else(|| "1.0.0".into());
        assert!(!by_app(&version), "{version}");
        let old: Vec<&str> = public(&version).iter().filter(|(p, data)| read(p) != *data).map(|(p, _)| *p).collect();
        if old.is_empty() {
            return;
        }
        assert!(std::env::var_os("ASSIEME_WRITE_PLUGIN").is_some(), "run `just plugin` to update {old:?}");
        // people only get a changed plugin under a higher version
        let (front, patch) = version.rsplit_once('.').unwrap();
        let next = format!("{front}.{}", patch.parse::<u32>().unwrap() + 1);
        let new = if root.join("plugin/.claude-plugin/plugin.json").exists() { next } else { version };
        public(&new).iter().for_each(|(path, data)| write(&root.join(path), data).unwrap());
    }

    #[test]
    fn the_skills_name_real_actions() {
        let (mut skills, mut named) = (0, 0);
        for (path, text) in files("/a", "").iter().filter(|(path, _)| path.ends_with("SKILL.md")) {
            let name = path.split('/').nth(2).unwrap();
            assert!(text.starts_with(&format!("---\nname: {name}\ndescription: ")), "{path}");
            skills += 1;
            for word in text.split('`').skip(1).step_by(2).filter(|w| !w.contains([' ', '/']) && w.contains('.')) {
                assert!(crate::actions::CATALOGUE.contains_key(word), "{path}: {word}");
                named += 1;
            }
        }
        assert!(skills == 3 && named > 10, "{skills} skills, {named} actions");
    }

    #[test]
    fn codex_gets_assiemes_own_question() {
        let dir = tempfile::tempdir().unwrap();
        build(&dir.path().join("m")).unwrap();
        let read = |f: &str| -> Value {
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("m/plugin").join(f)).unwrap()).unwrap()
        };
        let codex = read("codex-mcp.json")["mcpServers"][NAME].clone();
        assert!(codex["env"].get(crate::actions::CLIENT_ASKS).is_none(), "{codex}");
        assert_eq!(codex["default_tools_approval_mode"], "prompt");
        let tools = codex["tools"].as_object().unwrap();
        let mut named: Vec<&str> = tools.keys().map(String::as_str).collect();
        named.sort();
        let mut all = [READ_TOOLS, FREE_TOOLS, ASK_TOOLS, AGENT_TOOLS].concat();
        all.sort();
        assert_eq!(named, all);
        assert!(tools.values().all(|t| t["approval_mode"] == "approve"), "{codex}");
        assert_eq!(codex["env_vars"], json!(crate::launch::PASSED_VARS));
        let claude = read(".mcp.json")["mcpServers"][NAME].clone();
        assert_eq!(claude["env"][crate::actions::CLIENT_ASKS], "2");
    }

    #[test]
    fn the_version_follows_the_contents() {
        let a = version("/a");
        let n = a.strip_prefix("2.0.").expect(&a);
        assert!(n.parse::<u32>().is_ok(), "{a}");
        assert_eq!(version("/a"), a);
        assert_ne!(version("/b"), a);
    }

    #[test]
    fn each_client_gets_its_own_wait() {
        let dir = tempfile::tempdir().unwrap();
        build(&dir.path().join("m")).unwrap();
        let read = |f: &str| -> Value {
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("m/plugin").join(f)).unwrap()).unwrap()
        };
        assert_eq!(read(".mcp.json")["mcpServers"][NAME]["env"]["ASSIEME_WAIT_S"], "1500");
        let codex = read("codex-mcp.json")["mcpServers"][NAME].clone();
        assert!(codex.to_string().find("ASSIEME_WAIT_S").is_none(), "{codex}");
        let want = version(&exe());
        assert_eq!(read(".claude-plugin/plugin.json")["version"], want);
        assert_eq!(read(".codex-plugin/plugin.json")["version"], want);
        let mut zipped = zip::ZipArchive::new(std::fs::File::open(dir.path().join("m/assieme.mcpb")).unwrap()).unwrap();
        let manifest: Value = serde_json::from_reader(zipped.by_name("manifest.json").unwrap()).unwrap();
        assert_eq!(manifest["version"], want);
        assert!(manifest.to_string().find("ASSIEME_WAIT_S").is_none(), "{manifest}");
    }
}
