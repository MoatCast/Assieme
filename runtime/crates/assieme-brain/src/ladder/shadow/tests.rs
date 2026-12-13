use super::*;

use crate::ladder::fixtures::at;
fn alarm(detector: &'static str) -> Alarm {
    Alarm { detector, at: at(20), since: at(10), value: 4.0, threshold: 4.0 }
}
fn decision(detector: &'static str) -> Decision {
    Decision::from_alarm("/a.jsonl", &alarm(detector), at(30))
}

#[test]
fn record_then_read_round_trips() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("state/shadow.jsonl");
    let two = [decision("repeat_same"), decision("novelty")];
    assert!(two.iter().all(|d| record(d, Some(&log))));
    assert_eq!(read(Some(&log)), two);
}

#[test]
fn read_skips_bad_lines() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("shadow.jsonl");
    let good = decision("monologue").to_json().to_string();
    let cut = &good[..good.len() / 2];
    std::fs::write(&log, format!("{good}\n{{\n{cut}\n{good}\n")).unwrap();
    assert_eq!(read(Some(&log)).len(), 2);
}

#[test]
fn log_is_capped() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("shadow.jsonl");
    let line = format!("{}\n", decision("monologue").to_json());
    std::fs::write(&log, line.repeat(SHADOW_MAX_BYTES as usize / line.len() + 2)).unwrap();
    assert!(record(&decision("novelty"), Some(&log)));
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.len() as u64 <= SHADOW_MAX_BYTES);
    let parse = |l: &str| Decision::from_json(&serde_json::from_str(l).unwrap()).unwrap();
    assert_eq!(parse(text.lines().next().unwrap()).detector, "monologue");
    assert_eq!(parse(text.lines().last().unwrap()).detector, "novelty");
}

/// Claude Code rows: a prompt, a Bash call or an edit with its result, and the end of a turn.
struct Log {
    path: PathBuf,
    rows: usize,
    cwd: String,
}
impl Log {
    fn add(&mut self, mut row: Value) {
        self.rows += 1;
        row["timestamp"] = json!(at(self.rows as i64).to_string());
        row["cwd"] = json!(self.cwd);
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&self.path).unwrap();
        writeln!(f, "{row}").unwrap();
    }
    fn prompt(&mut self) {
        self.add(json!({"type": "user", "message": {"content": "go on"}}));
    }
    fn call(&mut self, name: &str, input: Value) {
        let id = format!("t{}", self.rows);
        self.add(json!({"type": "assistant", "message":
            {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}}));
        self.add(json!({"type": "user", "message":
            {"content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]}}));
    }
    fn denied(&mut self, command: &str) {
        let id = format!("t{}", self.rows);
        self.add(json!({"type": "assistant", "message":
            {"content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]}}));
        self.add(json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "is_error": true, "content": "Permission denied"}]}}));
    }
    fn stop(&mut self) {
        self.add(json!({"type": "assistant", "message": {"stop_reason": "end_turn", "content": []}}));
    }
    fn failing(&mut self, command: &str) {
        let id = format!("t{}", self.rows);
        self.add(json!({"type": "assistant", "message":
            {"content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]}}));
        self.add(json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "is_error": true, "content": "exit 1"}]}}));
    }
}
fn setup(tmp: &tempfile::TempDir) -> (Log, Vec<(PathBuf, String)>, PathBuf) {
    let path = tmp.path().join("agent.jsonl");
    let agents = vec![(path.clone(), "claude-code".to_string())];
    (Log { path, rows: 0, cwd: "/no/such/folder".into() }, agents, tmp.path().join("shadow.jsonl"))
}

#[test]
fn first_sight_warms_up_without_logging() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    (0..5).for_each(|_| t.call("Bash", json!({"command": "ls"})));
    let r = Runner::new(Thresholds::default());
    assert!(r.tick(&agents, at(100), Some(&log)).is_empty());
    assert!(!log.exists());
}

