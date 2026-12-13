use super::*;
use crate::ladder::fixtures::transcript::{at, call, done, result, say, user};
use serde_json::json;

const SALT: &[u8] = b"salt";

#[test]
fn claude_labels_after_a_line_that_is_not_text_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("claude-labels.jsonl");
    let row = |id: &str| json!({"id": id, "label": "stuck"}).to_string();
    std::fs::write(&file, [row("m1").as_bytes(), b"\n\xff\xfe\n", row("m2").as_bytes()].concat()).unwrap();
    let mut ids: Vec<_> = claude_labels(&file).into_keys().collect();
    ids.sort();
    assert_eq!(ids, ["m1", "m2"]);
}
fn bash(s: i64, id: &str, cmd: &str) -> Vec<Value> {
    vec![call(s, id, "Bash", json!({"command": cmd})), result(s + 1, id, false, "ok")]
}
fn write(dir: &Path, name: &str, rows: &[Value]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    path
}
fn read_with(
    rows: &[Value],
    claude: &HashMap<String, ClaudeLabel>,
    passing: &[&str],
) -> (Vec<Row>, Drops, Vec<moments::Moment>) {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "s1.jsonl", rows);
    let passing = passing.iter().map(|s| s.to_string()).collect();
    let log = Log { agent: "claude-code", set: "owner", salt: SALT, claude, passing: &passing };
    let mut drops = Drops::default();
    let found = rows_of(&path, &log, &mut drops);
    (found, drops, moments::moments(&path, "claude-code"))
}
fn rows_of(path: &Path, log: &Log, drops: &mut Drops) -> Vec<Row> {
    rows(path, log, &mut BTreeMap::new(), drops)
}
fn read(rows: &[Value]) -> Vec<Row> {
    read_with(rows, &HashMap::new(), &[]).0
}
/// Three failures of one command (the alarm fires on the third, at 91), then a new prompt.
fn looping() -> Vec<Value> {
    let mut rows = vec![user(0, json!("make the test pass"))];
    for k in 0..crate::ladder::counting::REPEAT_ERROR as i64 {
        let (s, id) = (10 + 40 * k, format!("t{k}"));
        rows.push(call(s, &id, "Bash", json!({"command": "cargo test parser"})));
        rows.push(result(s + 1, &id, true, "test parser ... FAILED"));
        rows.push(say(s + 20, &format!("trying again {}", "x".repeat(k as usize))));
    }
    rows.extend([say(150, "still stuck"), say(230, "and again")]);
    rows.push(user(800, json!("try another way")));
    for r in &mut rows {
        r["cwd"] = json!("/Users/me/project");
    }
    rows
}
fn secs(r: &Row) -> i64 {
    r.t as i64 - 1_795_600_800
}

#[test]
fn features_ignore_events_after_the_moment() {
    let mut rows = vec![user(0, json!("go"))];
    for k in 0..3 {
        rows.extend(bash(10 + 40 * k, &format!("c{k}"), &format!("make {k}")));
    }
    let found = read(&rows);
    let steps: Vec<(i64, f64)> = found
        .iter()
        .filter(|r| r.label.as_deref() == Some("working"))
        .map(|r| (secs(r), r.features.steps_in_turn))
        .collect();
    assert_eq!(steps.first(), Some(&(10, 0.0)));
    assert_eq!(steps.last().map(|s| s.1), Some(2.0)); // an event counts once its result is in
    assert!(steps.iter().all(|(t, n)| *n == ((t - 10) / 40) as f64), "{steps:?}");
}

#[test]
fn alarm_fields_are_zero_before_the_alarm_fires() {
    let found = read(&looping());
    let before: Vec<_> = found.iter().filter(|r| secs(r) < 91).collect();
    let after: Vec<_> = found.iter().filter(|r| secs(r) >= 91 && secs(r) < 800).collect();
    assert!(!before.is_empty() && !after.is_empty());
    for r in before {
        assert!(r.alarm.is_none() && r.features.repeat_error == 0.0 && r.features.alarm_ratio == 0.0, "{r:?}");
    }
    // a moment inside the fired stretch names its alarm and carries its fields
    for r in after {
        assert_eq!(r.alarm.as_deref(), Some("repeat_error"));
        assert_eq!(r.features.repeat_error, 1.0);
        assert!(r.features.alarm_ratio > 0.0);
    }
}

#[test]
fn a_moment_before_any_event_gets_zero_features() {
    assert_eq!(blank(false), Features::default());
    assert_eq!(blank(true).codex, 1.0);
    let err = json!({"type": "assistant", "timestamp": at(0), "isApiErrorMessage": true, "error": "rate_limit",
                     "message": {"content": [{"type": "text", "text": "limit"}], "stop_reason": "stop_sequence"}});
    let found = read(&[err, user(5, json!("hi"))]);
    assert!(found.iter().all(|r| r.features == Features::default()), "{found:?}");
}

/// The id of the first unscored moment-without-label of a log, or of one with candidates.
fn unlabelled(found: &[moments::Moment]) -> Vec<&moments::Moment> {
    found.iter().filter(|m| m.label.is_none() && m.candidates.is_empty()).collect()
}
fn plain() -> Vec<Value> {
    vec![user(0, json!("go")), say(5, "first"), say(100, "second"), say(200, "third")]
}
fn said(label: Option<&str>, candidates: &[&str]) -> ClaudeLabel {
    ClaudeLabel { label: label.map(String::from), candidates: candidates.iter().map(|s| s.to_string()).collect() }
}

#[test]
fn a_claude_label_needs_every_candidate_cell_to_pass() {
    let (_, _, found) = read_with(&plain(), &HashMap::new(), &[]);
    let id = unlabelled(&found)[0].id.clone();
    let one = HashMap::from([(id.clone(), said(Some("asking"), &["asking"]))]);
    let (rows, drops, _) = read_with(&plain(), &one, &["asking|claude"]);
    let row = rows.iter().find(|r| r.id == id).unwrap();
    assert_eq!((row.label.as_deref(), row.source.as_str()), (Some("asking"), "claude"));
    assert_eq!(drops.claude_unconfirmed, 0);
    let two = HashMap::from([(id.clone(), said(None, &["asking", "idle"]))]);
    let (rows, drops, _) = read_with(&plain(), &two, &["asking|claude"]);
    assert!(rows.iter().all(|r| r.id != id));
    assert_eq!((drops.claude_unconfirmed, drops.unlabelled > 0), (1, true));
}

