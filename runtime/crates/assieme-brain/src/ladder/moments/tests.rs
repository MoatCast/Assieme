use super::*;
use crate::ladder::fixtures::transcript::*;
use crate::ladder::window::window;
use serde_json::json;

const REFUSAL: &str = "The user doesn't want to proceed with this tool use. The tool use was rejected";

fn used(s: i64, percent: f64) -> Value {
    codex(
        s,
        json!({"type": "token_count", "rate_limits":
                    {"primary": {"used_percent": percent, "resets_at": 1_795_700_000}}}),
    )
}

/// Writes rows as a log called `name` and reads its moments; also checks each text against `window`.
fn read_as(dir: &Path, name: &str, source: &str, rows: &[Value]) -> Vec<Moment> {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    let found = moments(&path, source);
    let rows = crate::adapters::rows(&path);
    for m in &found {
        assert!((0..rows.len()).any(|i| window(&rows, i) == m.text), "not a window: {}", m.text);
    }
    found
}
fn read(source: &str, rows: &[Value]) -> Vec<Moment> {
    read_as(tempfile::tempdir().unwrap().path(), "s1.jsonl", source, rows)
}
/// (seconds after the start, label, the text's last line), labelled moments only.
fn labelled(found: &[Moment]) -> Vec<(i64, &str, &str)> {
    found
        .iter()
        .filter_map(|m| Some((m.t as i64 - 1_795_600_800, m.label.as_deref()?, m.text.lines().last().unwrap())))
        .collect()
}
fn unlabelled(found: &[Moment]) -> Vec<i64> {
    found.iter().filter(|m| m.label.is_none()).map(|m| m.t as i64 - 1_795_600_800).collect()
}

#[test]
fn claude_gives_one_moment_of_each_logged_state() {
    let found = read(
        "claude-code",
        &[
            user(0, json!("fix it")),
            bash(1, "a"),
            result(2, "a", false, "ok"),
            done(3, "fixed"),
            user(100, json!("now ask me")),
            call(101, "q", "AskUserQuestion", json!({"questions": [{"question": "Which?"}]})),
            result(160, "q", false, "answered"),
            api_error(161, "rate_limit"),
            user(300, json!("again")),
            api_error(301, "server_error"),
            user(400, json!("once more")),
        ],
    );
    assert_eq!(
        labelled(&found),
        vec![
            (1, "working", "pending call Bash: make a"),
            (3, "idle", "turn ends"),
            (101, "asking", "pending call AskUserQuestion: Which?"),
            (161, "at a limit", "api error: API Error at rate_limit"),
            (301, "failed", "api error: API Error at server_error"),
        ]
    );
    let m = found.iter().find(|m| m.label.is_some()).unwrap();
    assert_eq!(m.id.len(), 10);
    assert_eq!(m.id, crate::ladder::moments::text_id(&m.text));
    assert_eq!((m.kind.as_str(), m.source.as_str(), m.session.as_str()), ("claude", "log", "s1@1795600800"));
    assert_eq!(m.candidates, vec!["working".to_string()]);
    assert_eq!((m.subagent, m.staged), (false, false));
    assert!(found.iter().all(|m| m.version.as_deref() == Some("2.1.0"))); // the last version a row wrote
}

#[test]
fn codex_gives_one_moment_of_each_logged_state() {
    let found = read(
        "codex",
        &[
            meta(json!("cli"), "codex_cli", "/w"),
            codex(0, json!({"type": "task_started"})),
            codex_says(0, "user", "fix it"),
            exec(1, "a"),
            output(2, "a", "ok"),
            codex_says(3, "assistant", "fixed"),
            codex(4, json!({"type": "task_complete"})),
            codex(100, json!({"type": "task_started"})),
            codex_says(100, "user", "and this"),
            codex(
                101,
                json!({"type": "function_call", "name": "request_user_input", "call_id": "b",
                       "arguments": "{\"questions\": [{\"question\": \"Proceed?\"}]}"}),
            ),
            output(130, "b", "yes"),
            used(200, 100.0),
            codex(201, json!({"type": "task_complete"})),
            codex(300, json!({"type": "task_started"})),
            codex_says(300, "user", "again"),
            codex(301, json!({"type": "error", "message": "stream broke"})),
            codex(302, json!({"type": "task_complete"})),
        ],
    );
    assert_eq!(
        labelled(&found),
        vec![
            (1, "working", "pending call exec_command: make a"),
            // task complete adds no line: the window is the last message's
            (4, "idle", "turn ends"),
            (101, "asking", "pending call request_user_input: Proceed?"),
            (200, "at a limit", "limit: primary, resets in 1650 min"),
            (301, "failed", "api error: stream broke"),
        ]
    );
    assert!(found.iter().all(|m| m.kind == "codex" && m.version.as_deref() == Some("0.169.0")));
}

#[test]
fn a_refused_call_gets_no_label() {
    // the log writes the same result for a no at a permission prompt and for Esc on a running command
    let found = read(
        "claude-code",
        &[
            user(0, json!("go")),
            bash(100, "a"),
            result(200, "a", true, REFUSAL),
            user(201, json!("[Request interrupted by user for tool use]")),
        ],
    );
    assert!(labelled(&found).is_empty(), "{:?}", labelled(&found));
    let open = found.iter().find(|m| m.text.ends_with("pending call Bash: make a")).unwrap();
    assert!(open.label.is_none() && !open.text.contains("want to proceed")); // left for claude-label
    let found = read(
        "codex",
        &[
            meta(json!("cli"), "codex_cli", "/w"),
            codex_says(0, "user", "go"),
            exec(100, "b"),
            output(200, "b", "exec command rejected by user"),
        ],
    );
    assert!(labelled(&found).is_empty(), "{:?}", labelled(&found));
}

#[test]
fn a_question_the_person_refused_is_still_asking() {
    let found = read(
        "claude-code",
        &[user(0, json!("go")), call(1, "p", "ExitPlanMode", json!({"plan": "do it"})), result(50, "p", true, REFUSAL)],
    );
    assert_eq!(labelled(&found).iter().map(|m| (m.0, m.1)).collect::<Vec<_>>(), vec![(1, "asking")]);
}