#[test]
fn new_events_after_warmup_are_logged_once() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    t.prompt();
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    t.prompt();
    (0..4).for_each(|_| t.call("Bash", json!({"command": "ls"})));
    let written = r.tick(&agents, at(100), Some(&log));
    assert_eq!(written.iter().map(|d| d.detector.as_str()).collect::<Vec<_>>(), ["repeat_same"]);
    assert!(r.tick(&agents, at(100), Some(&log)).is_empty());
    assert_eq!(read(Some(&log)), written);
}

#[test]
fn the_runner_logs_each_nudging_alarm_beside_its_log_without_text() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    t.prompt();
    let gate = crate::gate::Gate::default();
    let r = Runner::with_nudges(Thresholds::default(), gate, Arc::default());
    r.tick(&agents, at(100), Some(&log));
    t.prompt();
    (0..4).for_each(|_| t.call("Bash", json!({"command": "ls"})));
    r.tick(&agents, at(100), Some(&log));
    let rows = crate::adapters::rows(&super::super::nudge::log_path(tmp.path()));
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = &rows[0];
    // the same call with the same result is the agent waiting: never nudged
    assert_eq!(
        (&row["detector"], &row["eligible"], &row["why"]),
        (&json!("repeat_same"), &json!(false), &json!("polling"))
    );
    assert!(!serde_json::to_string(row).unwrap().contains("\"ls\""), "no command text");
    assert!(Runner::new(Thresholds::default()).nudging.is_none());
}

#[test]
fn stop_after_edit_without_tests_logs_not_run() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    t.prompt();
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    t.call("Edit", json!({"file_path": "src/foo.rs"}));
    r.tick(&agents, at(100), Some(&log));
    t.stop(); // the edit was seen a tick before the stop
    let written = r.tick(&agents, at(100), Some(&log));
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].detector, "test_evidence");
    assert_eq!(written[0].evidence["verdict"], "not run");
    assert_eq!(written[0].since, at(1));
}

#[test]
fn the_runner_keeps_repository_normals_beside_its_log() {
    use crate::ladder::repos::{Normals, repo_id, root, salt};
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, _) = setup(&tmp);
    let repo = tmp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    t.cwd = repo.to_string_lossy().into_owned();
    let init = crate::worktree::git_env(&t.cwd, &["init", "-q"], &[]).unwrap();
    assert!(init.status.success());
    (0..3).for_each(|_| t.call("Bash", json!({"command": "ls"})));
    let log = tmp.path().join("state/shadow.jsonl");
    Runner::new(Thresholds::default()).tick(&agents, at(100), Some(&log));
    let dir = tmp.path().join("state");
    let file = dir.join("ladder-repos.json");
    let normals = Normals::load(&file);
    let id = repo_id(&root(&t.cwd), &salt(&dir));
    assert_eq!(normals.0.keys().collect::<Vec<_>>(), [&id]);
    assert_eq!(normals.0[&id].steps, 3);
    // a restarted brain sees the same history again and does not fold it twice
    Runner::new(Thresholds::default()).tick(&agents, at(100), Some(&log));
    assert_eq!(Normals::load(&file).0[&id].steps, 3);
}

#[test]
fn a_watched_agents_older_step_seen_late_is_folded() {
    use crate::ladder::repos::Normals;
    let tmp = tempfile::tempdir().unwrap();
    let (mut a, mut agents, log) = setup(&tmp);
    let repo = tmp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    a.cwd = repo.to_string_lossy().into_owned();
    assert!(crate::worktree::git_env(&a.cwd, &["init", "-q"], &[]).unwrap().status.success());
    let mut b = Log { path: tmp.path().join("b.jsonl"), rows: 0, cwd: a.cwd.clone() };
    agents.push((b.path.clone(), "claude-code".into()));
    (0..3).for_each(|_| a.call("Bash", json!({"command": "ls"}))); // steps closed up to 6 s
    b.prompt();
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    let file = tmp.path().join("ladder-repos.json");
    assert_eq!(Normals::load(&file).0.values().map(|n| n.steps).collect::<Vec<_>>(), [3]);
    // b's rows, written at 2-5 s, show up a tick later: older than a's newest step, still new
    (0..2).for_each(|_| b.call("Bash", json!({"command": "ls"})));
    r.tick(&agents, at(100), Some(&log));
    let n = Normals::load(&file).0.into_values().next().unwrap();
    assert!(n.steps > 3, "{n:?}");
    assert_eq!(n.last, Some(at(6))); // an older step does not move it back
}

