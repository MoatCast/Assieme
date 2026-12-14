//! `asm brain`'s table of methods: `brain.snapshot` and who asked.
//!
//! The socket itself, the 15-second loop and the error form are `server`. This is what the app reads.
use crate::prelude::*;
use crate::server::{Call, Handler};
use crate::{launch, limits, settings, setup, status, team, teammap};
use serde_json::json;
use std::cell::Cell;

thread_local! {
    static BY: Cell<By> = const { Cell::new(By::You) };
}

/// Who asked for the request this thread is serving: the assistant (step 18a, through the MCP server) or the person.
pub fn caller() -> By {
    BY.get()
}

/// A handler that says who asked while it runs, for `caller`.
pub fn tracked(h: Handler) -> Handler {
    Box::new(move |params: Value, call: &Call| {
        BY.set(call.by);
        let out = h(params, call);
        BY.set(By::You);
        out
    })
}

/// One request's reply.
pub fn handle(request: &Value, handlers: &Methods) -> Value {
    handlers.reply(request.to_string().as_bytes())
}

/// What the app reads: every agent, the teams, the queue and the plan limits.
pub fn snapshot(
    claude_dir: &Path,
    codex_dir: &Path,
    now: Timestamp,
    rt: &Runtime,
    starting: Vec<Value>,
) -> Result<Value, BrainError> {
    let teams = team::status(rt, None).unwrap_or_default(); // the assieme core isn't running: no Assieme teams yet
    teammap::note_folders(&teams); // before the logs: reading one can read its agent's folder
    let all = status::LIVE.get(claude_dir, codex_dir, now, std::time::Instant::now());
    let agents: Vec<Agent> = all.iter().filter(|a| !teammap::is_own_session(a)).cloned().collect();
    let (_, alerts) = status::summary(&agents);
    let st = settings::load(None);
    let groups = st["groups"].as_object().cloned().unwrap_or_default();
    let live_cwds = teammap::assieme_cwds(&teams, now.as_millisecond().max(0) as u64);
    // Agents started outside Assieme show as teams only when Settings › Teams asks for them.
    let shown =
        if st["show_found_teams"] == true { teammap::found_groups(&agents, &groups, &live_cwds) } else { vec![] };
    let mut found: Vec<String> = shown.into_iter().map(|(name, _)| name).collect();
    found.sort();
    let clis: Map<String, Value> = launch::CLIS
        .iter()
        .chain(&[("asm", "asm")])
        .map(|(k, v)| (k.to_string(), setup::agent_path(v).is_some().into()))
        .collect();
    let rows = agents.iter().map(|a| {
        let mut row = a.as_dict(now);
        row["cwd"] = json!(a.cwd);
        row
    });
    Ok(json!({"at": crate::quiet::stamp(now), "clis": clis, "agents": rows.collect::<Vec<_>>(),
              "found_teams": found, "first_run_done": st["first_run_done"], "alerts": alerts,
              "queue": status::owner_queue(&agents, now), "stalls": status::stalls(&agents, now), "teams": teams,
              "starting": starting, "limits": limits::read(claude_dir, codex_dir, now)?}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{ENV, Temp};
    use crate::util::lock;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    /// While macOS asks for access to Documents, git and a read in there wait for the answer: here git sleeps, and the
    /// project's settings are a pipe nobody writes to.
    #[test]
    fn the_snapshot_never_waits_on_an_outside_agent_s_documents_folder() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bin, project) = (tmp.0.join("bin"), tmp.0.join("Documents/shop"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(project.join(".claude")).unwrap();
        let pipe = project.join(".claude/settings.json");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        let asked = tmp.0.join("git-asked");
        std::fs::write(bin.join("git"), format!("#!/bin/sh\ntouch '{}'\nexec sleep 20\n", asked.display())).unwrap();
        std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: every test that sets these variables holds testkit::ENV; the rest only read them
        unsafe {
            std::env::set_var("HOME", &tmp.0);
            std::env::set_var("XDG_STATE_HOME", tmp.state());
            std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));
        }
        let now = status::now_utc();
        let rows = [
            json!({"type": "user", "timestamp": now.to_string(), "cwd": project, "message": {"content": "go"}}),
            json!({"type": "assistant", "timestamp": now.to_string(), "message": {"content": [
                {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "frob x"}}]}}),
            json!({"type": "user", "timestamp": now.to_string(), "message": {"content": [{"type": "tool_result",
                "tool_use_id": "t1", "is_error": true,
                "content": "Permission to use Bash with command frob x has been denied."}]}}),
        ];
        let claude = tmp.0.join("claude");
        std::fs::create_dir_all(claude.join("-shop")).unwrap();
        std::fs::write(claude.join("-shop/s1.jsonl"), rows.map(|r| format!("{r}\n")).concat()).unwrap();

        teammap::guard_folders();
        let (codex, rt) = (tmp.0.join("codex"), Runtime::new("t", Some(tmp.0.join("no-core.sock"))));
        let first = move || {
            let (claude, codex, rt) = (claude.clone(), codex.clone(), rt.clone());
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || tx.send(snapshot(&claude, &codex, now, &rt, vec![]).unwrap()));
            rx.recv_timeout(Duration::from_secs(10)).expect("the snapshot waited")
        };
        assert_eq!(first()["agents"][0]["cwd"], json!(project));
        assert!(!asked.exists(), "git ran in a folder macOS asks about");

        // Settings › Teams shows found teams: their folders are asked about, and the snapshot still does not wait.
        settings::set_value("show_found_teams", &json!(true), None).unwrap();
        assert_eq!(first()["found_teams"], json!(["shop"]));

        let at = |cwd: &std::path::Path| teammap::asks_first(Some(&cwd.to_string_lossy()));
        assert!(at(&project) && !at(&tmp.0.join("code/shop")));
        assert!(!at(&project.join(".assieme/worktrees/builder")), "an Assieme agent's copy");
        teammap::note_folders(&[json!({"cwd": project})]);
        assert!(
            !at(&project.join("sub")) && at(&tmp.0.join("Documents/shop-2")),
            "an Assieme agent works in shop only"
        );
    }
}