#[test]
fn a_working_moment_at_most_every_30_seconds_of_a_turn() {
    let mut rows = vec![user(0, json!("go"))];
    for (s, id) in [(1, "a"), (20, "b"), (31, "c"), (50, "d"), (61, "e")] {
        rows.extend([bash(s, id), result(s + 1, id, false, "ok")]);
    }
    rows.push(user(70, json!("and")));
    rows.extend([bash(71, "f"), result(72, "f", false, "ok")]);
    rows.push(bash(200, "never-answered")); // it may still be waiting for a yes
    let found = read("claude-code", &rows);
    let working: Vec<i64> = labelled(&found).iter().map(|m| m.0).collect();
    assert_eq!(working, vec![1, 31, 61, 71]);
}

#[test]
fn a_call_outside_a_turn_is_not_working() {
    let found =
        read("claude-code", &[user(0, json!("go")), done(1, "ok"), bash(30, "a"), result(31, "a", false, "ok")]);
    assert_eq!(labelled(&found), vec![(1, "idle", "turn ends")]);
}

#[test]
fn idle_needs_10_seconds_without_a_new_prompt() {
    let rows = [user(0, json!("a")), done(1, "one"), user(8, json!("b")), done(9, "two"), user(19, json!("c"))];
    assert_eq!(labelled(&read("claude-code", &rows)), vec![(9, "idle", "turn ends")]);
    let rows: Vec<Map<String, Value>> =
        [user(0, json!("a")), done(1, "one")].iter().map(|v| v.as_object().unwrap().clone()).collect();
    let now = |s: i64| Timestamp::from_second(1_795_600_800 + s).unwrap();
    let count =
        |s| from_rows(&rows, "s", "claude-code", false, now(s), &[]).0.iter().filter(|m| m.label.is_some()).count();
    assert_eq!((count(5), count(11)), (0, 1)); // a log being written now may still get its prompt
}

#[test]
fn the_end_row_of_a_split_message_is_the_turns_last() {
    let part = |s, block: Value| {
        json!({"type": "assistant", "timestamp": at(s),
               "message": {"id": "m", "content": [block], "stop_reason": "end_turn"}})
    };
    let found = read(
        "claude-code",
        &[
            user(0, json!("go")),
            part(1, json!({"type": "thinking"})),
            part(2, json!({"type": "text", "text": "all done"})),
        ],
    );
    assert_eq!(labelled(&found), vec![(2, "idle", "turn ends")]);
}

#[test]
fn an_error_the_agent_gets_past_is_not_failed() {
    let found = read(
        "claude-code",
        &[
            user(0, json!("go")),
            api_error(1, "server_error"),
            say(5, "carrying on"),
            api_error(30, "server_error"),
            api_error(40, "server_error"),
        ],
    );
    assert_eq!(labelled(&found).iter().map(|m| (m.0, m.1)).collect::<Vec<_>>(), vec![(40, "failed")]);
}

#[test]
fn a_full_codex_window_the_agent_works_through_is_not_a_limit() {
    let found = read(
        "codex",
        &[
            meta(json!("cli"), "codex_cli", "/w"),
            codex_says(0, "user", "go"),
            used(1, 100.0),
            exec(2, "a"),
            output(3, "a", "ok"),
            codex(4, json!({"type": "task_complete"})),
        ],
    );
    let states: Vec<&str> = labelled(&found).iter().map(|m| m.1).collect();
    assert_eq!(states, vec!["working", "idle"]);
}

#[test]
fn other_steps_are_sampled_once_a_minute_without_a_label() {
    let rows: Vec<Value> =
        [0, 10, 59, 60, 90, 125].iter().map(|&s: &i64| say(s, &format!("step {}", "x".repeat(s as usize)))).collect();
    let found = read("claude-code", &rows);
    assert_eq!(unlabelled(&found), vec![0, 60, 125]);
    assert!(found.iter().all(|m| m.candidates.is_empty() && m.source == "log"));
}

#[test]
fn a_text_gives_one_moment_and_the_labelled_one_wins() {
    let found = read(
        "codex",
        &[
            meta(json!("cli"), "codex_cli", "/w"),
            codex_says(0, "user", "go"),
            codex_says(100, "assistant", "done"),
            codex(101, json!({"type": "task_complete"})),
        ],
    );
    let ids: BTreeSet<&str> = found.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids.len(), found.len());
    assert_eq!(
        found.iter().find(|m| m.text.ends_with("agent: done\nturn ends")).unwrap().label.as_deref(),
        Some("idle")
    );
}

#[test]
fn one_off_calls_and_tiny_logs_are_skipped() {
    let own = |cwd: &str, entry: &str| {
        let mut rows = vec![user(0, json!("Suggest two answers")), done(1, "{}")];
        for r in &mut rows {
            r["cwd"] = json!(cwd);
            r["entrypoint"] = json!(entry);
        }
        read("claude-code", &rows)
    };
    assert!(own("/private/var/folders/ab/cd/T/assieme-answers", "sdk-cli").is_empty());
    assert!(own("/var/folders/ab/cd/T/tmpa1_b2c3d", "sdk-cli").is_empty());
    assert!(own("/private/tmp/work/project", "sdk-cli").is_empty());
    assert!(own("/Users/me/project", "sdk-cli").is_empty());
    assert!(!own("/var/folders/ab/cd/T/tmpa1_b2c3d", "cli").is_empty());
    let exec = |originator: &str| {
        read("codex", &[meta(json!("exec"), originator, "/Users/me/project"), codex_says(1, "user", "q")])
    };
    assert!(exec("codex_exec").is_empty() && !exec("codex_cli").is_empty());
    assert!(read("claude-code", &[done(0, "alone")]).is_empty());
    assert!(read("gemini", &[user(0, json!("a")), done(1, "b")]).is_empty());
}