#[test]
fn the_runner_reads_the_normals_once_and_folds_new_steps() {
    use crate::ladder::repos::Normals;
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    let repo = tmp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    t.cwd = repo.to_string_lossy().into_owned();
    assert!(crate::worktree::git_env(&t.cwd, &["init", "-q"], &[]).unwrap().status.success());
    (0..3).for_each(|_| t.call("Bash", json!({"command": "ls"})));
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    let file = tmp.path().join("ladder-repos.json");
    std::fs::write(&file, "{ damaged").unwrap(); // not read again: the runner keeps its own
    r.tick(&agents, at(100), Some(&log));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ damaged"); // nothing new, nothing written
    (0..2).for_each(|_| t.call("Bash", json!({"command": "ls"})));
    r.tick(&agents, at(100), Some(&log));
    assert_eq!(Normals::load(&file).0.values().map(|n| n.steps).collect::<Vec<_>>(), [5]);
}

#[test]
fn an_agents_repository_normal_stays_as_at_first_sight() {
    use crate::ladder::repos::{Normal, Normals, repo_id, root, salt};
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    let repo = tmp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    t.cwd = repo.to_string_lossy().into_owned();
    assert!(crate::worktree::git_env(&t.cwd, &["init", "-q"], &[]).unwrap().status.success());
    let id = repo_id(&root(&t.cwd), &salt(tmp.path()));
    let normal = Normal { mean: 100.0, steps: 60, last: None };
    assert!(Normals([(id.clone(), normal)].into()).save(&tmp.path().join("ladder-repos.json")));
    t.call("Bash", json!({"command": "ls"}));
    let r = Runner::new(Thresholds::default());
    let path = t.path.clone();
    let mean = |r: &Runner| r.agents.lock().unwrap()[&path].counting.repo_mean();
    r.tick(&agents, at(100), Some(&log));
    assert_eq!(mean(&r), Some(100.0));
    (0..3).for_each(|_| t.call("Bash", json!({"command": "ls"})));
    r.tick(&agents, at(100), Some(&log));
    assert!(Normals::load(&tmp.path().join("ladder-repos.json")).0[&id].steps > 61); // still folded for others
    assert_eq!(mean(&r), Some(100.0));
}

#[test]
fn a_blocked_alarm_writes_one_private_ticket() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    t.prompt();
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    t.denied("./deploy.sh");
    t.denied("sh deploy.sh");
    let written = r.tick(&agents, at(100), Some(&log));
    assert_eq!(written.iter().map(|d| d.detector.as_str()).collect::<Vec<_>>(), ["blocked_permission"]);
    let tickets = tmp.path().join("blocked-tickets.jsonl");
    let text = std::fs::read_to_string(&tickets).unwrap();
    let ticket: Value = serde_json::from_str(text.trim_end()).unwrap();
    assert_eq!((text.lines().count(), ticket["blocker"].as_str()), (1, Some("permission")));
    assert_eq!(ticket["evidence"][0]["command"], "./deploy.sh");
    assert_eq!(std::fs::metadata(&tickets).unwrap().permissions().mode() & 0o777, 0o600);
    let shadow = std::fs::read_to_string(&log).unwrap();
    assert!(!shadow.contains("deploy.sh") && !shadow.contains("Permission denied"));
}

#[test]
fn five_calls_after_a_blocked_alarm_log_a_shadow_keeps_acting_pause() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    t.prompt();
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    t.denied("./deploy.sh");
    t.denied("sh deploy.sh");
    (0..4).for_each(|i| t.call("Read", json!({"file_path": format!("src/{i}.rs")})));
    r.tick(&agents, at(100), Some(&log));
    let pauses = tmp.path().join("shadow-pause.jsonl");
    assert!(!pauses.exists(), "four calls after it");
    t.call("Read", json!({"file_path": "src/4.rs"}));
    r.tick(&agents, at(100), Some(&log));
    let rows = crate::adapters::rows(&pauses);
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = &rows[0];
    assert_eq!(
        (&row["rule"], &row["value"], &row["acted"], &row["ours"]),
        (&json!("keeps_acting"), &json!(5.0), &json!(false), &json!(false))
    );
}