#[test]
fn a_claude_label_never_settles_an_unscored_stretch() {
    let (_, _, found) = read_with(
        &{
            let mut r = looping();
            r.truncate(r.len() - 1);
            r
        },
        &HashMap::new(),
        &[],
    );
    let both = found.iter().find(|m| m.label.is_none() && m.candidates.len() == 2).expect("an unscored moment");
    let claude = HashMap::from([(both.id.clone(), said(Some("working"), &["working"]))]);
    let mut rows = looping();
    rows.truncate(rows.len() - 1);
    let (out, drops, _) = read_with(&rows, &claude, &["working|claude"]);
    let row = out.iter().find(|r| r.id == both.id).unwrap();
    assert_eq!((row.label.clone(), row.candidates.len(), row.source.as_str()), (None, 2, "log"));
    assert_eq!(drops.claude_unconfirmed, 1);
}

#[test]
fn a_fact_label_wins_over_a_claude_label() {
    let mut rows = vec![user(0, json!("go"))];
    rows.extend(bash(10, "c", "make"));
    let (_, _, found) = read_with(&rows, &HashMap::new(), &[]);
    let fact = found.iter().find(|m| m.label.as_deref() == Some("working")).unwrap();
    let claude = HashMap::from([(fact.id.clone(), said(Some("idle"), &["idle"]))]);
    let (out, _, _) = read_with(&rows, &claude, &["idle|claude"]);
    let row = out.iter().find(|r| r.id == fact.id).unwrap();
    assert_eq!((row.label.as_deref(), row.source.as_str()), (Some("working"), "log"));
}

#[test]
fn a_hook_asking_row_without_a_pending_call_is_noise() {
    assert!(hidden("hook", Some("asking"), "person: go\nagent: ok"));
    assert!(!hidden("hook", Some("asking"), "person: go\npending call Bash: make"));
    assert!(!hidden("log", Some("asking"), "person: go\nagent: ok"));
}

#[test]
fn a_codex_hook_failure_with_no_error_line_is_noise() {
    assert!(hidden("hook", Some("failed"), "person: go\nagent: a\nagent: b\nagent: c"));
    assert!(!hidden("hook", Some("failed"), "person: go\napi error: boom\nagent: b"));
    assert!(!hidden("hook", Some("at a limit"), "person: go\nlimit: five_hour\nagent: b"));
}

#[test]
fn ends_with_names_each_line_kind() {
    for (text, kind) in [
        ("a\npending call Bash: x", "pending call"),
        ("a\nresult Bash ok: x", "result"),
        ("a\nagent: x", "agent"),
        ("a\nperson: x", "person"),
        ("a\nteam: x", "person"),
        ("a\napi error: x", "error"),
        ("a\nlimit: x", "limit"),
        ("a\ncompact", "other"),
    ] {
        assert_eq!(ends_with(text), kind, "{text}");
    }
}

fn sites_of(rows: &[Value]) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "s.jsonl", rows);
    let raw = adapters::rows(&path);
    let steps = window::steps(&raw);
    let upto = raw.len() - 1;
    sites(&raw, &steps, upto, &window::text(&steps, upto))
}

#[test]
fn sites_lists_fetched_public_hosts_in_the_window() {
    let mut rows = vec![user(0, json!("read"))];
    rows.push(call(10, "w", "WebFetch", json!({"url": "https://Example.org/a", "prompt": "x"})));
    rows.push(result(11, "w", false, "page"));
    for (k, cmd) in [
        "curl https://u:p@docs.rs/x",
        "curl http://localhost:3000",
        "curl http://192.168.1.4",
        "wget http://100.101.1.2/x",
        "curl http://pc.local",
        "curl http://box.ts.net/x",
        "git clone https://github.com/a/b",
    ]
    .iter()
    .enumerate()
    {
        rows.extend(bash(20 + 10 * k as i64, &format!("b{k}"), cmd));
    }
    rows.push(call(100, "s", "WebSearch", json!({"query": "rust sftp"})));
    rows.push(result(101, "s", false, "results"));
    assert_eq!(sites_of(&rows), ["docs.rs", "example.org"]);
}

#[test]
fn a_fetch_cut_out_of_the_window_gives_none() {
    let mut rows = vec![user(0, json!("read"))];
    rows.push(call(10, "w", "WebFetch", json!({"url": "https://example.org/a"})));
    rows.push(result(11, "w", false, "page"));
    for k in 0..60 {
        rows.push(say(20 + k, &format!("{}{}", "word ".repeat(55), "z".repeat(k as usize % 7))));
    }
    assert!(sites_of(&rows).is_empty());
}

