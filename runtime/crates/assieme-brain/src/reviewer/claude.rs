//! The reviewer asking the person's Claude Code plan: no tools, no settings, no MCP servers, from an empty folder, and
//! never Codex (its answer would be a different reviewer than the one the person chose).
use crate::ask::AskError;
use crate::prelude::*;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

pub const CLAUDE_MODEL: &str = "haiku";
pub const CLAUDE_EFFORT: &str = "low";

/// `claude -p --output-format json --tools "" --strict-mcp-config --no-session-persistence --setting-sources ""
/// --safe-mode --model haiku --effort low --json-schema <schema> --append-system-prompt <system>`, the bundle on stdin, run from a
/// fresh empty temporary folder that is removed after; no Codex fallback.
pub fn ask(system: &str, user: &str, schema: &Value) -> Result<Value, AskError> {
    ask_with(crate::setup::agent_path("claude"), system, user, schema)
}

fn ask_with(program: Option<PathBuf>, system: &str, user: &str, schema: &Value) -> Result<Value, AskError> {
    let err = |message: String| AskError { message, missing: false };
    let Some(program) = program else {
        return Err(AskError { message: "Claude Code is not installed.".into(), missing: true });
    };
    let dir = tempfile::tempdir().map_err(|e| err(e.to_string()))?;
    let mut cmd = Command::new(program);
    cmd.args([
        "-p",
        "--output-format",
        "json",
        "--tools",
        "",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--safe-mode",
    ])
    .args(["--setting-sources", "", "--model", CLAUDE_MODEL, "--effort", CLAUDE_EFFORT])
    .args(["--json-schema", &schema.to_string(), "--append-system-prompt", system])
    .current_dir(dir.path())
    // the person's own environment stays (their auth is their plan), minus agent-session markers
    .env_clear()
    .envs(crate::runtime::clean_env(&std::env::vars().collect()));
    let timeout = Duration::from_secs(super::net::CALL_TIMEOUT_S);
    let out = crate::setup::run(cmd, Some(user.as_bytes().to_vec()), timeout)
        .map_err(|e| err(e.to_string()))?
        .ok_or_else(|| err(format!("no answer within {} seconds.", super::net::CALL_TIMEOUT_S)))?;
    if !out.status.success() {
        return Err(err(format!("Claude Code stopped with exit {}.", out.status.code().unwrap_or(-1))));
    }
    match serde_json::from_slice::<Value>(&out.stdout) {
        Ok(mut v) if v.get("structured_output").is_some_and(Value::is_object) => Ok(v["structured_output"].take()),
        _ => Err(err("Claude Code gave no structured answer.".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    /// A fake `claude` that records its argv and folder to `<dir>/seen`, then prints `body`.
    fn fake(dir: &std::path::Path, body: &str) -> PathBuf {
        let p = dir.join("claude");
        let script = format!(
            "#!/bin/sh\n{{ pwd; for a in \"$@\"; do echo \"[$a]\"; done; }} > '{}/seen'\ncat >/dev/null\necho '{body}'\n",
            dir.display()
        );
        std::fs::write(&p, script).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn the_call_has_no_tools_and_loads_no_settings() {
        let d = tempfile::tempdir().unwrap();
        let p = fake(d.path(), r#"{"structured_output":{"verdict":"cannot_tell"}}"#);
        ask_with(Some(p), "SYS", "USER", &json!({"type": "object"})).unwrap();
        let seen = std::fs::read_to_string(d.path().join("seen")).unwrap();
        let (cwd, argv) = seen.split_once('\n').unwrap();
        for flag in [
            "[-p]",
            "[--tools]",
            "[--strict-mcp-config]",
            "[--no-session-persistence]",
            "[--setting-sources]",
            "[--safe-mode]",
            "[haiku]",
            "[low]",
            "[SYS]",
        ] {
            assert!(argv.contains(flag), "{flag} missing in {argv}");
        }
        assert!(argv.contains("[]\n"), "empty --tools / --setting-sources value missing");
        assert_eq!(argv.matches("[]\n").count(), 2);
        assert!(!std::path::Path::new(cwd).exists(), "{cwd} should be removed");
        assert_ne!(std::path::Path::new(cwd), std::env::current_dir().unwrap().as_path());
    }

    #[test]
    fn no_codex_fallback() {
        let d = tempfile::tempdir().unwrap();
        let claude = d.path().join("claude");
        let codex = d.path().join("codex");
        std::fs::write(&claude, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::write(&codex, format!("#!/bin/sh\ntouch '{}/ran'\n", d.path().display())).unwrap();
        for p in [&claude, &codex] {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(ask_with(Some(claude), "s", "u", &json!({})).is_err());
        assert!(!d.path().join("ran").exists());
        assert!(ask_with(None, "s", "u", &json!({})).unwrap_err().missing);
    }

    #[test]
    fn the_structured_answer_is_returned() {
        let d = tempfile::tempdir().unwrap();
        let p = fake(d.path(), r#"{"structured_output":{"verdict":"cannot_tell"}}"#);
        assert_eq!(ask_with(Some(p), "s", "u", &json!({})).unwrap(), json!({"verdict": "cannot_tell"}));
    }
}