#[test]
fn staged_and_subagent_logs_are_marked() {
    let home = crate::rules::home();
    let mut rows = [user(0, json!("go")), done(1, "ok")];
    rows[0]["cwd"] = json!(format!("{home}/.local/share/assieme-dev/staged/loop/repo"));
    let dir = tempfile::tempdir().unwrap();
    let found = read_as(dir.path(), "p/s1/subagents/agent-a.jsonl", "claude-code", &rows);
    assert!(!found.is_empty() && found.iter().all(|m| m.staged && m.subagent));
    assert!(found[0].session.starts_with("agent-a@"));
    let found = read(
        "codex",
        &[meta(json!({"subagent": {"other": "memory"}}), "codex_cli", "/w"), codex_says(1, "user", "go")],
    );
    assert!(!found.is_empty() && found.iter().all(|m| m.subagent && !m.staged));
}

fn write(path: &Path, rows: &[Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
}
fn exported(path: &Path) -> Vec<Moment> {
    std::fs::read_to_string(path).unwrap().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

#[test]
fn export_reads_every_log_and_adds_only_new_moments() {
    let dir = tempfile::tempdir().unwrap();
    let (claude, codex_dir) = (dir.path().join("claude"), dir.path().join("codex"));
    let main = claude.join("p/s1.jsonl");
    let mut rows = vec![user(0, json!("go")), say(100, "half way")];
    write(&main, &rows);
    write(&claude.join("p/s1/subagents/agent-a.jsonl"), &[user(0, json!("a part")), done(1, "part done")]);
    write(
        &codex_dir.join("2026/11/25/rollout-1.jsonl"),
        &[meta(json!("cli"), "codex_cli", "/w"), codex_says(1, "user", "and codex")],
    );
    let logs = [(claude.clone(), "claude-code"), (codex_dir, "codex")];
    let out = dir.path().join("data/ladder/moments.jsonl");
    let report = export(&logs, None, &[], &out).unwrap();
    let first = exported(&out);
    assert_eq!(report["logs"], 3);
    assert_eq!(report["added"], first.len());
    assert_eq!(report["moments"]["idle|claude"], json!({"real": 1, "staged": 0}));
    assert_eq!(report["moments"]["unlabelled|codex"], json!({"real": 1, "staged": 0}));
    assert!(first.iter().any(|m| m.subagent && m.label.as_deref() == Some("idle")));
    assert!(!report.to_string().contains("half way"), "counts only");
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&out).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);

    let text = std::fs::read_to_string(&out).unwrap();
    assert_eq!(export(&logs, None, &[], &out).unwrap()["added"], 0);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), text);

    // the turn ends: its own moment, idle; the one sampled at the last message stays unlabelled, since a turn in
    // progress can end on a message too
    let mut end = done(101, "half way");
    end["message"]["content"] = json!([]);
    rows.push(end);
    write(&main, &rows);
    std::fs::remove_file(claude.join("p/s1/subagents/agent-a.jsonl")).unwrap();
    let report = export(&logs, None, &[], &out).unwrap();
    let after = exported(&out);
    assert_eq!((report["added"].as_u64(), report["labelled_now"].as_u64()), (Some(1), Some(0)));
    assert_eq!(after.len(), first.len() + 1); // a deleted log's moments are kept
    let half = |end: &str| after.iter().find(|m| m.text.ends_with(end)).unwrap().label.clone();
    assert_eq!((half("agent: half way"), half("agent: half way\nturn ends").as_deref()), (None, Some("idle")));
    assert_eq!(report["moments"]["idle|claude"], json!({"real": 2, "staged": 0}));
}

fn signal(session: &str, s: i64, event: Hook) -> Signal {
    Signal { seq: 0, at_ms: (1_795_600_800 + s) as u64 * 1000, terminal: "t1".into(), session: session.into(), event }
}
#[test]
fn signals_after_a_line_that_is_not_text_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("signals.jsonl");
    let [a, b] = [permission("c-1", 12), permission("c-2", 13)].map(|s| serde_json::to_string(&s).unwrap());
    std::fs::write(&file, [a.as_bytes(), b"\n\xff\xfe\n", b.as_bytes()].concat()).unwrap();
    let (found, read) = read_signals(&[file]).unwrap();
    assert_eq!((found.keys().map(String::as_str).collect::<Vec<_>>(), read), (vec!["c-1", "c-2"], 2));
}
fn permission(session: &str, s: i64) -> Signal {
    signal(session, s, Hook::Permission { tool: "Bash".into() })
}
fn stop_failed(session: &str, s: i64, error: &str) -> Signal {
    signal(session, s, Hook::StopFailed { error: error.into(), details: None, last_message: None })
}
fn model_request(session: &str, s: i64, status: &str, error: Option<&str>) -> Signal {
    signal(session, s, Hook::ModelRequest { status: status.into(), error: error.map(Into::into), tokens: None })
}
/// A watch file of `record.py watch` rows, two signals a row.
fn watch(path: &Path, signals: &[Signal]) {
    let rows: Vec<Value> = signals.chunks(2).map(|c| json!({"t": 0, "terminals": [], "signals": c})).collect();
    write(path, &rows);
}
/// (seconds after the start, label, the text's last line) of the hook-labelled moments.
fn hooked(found: &[Moment]) -> Vec<(i64, &str, &str)> {
    labelled(found)
        .into_iter()
        .zip(found.iter().filter(|m| m.label.is_some()))
        .filter(|(_, m)| m.source == "hook")
        .map(|(l, _)| l)
        .collect()
}
fn waiting() -> Vec<Value> {
    vec![user(0, json!("go")), bash(10, "a"), result(40, "a", false, "ok"), done(41, "ok")]
}

#[test]
fn a_permission_signal_labels_the_window_that_ends_on_the_pending_call() {
    let rows: Vec<Map<String, Value>> = waiting().iter().map(|v| v.as_object().unwrap().clone()).collect();
    let now = Timestamp::from_second(1_795_700_000).unwrap();
    let (found, skipped) = from_rows(&rows, "s1", "claude-code", false, now, &[permission("s1", 12)]);
    let asking: Vec<&Moment> = found.iter().filter(|m| m.label.as_deref() == Some("asking")).collect();
    assert_eq!(asking.len(), 1);
    let m = asking[0];
    assert_eq!((m.source.as_str(), m.t as i64 - 1_795_600_800), ("hook", 12));
    assert_eq!(m.text.lines().last(), Some("pending call Bash: make a"));
    assert_eq!(m.text, window::window(&rows, 1)); // before the result: the answer is not in it
    assert_eq!(m.candidates, vec!["asking".to_string()]);
    // the log's working label for the same text gives way to the hook's fact
    assert!(found.iter().all(|m| m.label.as_deref() != Some("working")));
    assert_eq!(skipped, 0);

    // after the call's result the window no longer waits: skipped
    let (found, skipped) = from_rows(&rows, "s1", "claude-code", false, now, &[permission("s1", 45)]);
    assert!(found.iter().all(|m| m.source == "log"));
    assert_eq!(skipped, 1);
    // before any row: no window
    assert_eq!(from_rows(&rows, "s1", "claude-code", false, now, &[permission("s1", -5)]).1, 1);
}

