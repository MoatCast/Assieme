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
const DESCRIPTION: &str =
    "See and run your Assieme teams: design new ones and act on what needs you. Every change asks you first.";
const GUIDE: &str = include_str!("../assets/guide/team-design.md");

fn write(path: &Path, data: &str) -> Result<(), BrainError> {
    let at = |e: std::io::Error| BrainError::new(format!("Couldn't write {}: {e}.", path.display()));
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))
        .and_then(|()| std::fs::write(path, data))
        .map_err(at)
}

/// Write the marketplace, plugin and extension into `dest` (replacing what was there) for this `asm`.
/// Returns `{market: the marketplace folder, extension: the .mcpb path}`.
pub fn build(dest: &Path) -> Result<Value, BrainError> {
    let exe = std::env::current_exe().map_or_else(|_| "asm".into(), |p| p.to_string_lossy().into_owned());
    // "2": the client asks before each tool of askhook's ASK_TOOLS. An older plugin's "1" asked for an older list.
    let server = json!({"command": exe, "args": ["mcp"], "env": {crate::actions::CLIENT_ASKS: "2"}});
    let _ = std::fs::remove_dir_all(dest);
    let p = dest.join("plugin");
    let json_at = |path: PathBuf, data: Value| write(&path, &format!("{data:#}"));
    json_at(
        dest.join(".claude-plugin/marketplace.json"),
        json!({"name": NAME, "owner": {"name": "Assieme"}, "plugins": [{"name": NAME, "source": "./plugin", "description": DESCRIPTION}]}),
    )?;
    json_at(
        dest.join(".agents/plugins/marketplace.json"),
        json!({"name": NAME, "interface": {"displayName": "Assieme"},
            "plugins": [{"name": NAME, "source": {"source": "local", "path": "./plugin"},
                "policy": {"installation": "AVAILABLE", "authentication": "ON_INSTALL"}, "category": "Developer Tools"}]}),
    )?;
    json_at(
        p.join(".claude-plugin/plugin.json"),
        json!({"name": NAME, "version": "1.0.0", "description": DESCRIPTION, "hooks": "./claude-hooks.json"}),
    )?;
    json_at(p.join(".mcp.json"), json!({"mcpServers": {NAME: server}}))?;
    let hook = format!("{} askhook", shlex::try_quote(&exe).map_or_else(|_| "asm".into(), |q| q.into_owned()));
    json_at(
        p.join("claude-hooks.json"),
        json!({"hooks": {"PreToolUse": [{"matcher": "mcp__.*assieme.*", "hooks": [{"type": "command", "command": hook}]}]}}),
    )?;
    json_at(
        p.join(".codex-plugin/plugin.json"),
        json!({"name": NAME, "version": "1.0.0", "description": DESCRIPTION, "mcpServers": "./codex-mcp.json", "author": {"name": "Assieme"}}),
    )?;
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
    json_at(p.join("codex-mcp.json"), json!({"mcpServers": {NAME: codex}}))?;
    write(
        &p.join("skills/use-assieme/SKILL.md"),
        &format!(
            "---\nname: use-assieme\ndescription: How to see, design and run Assieme teams of Claude Code and Codex agents on this Mac. \
         Use when the person asks about their agents, their teams, or designing a new team.\n---\n\n{}\n",
            GUIDE.trim()
        ),
    )?;
    let extension = dest.join("assieme.mcpb");
    let manifest = json!({"manifest_version": "0.2", "name": NAME, "display_name": "Assieme", "version": "1.0.0",
        "description": DESCRIPTION, "author": {"name": "Assieme"},
        "server": {"type": "binary", "entry_point": exe, "mcp_config": server}, "tools_generated": true});
    let zipped = || -> zip::result::ZipResult<()> {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&extension)?);
        z.start_file("manifest.json", zip::write::SimpleFileOptions::default())?;
        z.write_all(format!("{manifest:#}").as_bytes())?;
        z.finish().map(drop)
    };
    zipped().map_err(|e| BrainError::new(format!("Couldn't write {}: {e}.", extension.display())))?;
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
}
