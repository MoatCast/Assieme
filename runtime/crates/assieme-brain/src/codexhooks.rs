//! The hooks Codex asks the person to review before they run ("Hooks need review"), read from Codex itself
//! (`codex app-server`, `hooks/list`), so a session can show the person each command before it trusts them.
use crate::prelude::*;
use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

const AT_MOST: Duration = Duration::from_secs(10);

pub struct Hook {
    pub event: String,
    pub command: String,
    pub source: PathBuf,
}

/// The hooks waiting for review in `cwd`, as the Codex running `argv` sees them; None for an agent that isn't Codex on
/// this Mac (one in a container has other hooks) or when Codex can't say.
pub fn pending(cwd: &Path, argv: &[String]) -> Option<Vec<Hook>> {
    let codex = argv.first().filter(|a| Path::new(a.as_str()).file_name().is_some_and(|f| f == "codex"))?;
    if cfg!(test) {
        return None;
    }
    // the same -c pairs as the agent: they turn plugins, and so their hooks, on and off
    let mut args = vec!["app-server".to_string()];
    for pair in argv.windows(2).filter(|w| w[0] == "-c" || w[0] == "--config") {
        args.extend(["-c".into(), pair[1].clone()]);
    }
    let mut child = Command::new(codex)
        .args(&args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let (tx, rx) = std::sync::mpsc::channel();
    let folder = cwd.to_string_lossy().into_owned();
    std::thread::spawn(move || {
        let (Some(mut stdin), Some(stdout)) = (stdin, stdout) else { return };
        let mut send = |m: Value| writeln!(stdin, "{m}").is_ok();
        let lines = BufReader::new(stdout).lines();
        let started = send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"clientInfo": {"name": "assieme", "version": env!("CARGO_PKG_VERSION")}}}))
            && send(json!({"jsonrpc": "2.0", "method": "initialized"}))
            && send(json!({"jsonrpc": "2.0", "id": 2, "method": "hooks/list", "params": {"cwds": [folder]}}));
        if !started {
            return;
        }
        for line in lines.map_while(Result::ok) {
            if let Ok(m) = serde_json::from_str::<Value>(&line)
                && m["id"] == 2
            {
                let _ = tx.send(m);
                return;
            }
        }
    });
    let got = rx.recv_timeout(AT_MOST).ok();
    let _ = child.kill();
    let _ = child.wait();
    parse(&got?)
}

/// The enabled hooks that need review (untrusted or modified); None when one has no command or Codex reports errors.
pub fn parse(reply: &Value) -> Option<Vec<Hook>> {
    let result = reply.get("result").unwrap_or(reply);
    let mut out = vec![];
    for entry in result["data"].as_array()? {
        if entry["errors"].as_array().is_some_and(|e| !e.is_empty()) {
            return None;
        }
        for h in entry["hooks"].as_array().into_iter().flatten() {
            let needs = matches!(h["trustStatus"].as_str(), Some("untrusted" | "modified"));
            if h["enabled"] != true || !needs {
                continue;
            }
            out.push(Hook {
                event: h["eventName"].as_str().unwrap_or("").to_string(),
                command: h["command"].as_str().filter(|c| !c.trim().is_empty())?.to_string(),
                source: PathBuf::from(h["sourcePath"].as_str()?),
            });
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/codex_hooks_list.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn parse_keeps_only_hooks_that_need_review() {
        let got = parse(&recorded()).unwrap();
        let seen: Vec<(&str, &str)> = got.iter().map(|h| (h.event.as_str(), h.command.as_str())).collect();
        assert_eq!(seen, [("stop", "echo probe-hook-two-changed"), ("preToolUse", "./check.sh")]);
        assert_eq!(got[1].source, Path::new("/Users/me/proj/.codex/hooks.json"));
        let mut no_command = recorded();
        no_command["result"]["data"][0]["hooks"][2].as_object_mut().unwrap().remove("command");
        assert!(parse(&no_command).is_none());
        let mut failed = recorded();
        failed["result"]["data"][0]["errors"] = json!([{"message": "bad hooks.json"}]);
        assert!(parse(&failed).is_none());
    }

    #[test]
    fn only_codex_on_this_mac_is_asked() {
        assert!(pending(Path::new("/"), &["docker".into(), "run".into()]).is_none());
    }
}