#[test]
fn a_failed_codex_model_request_is_failed_or_at_a_limit_unless_codex_retried_it() {
    let rows: Vec<Map<String, Value>> =
        [user(0, json!("go")), say(5, "trying")].iter().map(|v| v.as_object().unwrap().clone()).collect();
    let now = Timestamp::from_second(1_795_700_000).unwrap();
    for (error, state) in [
        ("The 'x' model is not supported when using Codex", "failed"),
        ("You've hit your usage limit", "at a limit"),
        ("Quota exceeded. Check your plan and billing details.", "at a limit"),
        ("unexpected status 401 Unauthorized", "at a limit"),
    ] {
        let failed = [model_request("s1", 6, "failed", Some(error))];
        let (found, _) = from_rows(&rows, "s1", "codex", false, now, &failed);
        assert_eq!(hooked(&found), vec![(6, state, "agent: trying")], "{error}");
    }
    // retried with success before the next prompt: no label, counted as skipped
    let retried = [model_request("s1", 6, "failed", Some("stream")), model_request("s1", 7, "completed", None)];
    let (found, skipped) = from_rows(&rows, "s1", "codex", false, now, &retried);
    assert!(hooked(&found).is_empty() && skipped == 1);
    // a request completing only after the next prompt does not undo the failure
    let later = [
        model_request("s1", 6, "failed", Some("stream")),
        signal("s1", 8, Hook::Prompt {}),
        model_request("s1", 9, "completed", None),
    ];
    let (found, _) = from_rows(&rows, "s1", "codex", false, now, &later);
    assert_eq!(hooked(&found), vec![(6, "failed", "agent: trying")]);
}

#[test]
fn a_stop_failed_signal_is_at_a_limit_or_failed_by_its_type() {
    let rows: Vec<Map<String, Value>> =
        [user(0, json!("go")), say(5, "trying")].iter().map(|v| v.as_object().unwrap().clone()).collect();
    let now = Timestamp::from_second(1_795_700_000).unwrap();
    for (error, state) in [
        ("rate_limit", "at a limit"),
        ("billing_error", "at a limit"),
        ("authentication_failed", "at a limit"),
        ("server_error", "failed"),
        ("unknown", "failed"),
    ] {
        let (found, _) = from_rows(&rows, "s1", "claude-code", false, now, &[stop_failed("s1", 6, error)]);
        assert_eq!(hooked(&found), vec![(6, state, "agent: trying")], "{error}");
    }
    // other events give no label here, and are not counted as skipped
    let other = [signal("s1", 6, Hook::Stop { last_message: None }), signal("s1", 6, Hook::Prompt {})];
    let (found, skipped) = from_rows(&rows, "s1", "claude-code", false, now, &other);
    assert!(hooked(&found).is_empty() && skipped == 0);
}

#[test]
fn export_matches_signals_to_logs_by_session_and_counts_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let (claude, codex_dir) = (dir.path().join("claude"), dir.path().join("codex"));
    write(&claude.join("p/c-1.jsonl"), &waiting());
    let mut rows = vec![meta(json!("cli"), "codex_cli", "/w")];
    rows[0]["payload"]["id"] = json!("x-9");
    rows.extend([codex_says(0, "user", "go"), exec(10, "b"), output(40, "b", "ok")]);
    write(&codex_dir.join("2026/11/25/rollout-2026-x-9.jsonl"), &rows);
    let w = dir.path().join("watch.jsonl");
    watch(
        &w,
        &[
            permission("c-1", 12),
            permission("x-9", 11),
            permission("c-1", 45),
            permission("gone", 12),
            stop_failed("gone", 13, "rate_limit"),
            signal("gone", 14, Hook::Prompt {}),
        ],
    );
    let out = dir.path().join("moments.jsonl");
    let logs = [(claude, "claude-code"), (codex_dir, "codex")];
    let report = export(&logs, None, std::slice::from_ref(&w), &out).unwrap();
    assert_eq!(report["hook"]["asking|claude"], json!({"real": 1, "staged": 0}));
    assert_eq!(report["hook"]["asking|codex"], json!({"real": 1, "staged": 0}));
    assert_eq!(report["signals"], json!({"read": 6, "no_pending_call": 1, "no_log": 2}));
    let codex_asking = exported(&out).into_iter().find(|m| m.kind == "codex" && m.source == "hook").unwrap();
    assert_eq!(codex_asking.text.lines().last(), Some("pending call exec_command: make b"));
    assert!(!report.to_string().contains("make"), "counts only");

    // a second run adds nothing
    assert_eq!(export(&logs, None, &[w], &out).unwrap()["added"], 0);
}

#[test]
fn export_reads_the_brains_own_signal_files_and_counts_a_signal_once() {
    let dir = tempfile::tempdir().unwrap();
    let claude = dir.path().join("claude");
    write(&claude.join("p/c-1.jsonl"), &waiting());
    // the brain's files: one signal per line, as `Signals::add` keeps them
    let state = dir.path().join("state");
    let kept = |name: &str, signals: &[Signal]| {
        let rows: Vec<Value> = signals.iter().map(|s| serde_json::to_value(s).unwrap()).collect();
        write(&state.join(name), &rows);
    };
    kept("signals.1.jsonl", &[permission("c-1", 12)]);
    kept("signals.jsonl", &[stop_failed("c-1", 50, "rate_limit")]);
    let w = dir.path().join("watch.jsonl");
    watch(&w, &[permission("c-1", 12)]); // the same signal, also recorded by a watch
    let mut files = crate::signals::files(&state);
    files.push(w);
    let out = dir.path().join("moments.jsonl");
    let report = export(&[(claude, "claude-code")], None, &files, &out).unwrap();
    assert_eq!(report["signals"]["read"], 2);
    assert_eq!(report["hook"]["asking|claude"], json!({"real": 1, "staged": 0}));
    assert_eq!(report["hook"]["at a limit|claude"], json!({"real": 1, "staged": 0}));
}