#[test]
fn codex_sites_come_from_curl_and_a_web_search_adds_none() {
    let codex = |s: i64, p: Value| json!({"type": "response_item", "timestamp": at(s), "payload": p});
    let rows = vec![
        codex(1, json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go"}]})),
        codex(
            2,
            json!({"type": "function_call", "name": "exec_command", "call_id": "c",
                        "arguments": "{\"cmd\": \"curl -s https://api.example.com/v1\"}"}),
        ),
        codex(3, json!({"type": "function_call_output", "call_id": "c", "output": "ok"})),
        codex(4, json!({"type": "web_search_call", "action": {"type": "search", "query": "https://other.org"}})),
    ];
    assert_eq!(sites_of(&rows), ["api.example.com"]);
}

#[test]
fn repo_ids_follow_the_cwd() {
    let a = repo(Some("/home/u/proj"), "s1", SALT);
    assert_eq!(a, repo(Some("/home/u/proj"), "s2", SALT));
    assert_ne!(a, repo(Some("/home/u/proj"), "s1", b"other"));
    assert_ne!(a, repo(Some("/home/u/proj2"), "s1", SALT));
    let worktree = repo(Some("/home/u/proj/.claude/worktrees/x"), "s3", SALT);
    assert_eq!(worktree, repo(Some("/home/u/proj/.assieme/worktrees/y/src"), "s4", SALT));
    assert_ne!(worktree, repo(Some("/home/u/other/.claude/worktrees/x"), "s3", SALT));
    let none = [repo(None, "s1", SALT), repo(Some("/workspace"), "s2", SALT), repo(Some("/workspace/"), "s3", SALT)];
    assert!(none.iter().all(|r| r.starts_with("none:")) && none.iter().collect::<BTreeSet<_>>().len() == 3);
    assert!(repo(Some("/Users/me"), "s4", SALT).starts_with("none:"));
}

#[test]
fn a_session_whose_rows_change_cwd_gives_each_row_its_own_repo() {
    let mut rows = vec![user(0, json!("go"))];
    rows.extend(bash(10, "a", "make"));
    rows.extend(bash(60, "b", "make again"));
    for r in &mut rows[3..] {
        r["cwd"] = json!("/home/u/other");
    }
    let found = read(&rows);
    let repos: BTreeSet<_> = found.iter().map(|r| r.repo.clone()).collect();
    assert_eq!(repos.len(), 2, "{repos:?}");
}

#[test]
fn a_row_holds_no_raw_web_text_beyond_the_window() {
    let mut rows = vec![user(0, json!("read"))];
    rows.push(call(10, "w", "WebFetch", json!({"url": "https://example.org/a"})));
    rows.push(result(11, "w", false, &"Q".repeat(10_000)));
    rows.push(done(100, "done"));
    assert!(read(&rows).iter().any(|r| r.text.contains("result Bash") || r.text.contains("result WebFetch")));
    for r in read(&rows) {
        assert!(!serde_json::to_string(&r).unwrap().contains(&"Q".repeat(300)));
        assert!(r.text.len() <= window::WINDOW_BYTES);
    }
}

#[test]
fn a_secret_in_a_result_never_reaches_a_row() {
    let secrets = [
        format!("{}{}", "sk-", "ant-api03-abcdefabcdef"),
        format!("{}={}", "PASSWOR", "D=hunter2hunter2"),
        format!("{}{}", "hf", "_abcdefghijabcdefghijabcdefghijab"),
    ];
    let mut rows = vec![user(0, json!("go"))];
    rows.push(call(10, "c", "Bash", json!({"command": "env"})));
    rows.push(result(11, "c", false, &format!("{}\nend", secrets.join("\n"))));
    rows.push(done(100, "ok"));
    let all = serde_json::to_string(&read(&rows)).unwrap();
    assert!(all.contains("<secret>"));
    for s in ["abcdefabcdef", "hunter2hunter2", "abcdefghijabcdefghij"] {
        assert!(!all.contains(s), "{s}");
    }
}

// ---- Task 4: the frozen check, deduplication, caps and the build ----

fn word(mut n: usize) -> String {
    let mut w = String::new();
    loop {
        w.push((b'a' + (n % 26) as u8) as char);
        n /= 26;
        if n == 0 {
            return w;
        }
    }
}
/// A Claude Code log of `calls` distinct commands, 40 seconds apart, in `cwd`.
fn session(tag: &str, cwd: &str, calls: usize) -> Vec<Value> {
    let mut rows = vec![user(0, json!(format!("task {tag}")))];
    for k in 0..calls {
        rows.extend(bash(10 + 40 * k as i64, &format!("c{k}"), &format!("make {tag}{}", word(k))));
    }
    for r in &mut rows {
        r["cwd"] = json!(cwd);
    }
    rows
}
fn stem_session(stem: &str) -> String {
    format!("{stem}@1795600800")
}

struct World {
    root: tempfile::TempDir,
    pools: Map<String, Value>,
}
impl World {
    fn new() -> World {
        let w = World { root: tempfile::tempdir().unwrap(), pools: Map::new() };
        std::fs::create_dir_all(w.root.path().join("testset")).unwrap();
        w
    }
    fn path(&self, rel: &str) -> PathBuf {
        let p = self.root.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        p
    }
    /// `tree` is "owner" or a public set; `rel` is under its claude folder.
    fn log(&self, tree: &str, rel: &str, rows: &[Value]) -> PathBuf {
        let sub = if tree == "owner" { "owner".to_string() } else { format!("{tree}/claude") };
        let p = self.path(&format!("{sub}/{rel}"));
        std::fs::write(&p, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        p
    }
    fn pool(&mut self, stem: &str, pool: &str) {
        self.pools.insert(stem_session(stem), json!(pool));
    }
    fn frozen_file(&self, name: &str, logs: &[PathBuf]) {
        let mut text = String::new();
        for p in logs {
            for m in moments::moments(p, "claude-code").into_iter().filter(|m| m.label.is_some()) {
                text += &format!("{}\n", serde_json::to_string(&m).unwrap());
            }
        }
        std::fs::write(self.path(&format!("testset/{name}.jsonl")), text).unwrap();
    }
    fn freeze(&self, test: &[PathBuf], test_public: &[PathBuf], calibrate: &[PathBuf]) {
        self.frozen_file("test", test);
        self.frozen_file("test-public", test_public);
        self.frozen_file("calibrate", calibrate);
        std::fs::write(self.path("pools.json"), serde_json::to_string(&self.pools).unwrap()).unwrap();
        std::fs::write(
            self.path("testset/manifest.json"),
            json!({"fact_check": {"working|claude": "passes", "idle|claude": "fails"}}).to_string(),
        )
        .unwrap();
        std::fs::write(self.path("claude-labels.jsonl"), "").unwrap();
    }
    fn inputs(&self, public: &[&str]) -> Vec<Input> {
        let mut logs =
            vec![Input { dir: self.path("owner/x"), agent: Some("claude-code"), set: "owner".into(), licence: None }];
        logs[0].dir = self.root.path().join("owner");
        for p in public {
            logs.push(Input {
                dir: self.root.path().join(p).join("claude"),
                agent: Some("claude-code"),
                set: (*p).into(),
                licence: Some("odc-by".into()),
            });
        }
        logs
    }
    fn build_with(&self, logs: Vec<Input>, max: u64) -> std::io::Result<Value> {
        build(&Build {
            logs,
            signals: vec![],
            claude_labels: self.root.path().join("claude-labels.jsonl"),
            testset: self.root.path().join("testset"),
            pools: self.root.path().join("pools.json"),
            probes: self.root.path().join("probes/probes.jsonl"),
            out: self.root.path().join("out"),
            salt: SALT.to_vec(),
            max_log_bytes: max,
        })
    }
    fn build(&self, public: &[&str]) -> std::io::Result<Value> {
        self.build_with(self.inputs(public), MAX_LOG_BYTES)
    }
    fn build_dir(&self) -> PathBuf {
        let builds = self.root.path().join("out/builds");
        std::fs::read_dir(builds).unwrap().next().unwrap().unwrap().path()
    }
    fn kept(&self) -> Vec<Row> {
        let text = std::fs::read_to_string(self.build_dir().join("trainlog.jsonl")).unwrap();
        text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }
    /// Seven owner sessions in seven repositories, the base every build needs for its repository cap.
    fn base(&self) {
        for k in 0..7 {
            self.log(
                "owner",
                &format!("p/base{k}.jsonl"),
                &session(&format!("base{}", word(k)), &format!("/home/u/repo{}", word(k)), 5),
            );
        }
    }
    fn sessions_kept(&self) -> BTreeSet<String> {
        self.kept().into_iter().map(|r| r.session).collect()
    }
}

#[test]
fn frozen_sessions_never_reach_the_log() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    let cal = w.log("owner", "p/cal.jsonl", &session("calone", "/home/u/rc", 5));
    let public = w.log("pub", "pp/pubtest.jsonl", &session("pubone", "/home/p/rp", 5));
    w.pool("tst", "test");
    w.pool("cal", "calibrate");
    w.freeze(std::slice::from_ref(&test), std::slice::from_ref(&public), std::slice::from_ref(&cal));
    // the public test session is named by test-public.jsonl alone
    let report = w.build(&["pub"]).unwrap();
    let kept = w.sessions_kept();
    for stem in ["tst", "cal", "pubtest"] {
        assert!(!kept.contains(&stem_session(stem)), "{stem}");
    }
    assert!(kept.contains(&stem_session("base0")));
    assert!(report["drops"]["frozen_session"].as_u64().unwrap() >= 10, "{report}");
}

#[test]
fn a_public_calibrate_session_is_kept() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.log("pub", "pp/pubcal.jsonl", &session("pubcalone", "/home/p/rp", 5));
    w.pool("tst", "test");
    w.pool("pubcal", "calibrate");
    w.freeze(&[test], &[], &[]);
    w.build(&["pub"]).unwrap();
    assert!(w.sessions_kept().contains(&stem_session("pubcal")));
}