#[test]
fn the_ticket_file_is_capped() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("blocked-tickets.jsonl");
    let line = format!("{{\"n\":\"{}\"}}", "x".repeat(99));
    let full = format!("{line}\n").repeat(100);
    let mode = |f: &Path| std::fs::metadata(f).unwrap().permissions().mode() & 0o777;
    let open_to_all = |f: &Path| std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::write(&file, &full).unwrap();
    let stale = file.with_extension("tmp"); // left by a crash, readable by all
    std::fs::write(&stale, "old").unwrap();
    open_to_all(&stale);
    assert!(append_capped(&file, "{\"n\":\"last\"}", full.len() as u64, true));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.len() < full.len());
    assert!(text.lines().next().unwrap().ends_with("xx\"}") && text.ends_with("{\"n\":\"last\"}\n"));
    assert_eq!(mode(&file), 0o600);
    // a ticket file readable by all is made private on the next append
    open_to_all(&file);
    assert!(append_capped(&file, "{}", full.len() as u64 * 2, true));
    assert_eq!(mode(&file), 0o600);
}

#[test]
fn verdict_decision_names_test_evidence() {
    let d = Decision::from_verdict("/a.jsonl", at(20), at(10), &Verdict::CannotTell, at(30));
    assert_eq!(d.detector, "test_evidence");
    assert_eq!(d.evidence["verdict"], "cannot tell");
    assert_eq!(d.step, 2);
}

/// A loop alarm that is not polling, then `n` more failing calls in ticks of ten; `edit` puts a successful edit
/// after that many of them. Returns the log.
fn tail_run(n: usize, edit: Option<usize>, alarm: bool) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    t.prompt();
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    t.prompt();
    if alarm {
        (0..4).for_each(|_| t.failing("make"));
    }
    for i in 0..n {
        match (edit == Some(i), alarm) {
            (true, _) => t.call("Edit", json!({"file_path": "src/foo.rs"})),
            (_, true) => t.failing(&format!("make step{i}")),
            _ => t.call("Read", json!({"file_path": format!("src/{i}.rs")})),
        }
        if i % 10 == 9 {
            r.tick(&agents, at(100), Some(&log));
        }
    }
    r.tick(&agents, at(100), Some(&log));
    (tmp, log)
}
fn tail_rows(log: &Path) -> Vec<Decision> {
    read(Some(log)).into_iter().filter(|d| d.detector == "unproductive_tail").collect()
}

#[test]
fn a_long_tail_in_a_stretch_logs_once() {
    let (_tmp, log) = tail_run(45, None, true);
    let rows = tail_rows(&log);
    assert_eq!(rows.len(), 1, "{rows:?}");
    let (value, threshold) = (rows[0].evidence["value"].as_u64().unwrap(), &rows[0].evidence["threshold"]);
    assert!(value >= 40 && *threshold == json!(40) && rows[0].step == 2, "{rows:?}");
    let (_tmp, log) = tail_run(45, Some(30), true);
    assert!(tail_rows(&log).is_empty());
}

#[test]
fn a_tail_outside_a_stretch_does_not_fire() {
    let (_tmp, log) = tail_run(45, None, false);
    assert!(tail_rows(&log).is_empty());
}

#[test]
fn tails_keep_the_latest_fresh_row_per_agent() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("shadow.jsonl");
    let row = |agent: &str, logged: i64, calls: u64| Decision {
        at: at(logged - 5),
        logged: at(logged),
        agent: agent.into(),
        step: 2,
        detector: "unproductive_tail".into(),
        since: at(0),
        evidence: json!({"value": calls, "threshold": 40}),
    };
    for d in [row("/a", 100, 41), row("/a", 200, 50), row("/b", 100, 42), row("/c", 10, 43)] {
        assert!(record(&d, Some(&log)));
    }
    assert!(record(&decision("repeat_error"), Some(&log)));
    // a row near the end of a log over 64 KiB is still found; the cut first line is dropped
    let filler = format!("{}\n", decision("monologue").to_json()).repeat(600);
    let mut text = std::fs::read_to_string(&log).unwrap();
    text.insert_str(0, &filler);
    std::fs::write(&log, text).unwrap();
    assert!(std::fs::metadata(&log).unwrap().len() > 64 * 1024);
    let mut found = tails(&log, at(399));
    found.sort_by(|x, y| x.agent.cmp(&y.agent));
    assert_eq!(
        found,
        [Tail { agent: "/a".into(), alarm: at(195), calls: 50 }, Tail { agent: "/b".into(), alarm: at(95), calls: 42 }]
    );
}