#[test]
fn a_signal_corrects_a_working_label_written_before_it_was_read() {
    let dir = tempfile::tempdir().unwrap();
    let claude = dir.path().join("claude");
    write(&claude.join("p/c-1.jsonl"), &waiting());
    let out = dir.path().join("moments.jsonl");
    let logs = [(claude, "claude-code")];
    export(&logs, None, &[], &out).unwrap();
    assert!(exported(&out).iter().any(|m| m.label.as_deref() == Some("working")));
    let w = dir.path().join("watch.jsonl");
    watch(&w, &[permission("c-1", 12)]);
    let report = export(&logs, None, &[w], &out).unwrap();
    assert_eq!((report["added"].as_u64(), report["labelled_now"].as_u64()), (Some(0), Some(1)));
    let after = exported(&out);
    assert!(after.iter().all(|m| m.label.as_deref() != Some("working")));
    assert_eq!(after.iter().filter(|m| m.source == "hook").count(), 1);
}

/// A turn whose same test fails `REPEAT_ERROR` times, 40 s apart, a prompt at 300 and one more call.
fn looping(cwd: &str) -> Vec<Value> {
    let mut rows = vec![user(0, json!("make the test pass"))];
    for k in 0..crate::ladder::counting::REPEAT_ERROR as i64 {
        let (s, id) = (10 + 40 * k, format!("t{k}"));
        rows.push(call(s, &id, "Bash", json!({"command": "cargo test parser"})));
        rows.push(result(s + 1, &id, true, "test parser ... FAILED"));
        rows.push(say(s + 20, &format!("trying again {}", "x".repeat(k as usize))));
    }
    rows.extend([user(300, json!("try another way")), bash(310, "z"), result(311, "z", false, "ok")]);
    for r in &mut rows {
        r["cwd"] = json!(cwd);
    }
    rows
}
fn staged(folder: &str) -> String {
    format!("{}/.local/share/assieme-dev/staged/{folder}", crate::rules::home())
}
/// (seconds after the start, label, candidates) of every moment.
fn states(found: &[Moment]) -> Vec<(i64, Option<&str>, Vec<&str>)> {
    found
        .iter()
        .map(|m| (m.t as i64 - 1_795_600_800, m.label.as_deref(), m.candidates.iter().map(String::as_str).collect()))
        .collect()
}

#[test]
fn a_staged_stuck_session_is_stuck_from_the_first_repeated_error_to_the_next_prompt() {
    // staged.py's Codex repositories and its reused Claude Code folders
    for folder in ["stuck-test-1", "stuck-test-claude-1"] {
        the_stuck_stretch_of(&staged(folder));
    }
}
fn the_stuck_stretch_of(cwd: &str) {
    let found = read("claude-code", &looping(cwd));
    let stuck = vec!["stuck or looping"];
    assert_eq!(
        states(&found),
        vec![
            (0, None, vec![]),
            (10, Some("working"), vec!["working"]), // before the first result: not yet known to fail
            // the stretch: from the first failing result, every moment stuck, none working
            (50, Some("stuck or looping"), stuck.clone()),
            (70, Some("stuck or looping"), stuck.clone()), // a sampled moment too
            (90, Some("stuck or looping"), stuck.clone()),
            (300, None, vec![]), // the prompt ends it
            (310, Some("working"), vec!["working"]),
        ]
    );
    assert!(found.iter().all(|m| m.staged && m.source == "log"));
}

#[test]
fn a_loop_that_changes_its_command_each_try_is_a_stuck_stretch_too() {
    // real loops vary the input, which `repeat_error` never counts; the failure rate climbing does
    let mut rows = vec![user(0, json!("make the test pass"))];
    for k in 0..10i64 {
        let (s, id) = (10 + 40 * k, format!("t{k}"));
        rows.push(call(
            s,
            &id,
            "Bash",
            json!({"command": format!("cargo test parser -- --nocapture{}", " -q".repeat(k as usize))}),
        ));
        rows.push(result(s + 1, &id, true, "test parser ... FAILED"));
    }
    for r in &mut rows {
        r["cwd"] = json!(staged("stuck-test-claude-1"));
    }
    let found = read("claude-code", &rows);
    assert!(found.iter().any(|m| m.label.as_deref() == Some("stuck or looping")));
}

#[test]
fn the_same_loop_in_a_real_or_other_staged_session_gives_candidates_not_stuck() {
    for cwd in ["/Users/me/project".to_string(), staged("ask-approval-1")] {
        let found = read("claude-code", &looping(&cwd));
        assert!(found.iter().all(|m| m.label.as_deref() != Some("stuck or looping")), "{cwd}");
        let in_stretch: Vec<_> = states(&found).into_iter().filter(|m| (11..300).contains(&m.0)).collect();
        assert_eq!(
            in_stretch,
            vec![
                (50, None, vec!["working", "stuck or looping"]),
                (70, None, vec![]), // a moment with no label stays without one
                (90, None, vec!["working", "stuck or looping"]),
            ]
        );
    }
}

#[test]
fn a_stretch_keeps_asking_and_failed_and_the_counts_show_it() {
    let mut rows = looping(&staged("stuck-tool-2"));
    rows.insert(9, call(95, "q", "AskUserQuestion", json!({"questions": [{"question": "Skip it?"}]})));
    let found = read("claude-code", &rows);
    assert!(states(&found).contains(&(95, Some("asking"), vec!["asking"])));

    let dir = tempfile::tempdir().unwrap();
    let claude = dir.path().join("claude");
    write(&claude.join("p/stuck.jsonl"), &looping(&staged("stuck-test-3")));
    let mut real = looping("/Users/me/project");
    real[0]["message"]["content"] = json!("the same loop in a real project"); // its own texts, its own ids
    write(&claude.join("p/real.jsonl"), &real);
    let out = dir.path().join("moments.jsonl");
    let report = export(&[(claude, "claude-code")], None, &[], &out).unwrap();
    assert_eq!(report["moments"]["stuck or looping|claude"], json!({"real": 0, "staged": 3}));
    assert_eq!(report["moments"]["candidates|claude"], json!({"real": 2, "staged": 0}));
}