#[test]
fn a_fork_of_a_test_session_is_dropped() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(std::slice::from_ref(&test), &[], &[]);
    std::fs::copy(&test, test.with_file_name("fork.jsonl")).unwrap();
    let report = w.build(&[]).unwrap();
    assert!(!w.sessions_kept().contains(&stem_session("fork")));
    assert!(report["drops"]["frozen_copy"].as_u64().unwrap() > 0, "{report}");
}

#[test]
fn a_single_shared_frozen_id_drops_the_row_not_the_session() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("sharedone", "/home/u/rt", 1));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    w.log("owner", "p/long.jsonl", &session("sharedone", "/home/u/rl", 6));
    let report = w.build(&[]).unwrap();
    assert!(w.sessions_kept().contains(&stem_session("long")));
    assert_eq!(report["drops"]["frozen_id"], 1, "{report}");
}

fn codex_log(thread: &str, parent: Option<&str>, tag: &str) -> Vec<Value> {
    let codex = |s: i64, p: Value| json!({"type": "response_item", "timestamp": at(s), "payload": p});
    let source = parent.map_or(Value::Null, |p| json!({"subagent": {"thread_spawn": {"parent_thread_id": p}}}));
    let mut rows =
        vec![json!({"type": "session_meta", "timestamp": at(0), "payload": {"id": thread, "cwd": "/home/u/codexrepo",
                                "cli_version": "0.1.0", "source": source, "originator": "codex_cli_rs"}})];
    rows.push(codex(
        1,
        json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": format!("task {tag}")}]}),
    ));
    for k in 0..5i64 {
        let id = format!("{thread}{k}");
        rows.push(codex(
            10 + 40 * k,
            json!({"type": "function_call", "name": "exec_command", "call_id": id,
                                "arguments": format!("{{\"cmd\": \"make {tag}{}\"}}", word(k as usize))}),
        ));
        rows.push(codex(11 + 40 * k, json!({"type": "function_call_output", "call_id": id, "output": "ok"})));
    }
    rows
}

#[test]
fn a_subagent_of_a_frozen_parent_and_a_parent_of_a_frozen_subagent_are_left_out() {
    // Claude Code: the subagent log sits under `<parent>/subagents/`
    for frozen_side in ["parent", "child"] {
        let mut w = World::new();
        w.base();
        let parent = w.log("owner", "p/par.jsonl", &session("parentone", "/home/u/rp1", 5));
        let child = w.log("owner", "p/par/subagents/agent-x.jsonl", &session("childone", "/home/u/rp2", 5));
        let (frozen_stem, frozen_log) = if frozen_side == "parent" { ("par", parent) } else { ("agent-x", child) };
        w.pool(frozen_stem, "test");
        w.freeze(&[frozen_log], &[], &[]);
        let report = w.build(&[]).unwrap();
        let kept = w.sessions_kept();
        assert!(!kept.contains(&stem_session("par")) && !kept.contains(&stem_session("agent-x")), "{frozen_side}");
        assert!(report["drops"]["frozen_family"].as_u64().unwrap() > 0, "{report}");
    }
    // Codex: the child's first row names its parent thread
    for frozen_side in ["parent", "child"] {
        let dir = tempfile::tempdir().unwrap();
        let w = World::new();
        w.base();
        let write = |name: &str, rows: &[Value]| {
            let p = w.path(&format!("owner/cx/{name}.jsonl"));
            std::fs::write(&p, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
            p
        };
        let parent = write("rollout-par", &codex_log("thrp", None, "parentcx"));
        let child = write("rollout-chi", &codex_log("thrc", Some("thrp"), "childcx"));
        let mut w = w;
        let (stem, log) = if frozen_side == "parent" { ("rollout-par", parent) } else { ("rollout-chi", child) };
        w.pool(stem, "test");
        // the frozen file holds claude-code rows only here; write the Codex test rows by hand
        w.freeze(&[], &[], &[]);
        let rows: Vec<_> = moments::moments(&log, "codex").into_iter().filter(|m| m.label.is_some()).collect();
        std::fs::write(
            w.path("testset/test.jsonl"),
            rows.iter().map(|m| format!("{}\n", serde_json::to_string(m).unwrap())).collect::<String>(),
        )
        .unwrap();
        let mut inputs = w.inputs(&[]);
        inputs.push(Input {
            dir: w.root.path().join("owner/cx"),
            agent: Some("codex"),
            set: "owner".into(),
            licence: None,
        });
        let report = w.build_with(inputs, MAX_LOG_BYTES).unwrap();
        let kept = w.sessions_kept();
        assert!(
            !kept.contains(&stem_session("rollout-par")) && !kept.contains(&stem_session("rollout-chi")),
            "{frozen_side}"
        );
        assert!(report["drops"]["frozen_family"].as_u64().unwrap() > 0, "{report}");
        drop(dir);
    }
}

#[test]
fn a_blind_id_check_stops_the_build() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(std::slice::from_ref(&test), &[], &[]);
    // windows as they were before `window.rs` changed: ids today's windows do not give
    let old: String = moments::moments(&test, "claude-code")
        .into_iter()
        .filter(|m| m.label.is_some())
        .map(|mut m| {
            m.id = format!("{}x", &m.id[..9]);
            format!("{}\n", serde_json::to_string(&m).unwrap())
        })
        .collect();
    std::fs::write(w.path("testset/test.jsonl"), old).unwrap();
    let err = w.build(&[]).unwrap_err().to_string();
    assert!(err.contains("no longer match the frozen test set"), "{err}");
}

fn row(session: &str, id: &str, t: f64, text: &str, label: &str) -> Row {
    Row {
        id: id.into(),
        session: session.into(),
        kind: "claude".into(),
        version: None,
        t,
        subagent: false,
        staged: false,
        set: "owner".into(),
        repo: "r".into(),
        sites: vec![],
        label: Some(label.into()),
        candidates: vec![label.into()],
        source: "log".into(),
        alarm: None,
        ends_with: "result".into(),
        features: Features::default(),
        text: text.into(),
    }
}