fn log(path: &Path, cwd: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let at = |m: i64| (status::now_utc() - jiff::SignedDuration::from_mins(m)).to_string();
    let rows = [
        json!({"type": "user", "timestamp": at(10), "cwd": cwd, "message": {"role": "user", "content": "go"}}),
        json!({"type": "assistant", "timestamp": at(9), "message": {"content": [{"type": "text", "text": "ok"}],
               "stop_reason": "end_turn"}}),
    ];
    std::fs::write(path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
}

#[test]
fn agents_now_lists_only_the_last_hour() {
    let tmp = tempfile::tempdir().unwrap();
    let (new, old) = (tmp.path().join("claude/-p/new.jsonl"), tmp.path().join("claude/-p/old.jsonl"));
    log(&new, "/tmp/p");
    log(&old, "/tmp/p");
    let ago = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600);
    std::fs::File::options().write(true).open(&old).unwrap().set_modified(ago).unwrap();
    let got = agents_now(&tmp.path().join("claude"), &tmp.path().join("codex"), status::now_utc());
    assert_eq!(got, vec![(new, "claude-code".to_string())]);
}

#[test]
fn agents_now_skips_staged_and_own() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("claude");
    log(&root.join("-a/s.jsonl"), &format!("{}run1", super::super::staged_root()));
    log(&root.join("-b/s.jsonl"), crate::answers::default_workdir().to_str().unwrap());
    let keep = root.join("-c/s.jsonl");
    log(&keep, "/tmp/p");
    let got = agents_now(&root, &tmp.path().join("codex"), status::now_utc());
    assert_eq!(got, vec![(keep, "claude-code".to_string())]);
}

/// Rows that build no event, `kib` KiB in all.
fn filler(t: &mut Log, kib: usize) {
    (0..kib / 10).for_each(|_| t.add(json!({"type": "progress", "data": "x".repeat(10 * 1024)})));
}
fn watched<T>(r: &Runner, path: &Path, f: impl FnOnce(&Watched) -> T) -> T {
    f(&r.agents.lock().unwrap()[path])
}

#[test]
fn a_burst_larger_than_the_tail_is_not_lost() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    t.prompt();
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    (0..3).for_each(|_| t.call("Bash", json!({"command": "cargo test"})));
    filler(&mut t, 700);
    r.tick(&agents, at(100), Some(&log));
    let runs = watched(&r, &t.path, |w| w.turn.iter().filter(|e| e.test.is_some()).count());
    assert_eq!(runs, 3);
}