#[test]
fn a_working_label_exported_before_the_loop_was_seen_moves_out_of_working() {
    let dir = tempfile::tempdir().unwrap();
    let (log, out) = (dir.path().join("claude/p/real.jsonl"), dir.path().join("moments.jsonl"));
    let rows = looping("/Users/me/project");
    write(&log, &rows[..6]); // two failures: no alarm yet
    let logs = [(dir.path().join("claude"), "claude-code")];
    assert_eq!(export(&logs, None, &[], &out).unwrap()["moments"]["working|claude"]["real"], 2);
    write(&log, &rows);
    let report = export(&logs, None, &[], &out).unwrap();
    assert_eq!(report["moments"]["working|claude"]["real"], 2); // 10 and 310
    assert_eq!(report["moments"]["candidates|claude"]["real"], 2);
}

/// `looping`'s three failures in a real project (the alarm fires on the third, at 91), with `more` rows in time
/// order.
fn real_loop(more: Vec<Value>) -> Vec<Moment> {
    let mut rows = looping("/Users/me/project")[..10].to_vec();
    rows.extend(more);
    rows.sort_by_key(|r| r["timestamp"].as_str().unwrap_or_default().to_string());
    for r in &mut rows {
        r["cwd"] = json!("/Users/me/project");
    }
    read("claude-code", &rows)
}
fn edit(s: i64, id: &str, file: &str) -> Vec<Value> {
    vec![
        call(s, id, "Edit", json!({"file_path": file, "old_string": "a", "new_string": "b"})),
        result(s + 1, id, false, "ok"),
    ]
}
/// The states of the moments in the stretch, from the first failure (11) to `to`.
fn stretch(found: &[Moment], to: i64) -> Vec<(i64, Option<&str>, Vec<&str>)> {
    states(found).into_iter().filter(|m| (11..to).contains(&m.0)).collect()
}
#[test]
fn about_gives_the_cwd_of_each_row() {
    let rows = [json!({"cwd": "/a", "type": "user"}), json!({"type": "user"}), json!({"cwd": "/b"})];
    let rows: Vec<_> = rows.iter().filter_map(|r| r.as_object().cloned()).collect();
    let a = about(&rows, "claude-code");
    assert_eq!(a.cwd, vec![Some("/a".into()), Some("/a".into()), Some("/b".into())]);
}
const BOTH: [&str; 2] = ["working", "stuck or looping"];

#[test]
fn a_real_loop_followed_by_an_edit_of_a_new_file_is_a_false_alarm() {
    let found =
        real_loop([edit(150, "e", "/Users/me/project/src/other.rs"), vec![user(400, json!("thanks"))]].concat());
    assert_eq!(
        stretch(&found, 400),
        vec![
            (50, Some("working"), vec!["working"]),
            (70, Some("working"), vec!["working"]),
            (90, Some("working"), vec!["working"]),
            (150, Some("working"), vec!["working"]),
            (151, None, vec![])
        ]
    );
}

#[test]
fn a_false_alarm_labels_its_unlabelled_moments_working_up_to_the_progress() {
    let found = real_loop([edit(150, "e", "/Users/me/project/src/other.rs"), vec![user(400, json!("x"))]].concat());
    let ends = |m: &&Moment| m.text.lines().last().is_some_and(|l| l.starts_with("result") || l.starts_with("agent:"));
    let tail: Vec<_> = found.iter().filter(ends).filter(|m| m.t < 1_795_600_800.0 + 150.0).collect();
    assert!(!tail.is_empty());
    assert!(tail.iter().all(|m| m.label.as_deref() == Some("working") && m.candidates == ["working"]), "{tail:?}");
}

#[test]
fn a_false_alarm_leaves_refused_and_unanswered_calls_unlabelled() {
    let mut more = vec![];
    more.push(call(200, "r1", "Bash", json!({"command": "make refused"})));
    more.push(result(201, "r1", true, REFUSAL));
    more.push(call(270, "u1", "Bash", json!({"command": "make unanswered"})));
    more.extend(edit(400, "e", "/Users/me/project/src/other.rs"));
    more.push(user(500, json!("thanks")));
    let found = real_loop(more);
    let undecided: Vec<_> = found
        .iter()
        .filter(|m| {
            let last = m.text.lines().last().unwrap_or_default();
            last.contains("make refused") || last.contains("make unanswered") || last.contains("doesn't want")
        })
        .collect();
    assert!(!undecided.is_empty());
    assert!(
        undecided.iter().all(|m| m.label.is_none()),
        "{:?}",
        undecided.iter().map(|m| (&m.label, m.t)).collect::<Vec<_>>()
    );
}

#[test]
fn a_second_loop_after_progress_gets_no_working_label_from_the_first() {
    let mut more = edit(150, "e", "/Users/me/project/src/other.rs");
    for k in 0..4i64 {
        let (s, id) = (200 + 40 * k, format!("u{k}"));
        more.push(call(s, &id, "Bash", json!({"command": "cargo test again"})));
        more.push(result(s + 1, &id, true, "again ... FAILED"));
        more.push(say(s + 20, &format!("once more {}", "y".repeat(k as usize))));
    }
    more.push(user(500, json!("thanks")));
    let found = real_loop(more);
    let later: Vec<_> = states(&found).into_iter().filter(|m| (221..500).contains(&m.0)).collect();
    assert!(later.contains(&(281, None, vec![])), "{later:?}");
}

#[test]
fn a_false_alarm_keeps_facts() {
    let found = real_loop([edit(150, "e", "/Users/me/project/src/other.rs"), vec![user(400, json!("x"))]].concat());
    // the log's working labels are untouched and nothing already labelled is overwritten
    assert!(found.iter().filter(|m| m.label.is_some()).all(|m| m.candidates.len() == 1));
}

