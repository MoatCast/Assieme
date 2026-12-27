use super::*;
use serde_json::json;
use std::fs::File;

fn write(path: &Path, rows: &[Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
}
#[test]
fn head_reads_past_a_line_that_is_not_text() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("s.jsonl");
    let (first, timed) = (json!({"type": "summary"}), json!({"type": "user", "timestamp": "2026-11-25T10:00:00Z"}));
    std::fs::write(&file, [first.to_string().as_bytes(), b"\n\xff\xfe\n", timed.to_string().as_bytes()].concat())
        .unwrap();
    let (got, at) = head(&file);
    assert_eq!(got.map(Value::Object), Some(first));
    assert_eq!(at, Some("2026-11-25T10:00:00Z".parse().unwrap()));
}
fn old() -> Timestamp {
    "2026-01-01T00:00:00Z".parse().unwrap()
}
fn set_mtime(path: &Path, at: Timestamp) {
    File::options().write(true).open(path).unwrap().set_modified(SystemTime::try_from(at).unwrap()).unwrap();
}
fn claude_prompt(uuid: &str, text: &str) -> Value {
    json!({"type": "user", "uuid": uuid, "timestamp": "2026-12-01T10:00:00Z", "message": {"role": "user", "content": text}})
}
fn claude_edit(uuid: &str, id: &str, file: &str) -> [Value; 2] {
    [
        json!({"type": "assistant", "uuid": uuid, "timestamp": "2026-12-01T10:00:01Z", "message": {"id": uuid, "content": [
            {"type": "tool_use", "id": id, "name": "Edit", "input": {"file_path": file, "old_string": "a", "new_string": "b"}}]}}),
        json!({"type": "user", "uuid": format!("{uuid}r"), "timestamp": "2026-12-01T10:00:02Z", "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "content": "ok"}]}}),
    ]
}
fn claude_test(uuid: &str, id: &str) -> [Value; 2] {
    [
        json!({"type": "assistant", "uuid": uuid, "timestamp": "2026-12-01T10:00:03Z", "message": {"id": uuid, "content": [
            {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": "pytest"}}]}}),
        json!({"type": "user", "uuid": format!("{uuid}r"), "timestamp": "2026-12-01T10:00:04Z", "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "content": "3 passed"}]}}),
    ]
}
fn claude_end(uuid: &str) -> Value {
    json!({"type": "assistant", "uuid": uuid, "timestamp": "2026-12-01T10:00:05Z", "message": {"id": uuid,
        "stop_reason": "end_turn", "content": [{"type": "text", "text": "done"}]}})
}
fn session(path: &Path, rows: &[Value]) -> Session {
    write(path, rows);
    Session { path: path.into(), source: "claude", subagent: false, cwd: "/tmp/wt/a".into(), started: None }
}
fn as_rows(values: &[Value]) -> Vec<Map<String, Value>> {
    values.iter().map(|v| v.as_object().unwrap().clone()).collect()
}

#[test]
fn finds_claude_sessions_and_subagents_by_folder() {
    let d = tempfile::tempdir().unwrap();
    let p = claude_prompt("u", "hand written");
    write(&d.path().join("-tmp-wt-a/s1.jsonl"), std::slice::from_ref(&p));
    write(&d.path().join("-tmp-wt-a/s1/subagents/x.jsonl"), std::slice::from_ref(&p));
    write(&d.path().join("-tmp-wt-b/s2.jsonl"), &[p]);
    let found = sessions(Path::new("/tmp/wt/a"), old(), d.path(), &d.path().join("none"));
    assert_eq!(found.len(), 2);
    assert_eq!(found.iter().filter(|s| s.subagent).count(), 1);
    assert!(found.iter().all(|s| s.source == "claude" && s.cwd == "/tmp/wt/a"));
}

#[test]
fn finds_codex_sessions_by_first_line_cwd() {
    let d = tempfile::tempdir().unwrap();
    let meta =
        |cwd: &str| json!({"timestamp": "2026-12-01T10:00:00Z", "type": "session_meta", "payload": {"cwd": cwd}});
    write(&d.path().join("2026/12/01/a.jsonl"), &[meta("/tmp/wt/a")]);
    write(&d.path().join("2026/12/01/b.jsonl"), &[meta("/tmp/wt/b")]);
    let found = sessions(Path::new("/tmp/wt/a"), old(), &d.path().join("none"), d.path());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].source, "codex");
    assert_eq!(found[0].cwd, "/tmp/wt/a");
    assert!(found[0].started.is_some());
}

#[test]
fn skips_sessions_older_than_the_branch() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("-tmp-wt-a/s1.jsonl");
    write(&path, &[claude_prompt("u", "hand written")]);
    set_mtime(&path, "2026-06-01T00:00:00Z".parse().unwrap());
    let since: Timestamp = "2026-07-01T00:00:00Z".parse().unwrap();
    assert!(sessions(Path::new("/tmp/wt/a"), since, d.path(), d.path()).is_empty());
    assert_eq!(sessions(Path::new("/tmp/wt/a"), old(), d.path(), d.path()).len(), 1);
}

#[test]
fn dedupes_resumed_rows_by_uuid() {
    let d = tempfile::tempdir().unwrap();
    let shared: Vec<Value> = (1..=3).map(|i| claude_prompt(&format!("s{i}"), "hand written")).collect();
    let mut second = shared.clone();
    second.push(claude_prompt("own", "hand written"));
    let a = session(&d.path().join("a.jsonl"), &shared);
    let b = session(&d.path().join("b.jsonl"), &second);
    assert_eq!(rows(&[&a, &b]).len(), 4);
}

#[test]
fn last_edit_turn_includes_later_test_only_turns() {
    let d = tempfile::tempdir().unwrap();
    let mut v = vec![claude_prompt("p1", "first")];
    v.extend(claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs"));
    v.push(claude_end("end1"));
    v.push(claude_prompt("p2", "second"));
    v.extend(claude_test("b1", "t2"));
    v.push(claude_end("end2"));
    let s = session(&d.path().join("s.jsonl"), &v);
    let Read::Turn(t) = read(&s, "2026-12-01T10:00:06Z".parse().unwrap(), true, &[]) else { panic!("no turn") };
    assert_eq!((t.start, t.last_edit, t.end), (0, 1, 7));
    assert_eq!(t.source, "claude");
}

#[test]
fn turn_without_end_is_working_until_quiet() {
    let d = tempfile::tempdir().unwrap();
    let mut v = vec![claude_prompt("p1", "first")];
    v.extend(claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs"));
    let s = session(&d.path().join("s.jsonl"), &v);
    let now = Timestamp::now();
    set_mtime(&s.path, now);
    assert!(matches!(read(&s, now, true, &[]), Read::Working));
    let later = now + jiff::SignedDuration::from_secs(QUIET_S + 1);
    assert!(matches!(read(&s, later, true, &[]), Read::Turn(_)));
}

#[test]
fn pane_gone_counts_as_ended() {
    let d = tempfile::tempdir().unwrap();
    let mut v = vec![claude_prompt("p1", "first")];
    v.extend(claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs"));
    let s = session(&d.path().join("s.jsonl"), &v);
    let now = Timestamp::now();
    set_mtime(&s.path, now);
    assert!(matches!(read(&s, now, false, &[]), Read::Turn(_)));
}

#[test]
fn no_edit_anywhere_is_not_found() {
    let d = tempfile::tempdir().unwrap();
    let mut v = vec![claude_prompt("p1", "first")];
    v.extend(claude_test("b1", "t2"));
    v.push(claude_end("end1"));
    let s = session(&d.path().join("s.jsonl"), &v);
    assert!(matches!(read(&s, Timestamp::now(), false, &["src/x.rs".into()]), Read::NotFound));
}

#[test]
fn a_shell_edit_of_a_changed_file_makes_a_turn() {
    let d = tempfile::tempdir().unwrap();
    let bash = |uuid: &str, id: &str, command: &str| {
        let mut s = claude_test(uuid, id);
        s[0]["message"]["content"][0]["input"]["command"] = json!(command);
        s
    };
    let mut v = vec![claude_prompt("p1", "first")];
    v.extend(bash("b1", "t1", "cd runtime && perl -0pi -e 's/a/b/' crates/x/src/newteam.rs"));
    v.extend(claude_test("b2", "t2"));
    v.push(claude_end("end1"));
    let s = session(&d.path().join("s.jsonl"), &v);
    let changed = ["runtime/crates/x/src/newteam.rs".to_string()];
    let Read::Turn(t) = read(&s, Timestamp::now(), false, &changed) else { panic!("no turn") };
    assert_eq!(t.last_edit, 1);
    assert!(edits(&t.rows, "/tmp/wt/a", "/tmp/wt/a").is_empty(), "a shell edit is not an edit call");
    // a write in a command that then fails still moves the last edit
    let mut failed = bash("b3", "t3", "sed -i '' 's/a/b/' crates/x/src/newteam.rs && cargo build");
    failed[1]["message"]["content"][0]["is_error"] = json!(true);
    let mut later = v.clone();
    later.pop();
    later.extend(failed);
    later.push(claude_end("end2"));
    let s = session(&d.path().join("f.jsonl"), &later);
    let Read::Turn(t) = read(&s, Timestamp::now(), false, &changed) else { panic!("no turn") };
    assert_eq!(t.last_edit, later.len() - 3);
    // a command that only reads the file is no edit
    let read_only = session(&d.path().join("r.jsonl"), &bash("b1", "t1", "grep -n x crates/x/src/newteam.rs"));
    assert!(matches!(read(&read_only, Timestamp::now(), false, &changed), Read::NotFound));
}

#[test]
fn shell_edits_are_writes_that_name_the_file() {
    let f = "runtime/crates/x/src/newteam.rs";
    for command in [
        "sed -i '' 's/a/b/' runtime/crates/x/src/newteam.rs",
        "cd runtime && perl -0pi -e 's/a/b/' crates/x/src/newteam.rs",
        "cat > crates/x/src/newteam.rs <<'EOF'\nfn a() {}\nEOF",
        "printf x >> /wt/runtime/crates/x/src/newteam.rs",
        "echo x | tee -a newteam.rs",
        "cp /tmp/newteam.rs runtime/crates/x/src/newteam.rs",
        "mv runtime/crates/x/src/new.rs runtime/crates/x/src/newteam.rs && cargo test",
        "python3 - <<'PY'\nfrom pathlib import Path\np = Path('runtime/crates/x/src/newteam.rs')\np.write_text(p.read_text().replace('a', 'b'))\nPY",
        "python3 -c \"open('crates/x/src/newteam.rs', 'w').write('x')\"",
        "install -m 644 /tmp/n.rs runtime/crates/x/src/newteam.rs",
        "cargo build && install /tmp/n.rs newteam.rs",
        "install /tmp/a.rs a.rs\ninstall /tmp/n.rs newteam.rs",
        "sudo install -m 644 /tmp/n.rs newteam.rs",
        "/usr/bin/install /tmp/n.rs newteam.rs",
        "if true; then install /tmp/n.rs newteam.rs; fi",
    ] {
        assert!(shell_edit(command, f), "{command}");
    }
    for command in [
        "cat runtime/crates/x/src/newteam.rs",
        "cargo test 2>&1 > /tmp/out.txt && grep newteam.rs /tmp/out.txt",
        "cp runtime/crates/x/src/newteam.rs /tmp/backup.rs",
        "sed -n 1,20p runtime/crates/x/src/newteam.rs",
        "sed -i '' 's/a/b/' runtime/crates/x/src/other.rs",
        "python3 -c \"print(open('newteam.rs').read())\"",
        "pip install -r newteam.rs",
        "npm install runtime/crates/x/src/newteam.rs",
        "npm install --save-dev runtime/crates/x/src/newteam.rs",
        "cargo install --path runtime/crates/x/src/newteam.rs",
        "cargo test && pip install newteam.rs",
        "cargo test && pip install -r newteam.rs",
        "sudo pip install -r newteam.rs",
    ] {
        assert!(!shell_edit(command, f), "{command}");
    }
}

#[test]
fn a_codex_script_that_writes_with_python_makes_a_turn() {
    let d = tempfile::tempdir().unwrap();
    let item = |p: Value| json!({"timestamp": "2026-12-01T10:00:00Z", "type": "response_item", "payload": p});
    let js = "const r = await tools.exec_command({cmd: `python3 - <<'PY'\nfrom pathlib import Path\nPath('src/trainlog.rs').write_text('x')\nPY`}); text(r);";
    let rows = [
        json!({"timestamp": "2026-12-01T10:00:00Z", "type": "session_meta", "payload": {"cwd": "/tmp/wt/a"}}),
        item(json!({"type": "custom_tool_call", "name": "exec", "call_id": "c1", "input": js})),
        item(
            json!({"type": "custom_tool_call_output", "call_id": "c1", "output": "Script completed\nOutput:\n{\"exit_code\":0}"}),
        ),
    ];
    write(&d.path().join("c.jsonl"), &rows);
    let s = Session {
        path: d.path().join("c.jsonl"),
        source: "codex",
        subagent: false,
        cwd: "/tmp/wt/a".into(),
        started: None,
    };
    let Read::Turn(t) = read(&s, Timestamp::now(), false, &["src/trainlog.rs".into()]) else { panic!("no turn") };
    assert_eq!(t.last_edit, 1);
}

#[test]
fn edits_are_repo_relative() {
    let claude = as_rows(&[
        claude_prompt("p", "first"),
        claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs")[0].clone(),
        claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs")[1].clone(),
        claude_edit("e2", "t2", "/elsewhere/z.rs")[0].clone(),
        claude_edit("e2", "t2", "/elsewhere/z.rs")[1].clone(),
    ]);
    assert_eq!(edits(&claude, "/tmp/wt/a", "/tmp/wt/a"), vec![("src/x.rs".to_string(), 1)]);
    let patch = "*** Begin Patch\n*** Update File: src/y.rs\n@@\n-a\n+b\n*** End Patch";
    let item =
        |payload: Value| json!({"timestamp": "2026-12-01T10:00:00Z", "type": "response_item", "payload": payload});
    let codex = as_rows(&[
        json!({"timestamp": "2026-12-01T10:00:00Z", "type": "session_meta", "payload": {"cwd": "/tmp/wt/a"}}),
        item(json!({"type": "custom_tool_call", "name": "apply_patch", "call_id": "c1", "input": patch})),
        item(
            json!({"type": "custom_tool_call_output", "call_id": "c1", "output": "Success. Updated the following files:\nM src/y.rs"}),
        ),
    ]);
    assert_eq!(edits(&codex, "/tmp/wt/a", "/tmp/wt/a"), vec![("src/y.rs".to_string(), 1)]);
}

#[test]
fn step_numbers_count_from_the_file_start() {
    let mut v = vec![claude_prompt("p1", "first")];
    v.extend(claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs"));
    v.insert(0, json!({"type": "file-history-snapshot"}));
    v.push(claude_end("end1"));
    let rows = as_rows(&v);
    let steps = window::steps(&rows);
    assert_eq!(steps[0].row, 1, "the first row is no step");
    assert_eq!(step_number(&rows, steps[2].row), Some(3));
    assert_eq!(step_number(&rows, 0), None);
}

#[test]
fn folder_name_turns_every_non_alphanumeric_into_a_dash() {
    let d = tempfile::tempdir().unwrap();
    write(&d.path().join("-tmp-my-wt-a/s1.jsonl"), &[claude_prompt("u", "hand written")]);
    let found = sessions(Path::new("/tmp/my wt_a"), old(), d.path(), &d.path().join("none"));
    assert_eq!(found.len(), 1);
}

#[test]
fn a_symlink_loop_ends() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("-tmp-wt-a");
    write(&dir.join("s1.jsonl"), &[claude_prompt("u", "hand written")]);
    std::os::unix::fs::symlink(&dir, dir.join("loop")).unwrap();
    assert_eq!(sessions(Path::new("/tmp/wt/a"), old(), d.path(), &d.path().join("none")).len(), 1);
}

#[test]
fn started_comes_from_the_first_row_with_a_timestamp() {
    let d = tempfile::tempdir().unwrap();
    let rows = [json!({"type": "file-history-snapshot"}), claude_prompt("u", "hand written")];
    write(&d.path().join("-tmp-wt-a/s1.jsonl"), &rows);
    let found = sessions(Path::new("/tmp/wt/a"), old(), d.path(), &d.path().join("none"));
    assert_eq!(found[0].started, Some("2026-12-01T10:00:00Z".parse().unwrap()));
}

#[test]
fn branch_born_is_the_last_reflog_entry() {
    let d = tempfile::tempdir().unwrap();
    let p = std::fs::canonicalize(d.path()).unwrap().to_string_lossy().into_owned();
    let git = |args: &[&str]| assert!(crate::worktree::git_env(&p, args, &[]).unwrap().status.success());
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "T"]);
    git(&["config", "user.email", "t@t"]);
    git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&["branch", "work"]);
    let born = branch_born(&p, "work").unwrap();
    assert!((Timestamp::now().as_second() - born.as_second()).abs() < 60);
    assert_eq!(branch_born(&p, "missing"), None);
}