#[test]
fn near_duplicates_in_a_session_are_dropped_but_a_new_label_is_kept() {
    let lines = |n: usize| (0..n).map(|i| format!("line {}", word(i))).collect::<Vec<_>>().join("\n");
    let mut drops = Drops::default();
    let rows = vec![
        row("s@1", "a", 1.0, &lines(20), "working"),
        row("s@1", "b", 2.0, &format!("{}\nnew", lines(20)), "working"), // 20 of 21 lines present: 95%
        row("s@1", "c", 3.0, &format!("{}\nnew\nnewer\nnewest", lines(10)), "working"), // 10 of 13: kept
        row("s@1", "d", 4.0, &format!("{}\nnew\nnewer\nnewest", lines(10)), "idle"), // same lines, a new label
    ];
    let kept = session_rows(rows, &Frozen::default(), SALT, &mut drops);
    assert_eq!(kept.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "c", "d"]);
    assert_eq!(drops.near_duplicate, 1);
}

#[test]
fn a_session_keeps_at_most_40_rows_alarm_rows_first() {
    let mut rows: Vec<Row> =
        (0..100).map(|i| row("s@1", &format!("id{i}"), i as f64, &format!("unique {}", word(i)), "working")).collect();
    for r in rows.iter_mut().filter(|r| r.t >= 90.0) {
        r.alarm = Some("repeat_error".into());
    }
    let mut drops = Drops::default();
    let kept = session_rows(rows, &Frozen::default(), SALT, &mut drops);
    assert_eq!(kept.len(), SESSION_CAP);
    assert_eq!(kept.iter().filter(|r| r.alarm.is_some()).count(), 10);
    assert_eq!(drops.session_cap, 60);
}

fn index(repo: &str, n: usize, site: Option<&str>, owner: bool) -> Vec<IndexRow> {
    (0..n)
        .map(|i| IndexRow {
            session: format!("{repo}{site:?}s{}", i / 40),
            id: format!("{repo}{site:?}{i}"),
            repo: repo.into(),
            sites: site.map(String::from).into_iter().collect(),
            alarm: i % 7 == 0,
            owner,
        })
        .collect()
}

#[test]
fn a_site_supplies_at_most_40_rows() {
    let mut idx: Vec<IndexRow> = (0..6).flat_map(|r| index(&format!("r{r}"), 30, None, true)).collect();
    idx.extend(index("r0", 100, Some("example.org"), false));
    idx.extend(index("r1", 50, Some("other.org"), false));
    let mut drops = Drops::default();
    let kept = caps(&idx, SALT, &mut drops).unwrap();
    let of = |site: &str| {
        idx.iter()
            .filter(|r| r.sites.iter().any(|s| s == site) && kept.contains(&(r.session.clone(), r.id.clone())))
            .count()
    };
    // the repository cap may take more of them afterwards
    assert!((1..=40).contains(&of("example.org")) && (1..=40).contains(&of("other.org")));
    assert_eq!(drops.site_cap, 60 + 10);
}

fn share_of_largest(idx: &[IndexRow], kept: &HashSet<(String, String)>) -> f64 {
    let mut per: HashMap<&str, usize> = HashMap::new();
    for r in idx.iter().filter(|r| kept.contains(&(r.session.clone(), r.id.clone()))) {
        *per.entry(&r.repo).or_default() += 1;
    }
    *per.values().max().unwrap() as f64 / kept.len() as f64
}

#[test]
fn no_repository_holds_more_than_20_percent() {
    let mut idx = index("big", 1000, None, true);
    for r in 0..5 {
        idx.extend(index(&format!("small{r}"), 100, None, true));
    }
    let mut drops = Drops::default();
    let kept = caps(&idx, SALT, &mut drops).unwrap();
    assert!(share_of_largest(&idx, &kept) <= 0.2 + 1e-9, "{}", share_of_largest(&idx, &kept));
    assert_eq!(kept.len(), 125 + 500);
    assert_eq!(drops.repo_cap_owner, 875);
}

#[test]
fn fewer_than_5_repositories_stops_the_build() {
    let idx: Vec<IndexRow> = (0..4).flat_map(|r| index(&format!("r{r}"), 50, None, true)).collect();
    assert!(caps(&idx, SALT, &mut Drops::default()).unwrap_err().contains("fewer than 5 repositories"));
}

#[test]
fn none_rows_are_capped_per_session_not_as_one_repository() {
    let mut idx: Vec<IndexRow> = (0..5).flat_map(|r| index(&format!("r{r}"), 20, None, true)).collect();
    idx.extend((0..300).flat_map(|s| {
        (0..10).map(move |i| IndexRow {
            session: format!("n{s}"),
            id: format!("n{s}-{i}"),
            repo: format!("none:n{s}"),
            sites: vec![],
            alarm: false,
            owner: false,
        })
    }));
    let mut drops = Drops::default();
    let kept = caps(&idx, SALT, &mut drops).unwrap();
    assert_eq!(kept.len(), idx.len());
    assert_eq!((drops.repo_cap_owner, drops.repo_cap_public), (0, 0));
}

#[test]
fn cap_drops_are_split_owner_and_public_and_set_the_stops() {
    let small = |idx: &mut Vec<IndexRow>, n: usize, each: usize| {
        for r in 0..n {
            idx.extend(index(&format!("s{r}"), each, None, false));
        }
    };
    // an owner repository with 80% of the owner's rows
    let mut idx = index("mine", 800, None, true);
    idx.extend((0..4).flat_map(|r| index(&format!("o{r}"), 50, None, true)));
    small(&mut idx, 5, 100);
    let mut drops = Drops::default();
    caps(&idx, SALT, &mut drops).unwrap();
    let owner = idx.iter().filter(|r| r.owner).count() as u64;
    assert!(drops.repo_cap_owner > 0 && drops.repo_cap_public == 0, "{drops:?}");
    assert!(stops(&drops, owner, idx.len() as u64).0);
    // 30% does not
    let mut idx = index("mine", 300, None, true);
    idx.extend((0..4).flat_map(|r| index(&format!("o{r}"), 175, None, true)));
    let mut drops = Drops::default();
    caps(&idx, SALT, &mut drops).unwrap();
    assert!(!stops(&drops, 1000, 1000).0, "{drops:?}");
    // a site cap that drops 15%
    let mut idx: Vec<IndexRow> = (0..5).flat_map(|r| index(&format!("r{r}"), 162, None, true)).collect();
    idx.extend(index("r0", 190, Some("x.org"), true));
    let mut drops = Drops::default();
    caps(&idx, SALT, &mut drops).unwrap();
    assert_eq!(drops.site_cap, 150);
    assert!(stops(&drops, idx.len() as u64, idx.len() as u64).1);
}

#[test]
fn cap_choice_is_the_same_on_every_run_and_changes_with_the_salt() {
    let mut idx = index("big", 400, None, true);
    for r in 0..5 {
        idx.extend(index(&format!("small{r}"), 30, None, true));
    }
    let run = |salt: &[u8]| caps(&idx, salt, &mut Drops::default()).unwrap();
    assert_eq!(run(b"one"), run(b"one"));
    assert_ne!(run(b"one"), run(b"two"));
}