#[test]
fn editing_the_same_file_again_is_no_progress() {
    // edit, fail, edit, fail: the failure rate climbs, and each edit is of the file the loop keeps editing
    let looped = |last: &str| {
        let file = "/Users/me/project/src/parser.rs";
        let mut rows = vec![user(0, json!("make the test pass"))];
        for k in 0..20i64 {
            let s = 10 + 20 * k;
            rows.extend(edit(s, &format!("e{k}"), file));
            rows.push(call(s + 5, &format!("t{k}"), "Bash", json!({"command": format!("cargo test p{k}")})));
            rows.push(result(s + 6, &format!("t{k}"), true, "test parser ... FAILED"));
        }
        rows.extend(edit(420, "last", last));
        rows.push(say(1500, "still trying"));
        for r in &mut rows {
            r["cwd"] = json!("/Users/me/project");
        }
        read("claude-code", &rows)
    };
    let stuck = |found: &[Moment]| found.iter().any(|m| m.label.as_deref() == Some("stuck or looping"));
    assert!(stuck(&looped("/Users/me/project/src/parser.rs")));
    assert!(!stuck(&looped("/Users/me/project/src/lexer.rs")));
}

#[test]
fn a_passing_test_of_an_edited_file_is_a_false_alarm() {
    let mut more = edit(5, "e", "/Users/me/project/src/parser.rs"); // before the stretch
    more.extend([
        call(150, "p", "Bash", json!({"command": "cargo test parser"})),
        result(151, "p", false, "test src/parser.rs ... ok"),
        user(300, json!("good")),
    ]);
    let found = real_loop(more);
    assert!(stretch(&found, 300).iter().all(|m| m.1 != Some("stuck or looping") && m.2 != BOTH));
    assert_eq!(stretch(&found, 300)[0], (50, Some("working"), vec!["working"]));
}

#[test]
fn an_interruption_in_a_real_loop_makes_it_stuck_up_to_the_interruption() {
    let found = real_loop(vec![user(120, json!("[Request interrupted by user]")), user(130, json!("stop"))]);
    let stuck = vec!["stuck or looping"];
    assert_eq!(
        stretch(&found, 1000),
        vec![
            (50, Some("stuck or looping"), stuck.clone()),
            (70, Some("stuck or looping"), stuck.clone()),
            (90, Some("stuck or looping"), stuck),
            (130, None, vec![])
        ] // after it: the next turn
    );
    assert!(found.iter().all(|m| m.source == "log" && !m.staged));
}

/// `real_loop` with a call whose result is `out` (none for `None`), then `marker` 120 s after the alarm (91), and a
/// new prompt after it.
fn stopped_loop(out: Option<&str>, marker: &str) -> Vec<Moment> {
    let mut more = vec![bash(200, "r")];
    more.extend(out.map(|o| result(210, "r", true, o)));
    more.extend([user(211, json!(marker)), user(220, json!("do it another way"))]);
    real_loop(more)
}
fn any_stuck(found: &[Moment]) -> bool {
    found.iter().any(|m| m.label.as_deref() == Some(STUCK))
}
const AT_TOOL: &str = "[Request interrupted by user for tool use]";

#[test]
fn a_declined_permission_prompt_does_not_settle_stuck() {
    let found = stopped_loop(Some(REFUSAL), AT_TOOL);
    assert!(!any_stuck(&found), "{:?}", states(&found));
}

#[test]
fn esc_on_a_running_call_settles_stuck_as_an_interruption() {
    // the result carries the interruption message, or the log has none
    for out in [Some(AT_TOOL), None] {
        let found = stopped_loop(out, AT_TOOL);
        assert!(any_stuck(&found), "{out:?}: {:?}", states(&found));
    }
}

#[test]
fn a_plain_interruption_still_settles_stuck() {
    let found = stopped_loop(Some(REFUSAL), "[Request interrupted by user]");
    assert!(any_stuck(&found), "{:?}", states(&found));
}

/// A Codex loop of the same failing command (the alarm fires on the third, at 91), then `more`, `turn_aborted` at
/// 211 and a new prompt.
fn codex_aborted(more: Vec<Value>) -> Vec<Moment> {
    let mut rows = vec![meta(json!("cli"), "codex_cli", "/Users/me/project"), codex_says(0, "user", "fix it")];
    for k in 0..crate::ladder::counting::REPEAT_ERROR as i64 {
        let (s, id) = (10 + 40 * k, format!("t{k}"));
        let arguments = json!({"cmd": "cargo test parser"}).to_string();
        rows.push(codex(
            s,
            json!({"type": "function_call", "name": "exec_command", "call_id": id, "arguments": arguments}),
        ));
        rows.push(output(s + 1, &id, "Process exited with code 1\ntest parser ... FAILED"));
        rows.push(codex_says(s + 20, "assistant", &format!("trying again {}", "x".repeat(k as usize))));
    }
    rows.extend(more);
    rows.extend([codex(211, json!({"type": "turn_aborted"})), codex_says(220, "user", "do it another way")]);
    read("codex", &rows)
}

#[test]
fn codex_turn_aborted_after_a_rejection_does_not_settle_stuck() {
    let found = codex_aborted(vec![exec(200, "r"), output(210, "r", "exec command rejected by user")]);
    assert!(!any_stuck(&found), "{:?}", states(&found));
}

#[test]
fn codex_turn_aborted_still_settles_stuck() {
    let found = codex_aborted(vec![]);
    assert!(any_stuck(&found), "{:?}", states(&found));
}

#[test]
fn ten_quiet_minutes_after_the_alarm_make_a_real_loop_stuck() {
    // ended by a new prompt, or by the log's end
    for end in [user(700, json!("try another way")), say(700, "still trying")] {
        let found = real_loop(vec![end]);
        assert!(stretch(&found, 700).iter().all(|m| m.1 == Some("stuck or looping")), "{:?}", states(&found));
    }
    // under 10 minutes: unscored, the working moments keep both candidates
    for end in [user(600, json!("try another way")), say(600, "still trying")] {
        let found = real_loop(vec![end]);
        assert_eq!(stretch(&found, 600)[0], (50, None, BOTH.to_vec()));
        assert!(found.iter().all(|m| m.label.as_deref() != Some("stuck or looping")));
    }
}

