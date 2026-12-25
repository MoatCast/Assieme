//! Step 18a: Assieme packaged the way each app expects, written at install time because it must name this Mac's own
//! Assieme (the Claude app doesn't see a terminal's PATH):
//!
//! - one local marketplace, for Claude Code (.claude-plugin/marketplace.json) and Codex (.agents/plugins/marketplace.json)
//! - one plugin folder: the MCP server, a "Use Assieme" skill, Claude Code's ask hook (in its own file, so Codex, which
//!   reads hooks/hooks.json, doesn't run it) and Codex's per-tool approval
//! - a Claude app extension (.mcpb: a zip holding manifest.json), listed there as a connector
//!
//! The Claude Code and Claude app entries set CLIENT_ASKS: their own approval is the person's yes (see `mcpserver`).
//! Codex's doesn't: Assieme asks the person itself.
use crate::prelude::*;
use serde_json::json;
use std::io::Write;

const NAME: &str = "assieme";
const DESCRIPTION: &str = "See and run your Assieme teams: design new ones and act on what needs you. Steering is free. Spending, merging and permanent changes ask you first, unless Claude Code is in auto mode.";
const GUIDE: &str = include_str!("../assets/guide/team-design.md");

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
        "---\nname: use-assieme\ndescription: How to see, design and run Assieme teams of Claude Code and Codex agents on this Mac. \
         Use when the person asks about their agents, their teams, or designing a new team.\n---\n\n{}\n",
        GUIDE.trim()
    );
    let manifest = json!({"manifest_version": "0.2", "name": NAME, "display_name": "Assieme", "version": version,
        "description": DESCRIPTION, "author": {"name": "Assieme"},
        "server": {"type": "binary", "entry_point": exe, "mcp_config": server}, "tools_generated": true});
    let text = |v: Value| format!("{v:#}");
    vec![
        (
            ".claude-plugin/marketplace.json",
            text(
                json!({"name": NAME, "owner": {"name": "Assieme"}, "plugins": [{"name": NAME, "source": "./plugin", "description": DESCRIPTION}]}),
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
            text(json!({"name": NAME, "version": version, "description": DESCRIPTION, "hooks": "./claude-hooks.json"})),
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
            text(
                json!({"name": NAME, "version": version, "description": DESCRIPTION, "mcpServers": "./codex-mcp.json", "author": {"name": "Assieme"}}),
            ),
        ),
        ("plugin/codex-mcp.json", text(json!({"mcpServers": {NAME: codex}}))),
        ("plugin/skills/use-assieme/SKILL.md", skill),
        (EXTENSION, text(manifest)),
    ]
}

/// The plugin's version: `2.0.` and the first 4 bytes of the SHA-256 of everything it holds, written with an empty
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
    format!("2.0.{}", u32::from_be_bytes([d[0], d[1], d[2], d[3]]))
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