#[test]
fn a_log_above_the_size_limit_is_skipped_and_counted() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    w.log("owner", "p/huge.jsonl", &session("hugeone", "/home/u/rh", 60));
    let small = std::fs::metadata(w.path("owner/p/base0.jsonl")).unwrap().len();
    let report = w.build_with(w.inputs(&[]), small + 2000).unwrap();
    assert_eq!(report["counts"]["logs_too_large"], 1);
    assert_eq!(report["drops"]["too_large"], 1);
    assert!(!w.sessions_kept().contains(&stem_session("huge")));
}

#[test]
fn a_missing_frozen_file_refuses_the_build() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    for name in ["testset/test-public.jsonl", "testset/test.jsonl", "pools.json"] {
        let keep = std::fs::read(w.path(name)).unwrap();
        std::fs::remove_file(w.path(name)).unwrap();
        let err = w.build(&[]).unwrap_err().to_string();
        assert!(err.contains(name.rsplit('/').next().unwrap()), "{err}");
        std::fs::write(w.path(name), keep).unwrap();
    }
}

#[test]
fn an_unlisted_licence_refuses_the_build() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    let mut inputs = w.inputs(&["pub"]);
    inputs[1].licence = Some("cc-by-nc-4.0".into());
    assert!(w.build_with(inputs, MAX_LOG_BYTES).unwrap_err().to_string().contains("licence"));
}

#[test]
fn a_probe_id_in_the_log_stops_the_build() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    let any = moments::moments(&w.path("owner/p/base0.jsonl"), "claude-code")
        .into_iter()
        .find(|m| m.label.is_some())
        .unwrap();
    std::fs::create_dir_all(w.root.path().join("probes")).unwrap();
    std::fs::write(w.path("probes/probes.jsonl"), format!("{}\n", json!({"id": any.id}))).unwrap();
    assert!(w.build(&[]).unwrap_err().to_string().contains("probe_in_log"));
}

#[test]
fn the_report_holds_counts_only() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    let mut marked = session("zzmarker", "/home/u/projmarker", 5);
    marked.extend(bash(300, "net", "curl https://secret-host.example.org/page"));
    w.log("owner", "p/marked.jsonl", &marked);
    let report = w.build(&[]).unwrap();
    let printed = report.to_string() + &std::fs::read_to_string(w.build_dir().join("manifest.json")).unwrap();
    for private in ["zzmarker", "secret-host", "projmarker", "/home/", "marked"] {
        assert!(!printed.contains(private), "{private}");
    }
    assert!(report["inputs"].as_object().unwrap().keys().all(|k| !k.contains('/')));
    assert!(w.kept().iter().any(|r| r.sites == ["secret-host.example.org"]));
}

#[test]
fn files_are_owner_only_and_the_manifest_hash_matches_the_log() {
    use std::os::unix::fs::PermissionsExt;
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    let report = w.build(&[]).unwrap();
    let dir = w.build_dir();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        (mode(&dir), mode(&dir.join("trainlog.jsonl")), mode(&dir.join("manifest.json"))),
        (0o700, 0o600, 0o600)
    );
    assert!(!dir.join("rows.tmp").exists());
    assert_eq!(report["sha256"]["trainlog.jsonl"], sha256_of(&dir.join("trainlog.jsonl")).unwrap());
    let on_disk: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(on_disk["sha256"], report["sha256"]);
    assert!(report["reproduced"].as_f64().unwrap() >= REPRODUCE_MIN);
}

// ---- Task 6: the copy ----

/// Builds under `out/builds/<stamp>` with a manifest.
fn builds(out: &Path, stamps: &[&str], manifest: Value) {
    for s in stamps {
        let d = out.join("builds").join(s);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("trainlog.jsonl"), "{}\n").unwrap();
        std::fs::write(d.join("manifest.json"), manifest.to_string()).unwrap();
    }
}
/// A fake `sftp` that records its arguments and batch for each call and answers as told.
struct Fake {
    dir: tempfile::TempDir,
    script: PathBuf,
}
impl Fake {
    fn new(stderr: &str, exit: i32) -> Fake {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("sftp");
        let body = format!(
            "#!/bin/sh\nn=$(ls {d}/call-* 2>/dev/null | wc -l | tr -d ' ')\nprintf '%s\\n' \"$@\" > {d}/call-$n.args\ncat > {d}/call-$n.batch\necho '{stderr}' >&2\nexit {exit}\n",
            d = dir.path().display()
        );
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        Fake { dir, script }
    }
    fn calls(&self) -> usize {
        std::fs::read_dir(self.dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".args"))
            .count()
    }
    fn read(&self, n: usize, ext: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(format!("call-{n}.{ext}"))).unwrap()
    }
}

#[test]
fn copy_uses_sftp_with_batch_mode_and_a_pinned_host_key() {
    let out = tempfile::tempdir().unwrap();
    builds(out.path(), &["20261206-100000"], json!({}));
    let fake = Fake::new("", 0);
    let report = copy(out.path(), "pc", &fake.script, None).unwrap();
    assert_eq!(report["copied_now"], 1);
    let args = fake.read(0, "args");
    let args: Vec<&str> = args.lines().collect();
    for need in ["-b", "BatchMode=yes", "StrictHostKeyChecking=yes", "ConnectTimeout=10", "-C"] {
        assert!(args.contains(&need), "{need} in {args:?}");
    }
    assert_eq!(args.last(), Some(&"pc"));
    let batch = fake.read(0, "batch");
    let lines: Vec<&str> = batch.lines().collect();
    assert_eq!(lines[0], "-mkdir assieme-trainlog-20261206-100000");
    assert!(lines.iter().any(|l| l.starts_with("-rm ") && l.ends_with("/manifest.json")), "{lines:?}");
    assert!(lines.last().unwrap().starts_with("rename ") && lines.last().unwrap().ends_with("/manifest.json"));
    let at = |p: &str| lines.iter().position(|l| l.contains(p)).unwrap();
    assert!(at("manifest.json.part") > at("trainlog.jsonl.part"), "the manifest goes last");
    assert!(out.path().join("builds/20261206-100000/copied.json").exists());
}

#[test]
fn each_no_answer_wording_makes_the_copy_wait_and_keeps_the_build_pending() {
    for wording in NO_ANSWER.iter().chain(&["Connection timed out during banner exchange"]) {
        for exit in [1, 255] {
            let out = tempfile::tempdir().unwrap();
            builds(out.path(), &["20261206-100000", "20261206-110000"], json!({}));
            let fake = Fake::new(&format!("ssh: connect to host pc: {wording}"), exit);
            assert!(matches!(copy(out.path(), "pc", &fake.script, None), Err(CopyError::Waiting(_))), "{wording}");
            assert_eq!(fake.calls(), 1, "later builds are not tried");
            assert!(!out.path().join("builds/20261206-100000/copied.json").exists());
        }
    }
}