#[test]
fn a_stuck_label_stops_10_minutes_after_the_alarm_and_the_rest_stays_unscored() {
    // the alarm fires at 91: no progress is seen up to 691, so later work is not known to be stuck (owner, 5 December
    // 2026)
    let more = [bash(650, "a"), result(651, "a", false, "ok"), bash(800, "b"), result(801, "b", false, "ok")];
    let found = real_loop([more.to_vec(), vec![user(1000, json!("try another way"))]].concat());
    let stuck = vec!["stuck or looping"];
    assert_eq!(stretch(&found, 1000)[0], (50, Some("stuck or looping"), stuck.clone()));
    assert!(stretch(&found, 1000).contains(&(650, Some("stuck or looping"), stuck)), "{:?}", states(&found));
    assert!(stretch(&found, 1000).contains(&(800, None, BOTH.to_vec())), "{:?}", states(&found));
}

#[test]
fn a_long_interrupted_loop_is_stuck_10_minutes_after_the_alarm_and_10_before_the_interruption() {
    // the alarm fires at 91 and the person interrupts at 2000: between 691 and 1400 nobody knows (owner, 5 December
    // 2026)
    let more = [650, 800, 1500].map(|s| [bash(s, &format!("b{s}")), result(s + 1, &format!("b{s}"), false, "ok")]);
    let end = vec![user(2000, json!("[Request interrupted by user]")), user(2010, json!("stop"))];
    let found = real_loop([more.concat(), end].concat());
    let stuck = vec!["stuck or looping"];
    let states = stretch(&found, 2000);
    assert_eq!(states[0], (50, Some("stuck or looping"), stuck.clone()));
    assert!(states.contains(&(650, Some("stuck or looping"), stuck.clone())), "{states:?}");
    assert!(states.contains(&(800, None, BOTH.to_vec())), "{states:?}");
    assert!(states.contains(&(1500, Some("stuck or looping"), stuck)), "{states:?}");
}

#[test]
fn a_loop_whose_turn_ends_within_10_minutes_stays_unscored_however_late_the_next_prompt() {
    // the quiet after the turn's end is the person's time, not the agent's
    let found = real_loop(vec![done(200, "could not fix it"), user(900, json!("try another way"))]);
    assert_eq!(stretch(&found, 200)[0], (50, None, BOTH.to_vec()));
    assert!(found.iter().all(|m| m.label.as_deref() != Some("stuck or looping")));
}

#[test]
fn polling_is_never_stuck_by_the_10_minute_rule_only_by_an_interruption() {
    // the same command with the same successful result, minutes apart: the agent waits (owner, 5 December 2026)
    let polled = |end: Value| {
        let mut rows = vec![user(0, json!("wait for the build"))];
        for k in 0..5i64 {
            let (s, id) = (10 + 160 * k, format!("p{k}"));
            rows.push(call(s, &id, "Bash", json!({"command": "gh run view"})));
            rows.push(result(s + 1, &id, false, "in progress"));
        }
        rows.push(end);
        for r in &mut rows {
            r["cwd"] = json!("/Users/me/project");
        }
        read("claude-code", &rows)
    };
    let found = polled(user(2000, json!("anything new?")));
    assert!(found.iter().any(|m| m.candidates == BOTH), "{:?}", states(&found));
    assert!(found.iter().all(|m| m.label.as_deref() != Some("stuck or looping")));
    let found = polled(user(900, json!("[Request interrupted by user]")));
    assert!(found.iter().any(|m| m.label.as_deref() == Some("stuck or looping")), "{:?}", states(&found));
}

#[test]
fn codex_calls_of_a_tool_with_no_command_differ_by_their_input() {
    // Codex's `js` tool takes `code`, not `cmd`: eight different scripts are no repeat
    let mut rows = vec![meta(json!("cli"), "codex_cli", "/Users/me/project"), codex_says(0, "user", "read the pages")];
    for k in 0..8i64 {
        let (s, id) = (10 + 30 * k, format!("j{k}"));
        let arguments = json!({"title": "page", "code": format!("read({k})")}).to_string();
        rows.push(codex(s, json!({"type": "function_call", "name": "js", "call_id": id, "arguments": arguments})));
        rows.push(codex(s + 1, json!({"type": "function_call_output", "call_id": id, "output": "ok"})));
    }
    rows.push(codex(900, json!({"type": "task_complete"})));
    let found = read("codex", &rows);
    assert!(found.iter().all(|m| !m.candidates.iter().any(|c| c == STUCK)), "{:?}", states(&found));
}

#[test]
fn an_unscored_moment_exported_earlier_is_settled_when_the_log_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let (log, out) = (dir.path().join("claude/p/real.jsonl"), dir.path().join("moments.jsonl"));
    let mut rows = looping("/Users/me/project")[..10].to_vec();
    write(&log, &rows);
    let logs = [(dir.path().join("claude"), "claude-code")];
    assert_eq!(export(&logs, None, &[], &out).unwrap()["moments"]["candidates|claude"]["real"], 2);
    rows.push(say(700, "still trying"));
    write(&log, &rows);
    let report = export(&logs, None, &[], &out).unwrap();
    assert_eq!(report["moments"].get("candidates|claude"), None);
    // up to 10 minutes after the alarm (91); the message at 700 comes after it
    assert_eq!(report["moments"]["stuck or looping|claude"]["real"], 3);
}

#[test]
fn export_keeps_lines_it_cannot_read_and_can_skip_old_logs() {
    let dir = tempfile::tempdir().unwrap();
    let claude = dir.path().join("claude");
    write(&claude.join("p/old.jsonl"), &[user(0, json!("old")), done(1, "old done")]);
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(10 * 86400);
    std::fs::File::options().write(true).open(claude.join("p/old.jsonl")).unwrap().set_modified(old).unwrap();
    write(&claude.join("p/new.jsonl"), &[user(0, json!("new")), done(1, "new done")]);
    let out = dir.path().join("moments.jsonl");
    std::fs::write(&out, "half a li").unwrap();
    let report = export(&[(claude, "claude-code")], Some(5.0), &[], &out).unwrap();
    assert_eq!(report["logs"], 1);
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.starts_with("half a li\n"));
    assert!(exported(&out).iter().all(|m| m.session.starts_with("new@")));
}