/// A Codex rollout with its `session_meta` and a prompt.
fn codex_log(tmp: &tempfile::TempDir) -> (PathBuf, Vec<(PathBuf, String)>) {
    let path = tmp.path().join("rollout-2026-12-08T00-00-00-0193a2b4-0000-7000-8000-000000000000.jsonl");
    let rows = [
        json!({"type": "session_meta", "timestamp": at(1).to_string(), "payload": {"id": "s", "cwd": "/no/such"}}),
        json!({"type": "response_item", "timestamp": at(2).to_string(), "payload":
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go on"}]}}),
    ];
    std::fs::write(&path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    (path.clone(), vec![(path, "codex".to_string())])
}

#[test]
fn a_partial_line_waits_for_its_end() {
    let tmp = tempfile::tempdir().unwrap();
    let (path, agents) = codex_log(&tmp);
    let log = tmp.path().join("shadow.jsonl");
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    let stop = json!({"type": "event_msg", "timestamp": at(3).to_string(), "payload": {"type": "task_complete"}});
    let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    write!(f, "{stop}").unwrap();
    let stops = |r: &Runner| watched(r, &path, |w| w.trail.iter().filter(|e| e.kind == Kind::Stop).count());
    r.tick(&agents, at(100), Some(&log));
    assert_eq!(stops(&r), 0);
    writeln!(f).unwrap();
    r.tick(&agents, at(100), Some(&log));
    assert_eq!(stops(&r), 1);
    // a later row makes the next read cover the stop again: the cursor keeps it from counting twice
    let pad = json!({"type": "response_item", "timestamp": at(4).to_string(), "payload": {"type": "reasoning"}});
    writeln!(f, "{pad}").unwrap();
    r.tick(&agents, at(100), Some(&log));
    assert_eq!(stops(&r), 1);
}

#[test]
fn an_idle_transcript_costs_a_stat() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    t.prompt();
    filler(&mut t, 1024);
    t.call("Bash", json!({"command": "ls"}));
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    let read = |r: &Runner| {
        status::BETWEEN_BYTES.with(|c| c.set(0));
        r.tick(&agents, at(100), Some(&log));
        status::BETWEEN_BYTES.with(|c| c.get())
    };
    assert_eq!(read(&r), 0);
    filler(&mut t, 10);
    assert!(read(&r) < 600 * 1024);
}

#[test]
fn a_replaced_or_truncated_log_starts_over() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, agents, log) = setup(&tmp);
    t.prompt();
    let r = Runner::new(Thresholds::default());
    r.tick(&agents, at(100), Some(&log));
    let short = std::fs::read(&t.path).unwrap();
    t.prompt();
    (0..4).for_each(|_| t.call("Bash", json!({"command": "ls"})));
    assert_eq!(r.tick(&agents, at(100), Some(&log)).len(), 1); // repeat_same
    let len = |p: &Path| std::fs::metadata(p).unwrap().len();
    // the same bytes under a new inode: seen afresh, nothing counted again
    let copy = tmp.path().join("copy.jsonl");
    std::fs::copy(&t.path, &copy).unwrap();
    std::fs::rename(&copy, &t.path).unwrap();
    assert!(r.tick(&agents, at(100), Some(&log)).is_empty());
    assert_eq!(watched(&r, &t.path, |w| w.offset), len(&t.path));
    // cut back to its first row: seen afresh, then new rows count
    std::fs::write(&t.path, &short).unwrap();
    assert!(r.tick(&agents, at(100), Some(&log)).is_empty());
    assert_eq!(watched(&r, &t.path, |w| (w.offset, w.cursor)), (short.len() as u64, (at(1), 0)));
    t.prompt();
    (0..4).for_each(|_| t.call("Bash", json!({"command": "ls"})));
    assert_eq!(r.tick(&agents, at(100), Some(&log)).len(), 1);
    assert_eq!(read(Some(&log)).len(), 2);
}

#[test]
fn live_events_match_today_s_tail_read() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut t, _, _) = setup(&tmp);
    for i in 0..40 {
        t.prompt();
        t.call("Bash", json!({"command": format!("cargo test step{i}")}));
        filler(&mut t, 20);
        t.stop();
    }
    let (codex, _) = codex_log(&tmp);
    let mut f = std::fs::OpenOptions::new().append(true).open(&codex).unwrap();
    for i in 0..40 {
        let row = |kind: &str, p: Value| json!({"type": kind, "timestamp": at(10 + i).to_string(), "payload": p});
        let pad = json!({"type": "message", "role": "developer", "content": "x".repeat(20 * 1024)});
        writeln!(f, "{}", row("response_item", pad)).unwrap();
        writeln!(f, "{}", row("event_msg", json!({"type": "task_complete"}))).unwrap();
    }
    for (path, source) in [(&t.path, "claude-code"), (&codex, "codex")] {
        let len = std::fs::metadata(path).unwrap().len();
        assert!(len > status::TAIL_BYTES);
        let (rows, end) = rows_from(path, source, len.saturating_sub(status::TAIL_BYTES)).unwrap();
        assert_eq!(end, len);
        let today = events::read(path, source, Some(status::TAIL_BYTES)).events;
        assert!(today.len() > 20, "{source}");
        assert_eq!(stream_of(source, &rows).events, today, "{source}");
    }
}