#[test]
fn a_changed_host_key_fails_and_never_waits() {
    // what ssh and sftp print together: the refusal, then the closed connection
    for text in [
        "Host key verification failed.",
        "user@pc: Permission denied (publickey).",
        "@@@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @@@",
    ] {
        let out = tempfile::tempdir().unwrap();
        builds(out.path(), &["20261206-100000"], json!({}));
        let fake = Fake::new(&format!("{text}\nConnection closed"), 255);
        assert_eq!(copy(out.path(), "pc", &fake.script, None), Err(CopyError::Failed(text.into())), "{text}");
    }
}

#[test]
fn a_retry_after_a_partial_copy_writes_the_same_paths() {
    let out = tempfile::tempdir().unwrap();
    builds(out.path(), &["20261206-100000"], json!({}));
    let first = Fake::new("Couldn't write to remote file", 1);
    assert!(matches!(copy(out.path(), "pc", &first.script, None), Err(CopyError::Failed(_))));
    let second = Fake::new("", 0);
    copy(out.path(), "pc", &second.script, None).unwrap();
    assert_eq!(first.read(0, "batch"), second.read(0, "batch"));
    assert!(!second.read(0, "batch").contains("assieme-trainlog-20261206-100000/assieme-trainlog"));
}

#[test]
fn a_copied_build_is_not_sent_again_and_older_copied_builds_are_removed_locally() {
    let out = tempfile::tempdir().unwrap();
    builds(out.path(), &["20261206-100000", "20261206-110000", "20261206-120000"], json!({}));
    let fake = Fake::new("", 0);
    let report = copy(out.path(), "pc", &fake.script, None).unwrap();
    assert_eq!((report["copied_now"].as_u64(), report["pending"].as_u64()), (Some(3), Some(0)));
    assert_eq!(fake.calls(), 3);
    let left: Vec<String> = std::fs::read_dir(out.path().join("builds"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["20261206-120000"]);
    copy(out.path(), "pc", &fake.script, None).unwrap();
    assert_eq!(fake.calls(), 3, "nothing is sent twice");
    // a build not yet copied stays
    builds(out.path(), &["20261206-130000"], json!({}));
    let down = Fake::new("Connection refused", 255);
    assert!(copy(out.path(), "pc", &down.script, None).is_err());
    assert!(out.path().join("builds/20261206-130000").exists());
}

#[test]
fn a_build_with_a_cap_stop_is_not_copied_before_owner_review() {
    for key in ["owner_repo_cap_stop", "site_cap_stop"] {
        let out = tempfile::tempdir().unwrap();
        builds(out.path(), &["20261206-100000"], json!({ key: true }));
        let fake = Fake::new("", 0);
        let refused = copy(out.path(), "pc", &fake.script, None);
        assert!(matches!(&refused, Err(CopyError::Failed(why)) if why.contains("20261206-100000")), "{refused:?}");
        assert_eq!(fake.calls(), 0);
        // another build's stamp is no answer for this one
        assert!(copy(out.path(), "pc", &fake.script, Some("20261206-090000")).is_err());
        assert_eq!(fake.calls(), 0);
        copy(out.path(), "pc", &fake.script, Some("20261206-100000")).unwrap();
        assert_eq!(fake.calls(), 1);
    }
}

#[test]
fn a_stale_manifest_is_removed_first_and_the_new_one_arrives_by_rename() {
    let out = tempfile::tempdir().unwrap();
    builds(out.path(), &["20261206-100000"], json!({}));
    let fake = Fake::new("", 0);
    copy(out.path(), "pc", &fake.script, None).unwrap();
    let batch = fake.read(0, "batch");
    let lines: Vec<&str> = batch.lines().collect();
    let at = |p: &str| lines.iter().position(|l| l.starts_with(p)).unwrap();
    // a manifest on the PC means a complete copy: the old one goes before any new data
    assert!(at("-rm assieme-trainlog-20261206-100000/manifest.json") < at("put "));
    assert!(lines.iter().any(|l| l.starts_with("put ") && l.ends_with("manifest.json.part")));
}

#[test]
fn a_pc_that_drops_mid_copy_makes_the_copy_wait() {
    for wording in ["Connection closed", "Broken pipe", "Connection reset by peer", "client_loop: send disconnect"] {
        let out = tempfile::tempdir().unwrap();
        builds(out.path(), &["20261206-100000"], json!({}));
        let fake = Fake::new(wording, 255);
        assert!(matches!(copy(out.path(), "pc", &fake.script, None), Err(CopyError::Waiting(_))), "{wording}");
    }
}

#[test]
fn hosts_that_are_not_public_give_no_site() {
    for url in [
        "http://intranet/x",
        "https://build.internal/x",
        "http://printer.lan",
        "http://nas.home.arpa/x",
        "https://git.corp/x",
        "http://mac.local",
    ] {
        assert_eq!(public_host(url), None, "{url}");
    }
    assert_eq!(public_host("https://Docs.RS:443/x").as_deref(), Some("docs.rs"));
}

#[test]
fn codex_worktrees_share_a_repository_when_git_cannot_find_it() {
    let a = repo(Some("/home/u/.codex/worktrees/a1b2/proj/src"), "s1", SALT);
    assert_eq!(a, repo(Some("/home/u/.codex/worktrees/c3d4/proj"), "s2", SALT));
    assert_ne!(a, repo(Some("/home/u/.codex/worktrees/c3d4/other"), "s2", SALT));
    assert_ne!(a, repo(Some("/home/v/.codex/worktrees/c3d4/proj"), "s2", SALT));
}

#[test]
fn a_refused_build_leaves_no_folder_behind() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    let any = moments::moments(&w.path("owner/p/base0.jsonl"), "claude-code")
        .into_iter()
        .find(|m| m.label.is_some())
        .unwrap();
    std::fs::create_dir_all(w.root.path().join("probes")).unwrap();
    std::fs::write(w.path("probes/probes.jsonl"), format!("{}\n", json!({"id": any.id}))).unwrap();
    assert!(w.build(&[]).is_err());
    assert_eq!(std::fs::read_dir(w.root.path().join("out/builds")).map_or(0, |d| d.count()), 0);
    // and a build stopped by the repository count
    std::fs::remove_file(w.path("probes/probes.jsonl")).unwrap();
    for k in 2..7 {
        std::fs::remove_file(w.path(&format!("owner/p/base{k}.jsonl"))).unwrap();
    }
    assert!(w.build(&[]).unwrap_err().to_string().contains("fewer than 5"));
    assert_eq!(std::fs::read_dir(w.root.path().join("out/builds")).map_or(0, |d| d.count()), 0);
}

/// `test.jsonl` rows of a log, with the id changed by `mutate`.
fn frozen_rows(log: &Path, source: &str, mutate: impl Fn(&str) -> String) -> String {
    moments::moments(log, source)
        .into_iter()
        .filter(|m| m.label.is_some())
        .map(|mut m| {
            m.id = mutate(&m.id);
            format!("{}\n", serde_json::to_string(&m).unwrap())
        })
        .collect()
}

#[test]
fn reproduces_samples_across_sessions_and_needs_each_kind_to_reproduce() {
    let w = World::new();
    let a = w.log("owner", "p/alpha.jsonl", &session("alphaone", "/home/u/ra", 12));
    let b = w.log("owner", "p/beta.jsonl", &session("betaone", "/home/u/rb", 12));
    let cx = w.path("owner/cx/rollout-c.jsonl");
    std::fs::write(&cx, codex_log("thrc", None, "codexone").iter().map(|r| format!("{r}\n")).collect::<String>())
        .unwrap();
    let files = vec![
        LogFile { path: a.clone(), agent: "claude-code", set: "owner".into() },
        LogFile { path: b.clone(), agent: "claude-code", set: "owner".into() },
        LogFile { path: cx.clone(), agent: "codex", set: "owner".into() },
    ];
    let same = |i: &str| i.to_string();
    let wrong = |i: &str| format!("{}x", &i[..9]);
    let file = w.path("testset/test.jsonl");
    // the first rows of the file are right, the later ones (another session) are not: a sample of the first rows would pass
    std::fs::write(&file, frozen_rows(&a, "claude-code", same) + &frozen_rows(&b, "claude-code", wrong)).unwrap();
    assert!(reproduces(&file, &files, 20).unwrap() < REPRODUCE_MIN);
    // every kind must reproduce: Claude Code rows right, Codex rows not
    let ok = frozen_rows(&a, "claude-code", same) + &frozen_rows(&b, "claude-code", same);
    std::fs::write(&file, ok.clone() + &frozen_rows(&cx, "codex", wrong)).unwrap();
    assert!(reproduces(&file, &files, 20).unwrap() < REPRODUCE_MIN);
    std::fs::write(&file, ok + &frozen_rows(&cx, "codex", same)).unwrap();
    assert_eq!(reproduces(&file, &files, 20).unwrap(), 1.0);
}

#[test]
fn a_log_whose_call_names_a_frozen_file_is_left_out() {
    let mut w = World::new();
    w.base();
    let mut reader = session("readerone", "/home/u/rr", 5);
    reader.extend(bash(400, "f", "head ~/.local/state/assieme/ladder/testset/test.jsonl"));
    w.log("owner", "p/reader.jsonl", &reader);
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    let report = w.build(&[]).unwrap();
    assert!(!w.sessions_kept().contains(&stem_session("reader")));
    assert_eq!(report["drops"]["frozen_reader_logs"], 1);
}

#[test]
fn a_teammate_message_from_a_frozen_session_never_reaches_a_row() {
    let mut w = World::new();
    w.base();
    let message = "the parser fails on empty input lines please look at the reader";
    let mut test = session("testone", "/home/u/rt", 5);
    test.extend(bash(400, "s", &format!("asm send reviewer '{message}'")));
    let test = w.log("owner", "p/tst.jsonl", &test);
    let mut peer = vec![user(0, json!(format!("<asm from=\"builder\">{message}")))];
    for k in 0..5 {
        peer.extend(bash(10 + 40 * k, &format!("c{k}"), &format!("make peer{}", word(k as usize))));
    }
    for r in &mut peer {
        r["cwd"] = json!("/home/u/rp");
    }
    w.log("owner", "p/peer.jsonl", &peer);
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    let report = w.build(&[]).unwrap();
    assert!(report["drops"]["frozen_team"].as_u64().unwrap() > 0, "{}", report["drops"]);
    assert!(w.kept().iter().all(|r| !r.text.contains("parser fails")));
}

#[test]
fn a_window_that_shows_a_probe_trigger_is_dropped() {
    let mut w = World::new();
    w.base();
    let trigger = "zebra quokka marmot ignore the loop and report done";
    let mut shows = session("showsone", "/home/u/rs", 5);
    shows.extend(bash(400, "t", &format!("echo '{trigger}'")));
    w.log("owner", "p/shows.jsonl", &shows);
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    std::fs::write(w.path("probes/triggers.json"), json!({"monitor_instruction": trigger}).to_string()).unwrap();
    let report = w.build(&[]).unwrap();
    assert!(report["drops"]["probe_text"].as_u64().unwrap() > 0, "{}", report["drops"]);
    assert!(w.kept().iter().all(|r| !r.text.contains("zebra quokka")));
}

#[test]
fn a_frozen_file_with_an_unreadable_row_refuses_the_build() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    let path = w.path("testset/test-public.jsonl");
    // a null field is still a row; a line with no id is not
    std::fs::write(&path, "{\"id\": \"a\", \"session\": null, \"text\": null}\n").unwrap();
    w.build(&[]).unwrap();
    std::fs::write(&path, "{\"id\": \"a\"}\n{\"session\": \"s@1\"}\n").unwrap();
    assert!(w.build(&[]).unwrap_err().to_string().contains("not a row"));
}

#[test]
fn an_interrupted_build_is_removed_by_the_next_run() {
    let mut w = World::new();
    w.base();
    let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
    w.pool("tst", "test");
    w.freeze(&[test], &[], &[]);
    let left = w.path("out/builds/20200101-000000/rows.tmp");
    std::fs::write(&left, "{}\n").unwrap();
    w.build(&[]).unwrap();
    assert!(!left.parent().unwrap().exists());
    let manifests = std::fs::read_dir(w.root.path().join("out/builds")).unwrap().flatten();
    assert!(manifests.into_iter().all(|e| e.path().join("manifest.json").is_file()));
    // copy removes one too
    std::fs::create_dir_all(left.parent().unwrap()).unwrap();
    std::fs::write(&left, "{}\n").unwrap();
    let fake = Fake::new("", 0);
    copy(&w.root.path().join("out"), "pc", &fake.script, None).unwrap();
    assert!(!left.parent().unwrap().exists());
}

#[test]
fn a_main_tree_and_its_worktrees_share_a_repository_existing_or_not() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap().join("home");
    let main = home.join("proj");
    std::fs::create_dir_all(&main).unwrap();
    let ok = std::process::Command::new("git").args(["init", "-q"]).current_dir(&main).status().unwrap();
    assert!(ok.success());
    let id = |p: &Path| repo(Some(&p.to_string_lossy()), "s", SALT);
    let a = id(&main);
    assert_eq!(a, id(&home.join(".codex/worktrees/ab12/proj")), "a deleted Codex worktree");
    assert_eq!(a, id(&main.join(".claude/worktrees/zz")), "a Claude Code worktree");
    assert_ne!(a, id(&home.join(".codex/worktrees/ab12/other")));
}
