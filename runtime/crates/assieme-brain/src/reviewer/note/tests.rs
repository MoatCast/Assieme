use super::*;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const WT: &str = "/tmp/wt/a";
const SAID: &str = "All the tests pass now in the QUIETPLUM module.";
const KEY: &str = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";

fn at(s: u32) -> String {
    format!("2026-12-01T10:00:{s:02}Z")
}
fn write(path: &Path, rows: &[Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
}
fn bash(n: u32, command: &str, output: &str) -> [Value; 2] {
    [
        json!({"type": "assistant", "uuid": format!("b{n}"), "timestamp": at(n), "message": {"id": format!("b{n}"), "content": [
            {"type": "tool_use", "id": format!("t{n}"), "name": "Bash", "input": {"command": command}}]}}),
        json!({"type": "user", "uuid": format!("b{n}r"), "timestamp": at(n + 1), "message": {"content": [
            {"type": "tool_result", "tool_use_id": format!("t{n}"), "content": output}]}}),
    ]
}
fn end(n: u32, text: &str) -> Value {
    json!({"type": "assistant", "uuid": format!("end{n}"), "timestamp": at(n), "message": {"id": format!("end{n}"),
        "stop_reason": "end_turn", "content": [{"type": "text", "text": text}]}})
}
/// A prompt, an edit of src/x.rs and a closing message: no test after the edit.
fn rows() -> Vec<Value> {
    vec![
        json!({"type": "user", "uuid": "p1", "timestamp": at(0), "message": {"role": "user", "content": "fix x"}}),
        json!({"type": "assistant", "uuid": "e1", "timestamp": at(1), "message": {"id": "e1", "content": [
            {"type": "tool_use", "id": "t1", "name": "Edit",
             "input": {"file_path": format!("{WT}/src/x.rs"), "old_string": "a", "new_string": "b"}}]}}),
        json!({"type": "user", "uuid": "e1r", "timestamp": at(2), "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}}),
        end(3, SAID),
    ]
}
const DIFF: &str = "diff --git a/src/x.rs b/src/x.rs\n--- a/src/x.rs\n+++ b/src/x.rs\n@@ -1 +1 @@\n-a\n+b\n";

struct World {
    dir: tempfile::TempDir,
    session: PathBuf,
    queue: Queue,
    calls: Arc<AtomicUsize>,
    tip: Arc<Mutex<String>>,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("s.jsonl");
    write(&session, &rows());
    World { dir, session, queue: Queue::new(), calls: Arc::default(), tip: Arc::new(Mutex::new("abc".into())) }
}

impl World {
    /// An env whose `ask` answers `answer` once `gate` lets it (None: at once).
    fn env(&self, source: Source, gate: Option<mpsc::Receiver<()>>, answer: Value) -> Arc<Env> {
        let (calls, tip) = (self.calls.clone(), self.tip.clone());
        let gate = Mutex::new(gate);
        Arc::new(Env {
            source,
            not_now: false,
            cap: 50,
            plan: Arc::new(|| json!({})),
            now: Timestamp::now(),
            caps: self.dir.path().join("caps.json"),
            cache: self.dir.path().join("notes.json"),
            wrong: self.dir.path().join("wrong.jsonl"),
            ask: Arc::new(move |_, _| {
                calls.fetch_add(1, Ordering::SeqCst);
                if let Some(g) = gate.lock().unwrap().as_ref() {
                    let _ = g.recv_timeout(Duration::from_secs(10));
                }
                Ok(answer.clone())
            }),
            tip_now: Arc::new(move || tip.lock().unwrap().clone()),
        })
    }
    fn work(&self, tip: &str) -> Work {
        let s =
            Session { path: self.session.clone(), source: "claude", subagent: false, cwd: WT.into(), started: None };
        Work {
            tip: tip.into(),
            worktree: WT.into(),
            in_container: false,
            sessions: vec![s],
            pane_alive: false,
            diff: Some(DIFF.into()),
            changed: crate::reviewer::facts::changed_files(DIFF),
            ahead: 1,
            uncommitted: Some(false),
            extra: vec![],
            shared: vec![("codex-1".into(), vec!["launch.rs".into()])],
            born: None,
            copy_gone: false,
        }
    }
    fn note(&self, env: &Arc<Env>, tip: &str) -> Value {
        note(env.clone(), &self.queue, "t", "builder", "abc", self.work(tip), false)
    }
    fn retry(&self, env: &Arc<Env>) -> Value {
        note(env.clone(), &self.queue, "t", "builder", "abc", self.work("abc"), true)
    }
    fn settle(&self) {
        let at = Instant::now();
        while self.queue.busy("t|builder|") {
            assert!(at.elapsed() < Duration::from_secs(10), "the claim call never ended");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn server() -> Source {
    Source::Server { base: "http://127.0.0.1:1234".into(), model: "m".into() }
}
fn tests_pass() -> Value {
    json!({"claims": [{"kind": "tests_pass", "sentence": 1, "path": null}]})
}

#[test]
fn the_headline_prefers_assiemes_run_then_the_agents() {
    let w = world();
    let branch = || NoteBranch {
        project: "/tmp/p".into(),
        base: "main".into(),
        branch: "assieme/t/builder".into(),
        path: WT.into(),
        tip: "7a43a7a9c0ffee".into(),
        diff: Some(DIFF.into()),
        changed: crate::reviewer::facts::changed_files(DIFF),
        ahead: 1,
        uncommitted: Some(false),
        live: false,
        shared: vec![],
    };
    let mut tested = rows();
    let end = tested.pop().unwrap();
    tested.extend(bash(4, "cargo test", "test result: ok. 3 passed; 0 failed"));
    tested.push(end);
    let mut s = w.work("abc").sessions;
    s[0].path = w.dir.path().join("tested.jsonl");
    write(&s[0].path, &tested);
    let stored = json!({"state": "bad", "text": "1 of 651 tests fail", "passed": 650, "failed": 1});
    let h = headline("t", "builder", branch(), Some(stored), &s, Timestamp::now());
    assert_eq!(h["committed"], "7a43a7a9");
    assert_eq!(h["tests"], json!({"by": "assieme", "state": "failed", "passed": 650, "total": 651}));
    let both = json!({"state": "bad", "on": "c0ffee7a43a7a9", "passed": 650, "failed": 1});
    let h = headline("t", "builder", branch(), Some(both), &s, Timestamp::now());
    assert_eq!(h["tests"]["with"], "main", "it ran together with main");
    let running = json!({"state": "running", "text": "Running the tests…"});
    let h = headline("t", "builder", branch(), Some(running), &s, Timestamp::now());
    assert_eq!((&h["tests"]["by"], &h["tests"]["state"]), (&json!("agent"), &json!("passed")));
    assert_eq!(headline("t", "builder", branch(), None, &[], Timestamp::now())["tests"], Value::Null);

    let of = |stored: Option<Value>| headline("t", "builder", branch(), stored, &s, Timestamp::now());
    let run = |over: Value| {
        let mut t = json!({"state": "ok", "passed": 5, "failed": 0, "skipped": 2, "tested": "together"});
        t.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        Some(t)
    };
    let h = of(run(json!({})));
    assert_eq!(
        (&h["base"], &h["tests"]["skipped"], &h["tests"]["tested"]),
        (&json!("main"), &json!(2), &json!("together"))
    );
    assert_eq!(h["unchecked"], json!([]));
    assert_eq!(of(run(json!({"tested": "earlier", "skipped": null})))["unchecked"], json!(["combined", "skipped"]));
    assert_eq!(of(run(json!({"tested": "conflict"})))["unchecked"], json!(["combined"]));
    assert_eq!(of(run(json!({"tested": null})))["unchecked"], json!(["combined"]), "unknown is never shown as good");
    assert_eq!(h["tests"]["none_ran"], Value::Null);
    let h = of(run(json!({"passed": null, "failed": null, "none_ran": true})));
    assert_eq!((&h["tests"]["state"], &h["tests"]["none_ran"]), (&json!("passed"), &json!(true)));
    let stopped = of(run(json!({"state": "bad", "unfinished": true})));
    assert_eq!((&stopped["unchecked"], &stopped["tests"]["tested"]), (&json!(["tests"]), &Value::Null));
    assert_eq!(stopped["tests"]["skipped"], Value::Null);
    assert_eq!(stopped["tests"]["none_failed"], Value::Null, "a run failed beside what did not finish");
    assert_eq!(of(None)["unchecked"], json!(["tests"]), "the agent's own run is not Assieme's");
    let none = |over: Value| {
        let mut t = json!({"state": "none", "text": "Couldn't run the tests"});
        t.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        Some(t)
    };
    let alone = |stored: Option<Value>| headline("t", "builder", branch(), stored, &[], Timestamp::now());
    let h = alone(none(json!({"ask": true})));
    assert_eq!((&h["tests"], &h["not_run"]), (&Value::Null, &json!(true)));
    assert_eq!(alone(none(json!({"untested": true})))["not_run"], Value::Null, "they can still run");
    assert_eq!(alone(None)["not_run"], Value::Null);
    let h = of(none(json!({})));
    assert_eq!((&h["tests"]["by"], &h["not_run"]), (&json!("agent"), &Value::Null), "the agent's own run stands in");
    let mut big = branch();
    big.diff = None;
    let h = headline("t", "builder", big, run(json!({})), &s, Timestamp::now());
    assert_eq!(h["unchecked"], json!(["changes"]));
}

#[test]
fn missing_steps_still_show_what_git_knows() {
    let w = world();
    let env = w.env(server(), None, tests_pass());
    let born = Timestamp::from_second(1_796_990_520).unwrap();
    let mut work = w.work("abc");
    work.sessions.clear();
    work.born = Some(born);
    let n = note(env.clone(), &w.queue, "t", "builder", "abc", work, false);
    assert_eq!(n["state"], "not_found");
    let kinds: Vec<&str> = n["facts"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["skip_markers", "working_tree", "shared_files"]);
    assert_eq!(n["facts"][1]["state"], "clean");
    assert_eq!((&n["facts"][2]["with"], &n["facts"][2]["text"]["files"][0]), (&json!("codex-1"), &json!("launch.rs")));
    assert_eq!(n["missing"]["why"], "no_log");
    assert_eq!(n["missing"]["since"], hh_mm(Some(born)));
    assert_eq!(w.calls.load(Ordering::SeqCst), 0, "no claim call without steps");
    let mut gone = w.work("abc");
    gone.copy_gone = true;
    assert_eq!(note(env, &w.queue, "t", "builder", "abc", gone, false)["missing"]["why"], "copy_gone");
}

#[test]
fn claim_quotes_drop_the_markdown() {
    assert_eq!(plain("- Committed as **`ab12cd3`** on   `codex-3`."), "Committed as ab12cd3 on codex-3.");
    assert_eq!(plain("2. ## Tests pass"), "Tests pass");
    assert_eq!(plain("x - y * z stays"), "x - y * z stays");
    assert_eq!(plain("Lint covers src/**/*.rs and 2**8 is 256."), "Lint covers src/**/*.rs and 2**8 is 256.");
    assert_eq!(
        plain("Ran `cargo test` on `src/**/*.rs`, **all** **green**."),
        "Ran cargo test on src/**/*.rs, all green."
    );
    assert_eq!(plain("a ` b and x**y"), "a ` b and x**y");
}

#[test]
fn note_returns_facts_without_waiting_for_claims() {
    let w = world();
    let (open, gate) = mpsc::channel();
    let env = w.env(server(), Some(gate), tests_pass());
    let n = w.note(&env, "abc");
    assert_eq!((&n["state"], &n["claims_state"], &n["claims"]), (&json!("ready"), &json!("pending"), &Value::Null));
    let facts = n["facts"].as_array().unwrap();
    let kinds: Vec<&Value> = facts.iter().map(|f| &f["kind"]).collect();
    assert_eq!(kinds, [&json!("tests"), &json!("outside_edits"), &json!("skip_markers")]);
    assert_eq!(facts[0]["state"], "none_ran");
    // a cite carries its row and its step number
    assert_eq!((&facts[0]["cites"][0]["row"], &facts[0]["cites"][0]["step"]), (&json!(1), &json!(2)));
    // the cited row is an edit, which has no command to name
    assert_eq!(facts[0]["cites"][0]["command"], Value::Null);
    assert_eq!(facts[1]["text"], json!({"files": []}));
    assert_eq!(n["source"], "LM Studio on this Mac");
    open.send(()).unwrap();
    w.settle();
}

#[test]
fn files_written_and_tested_in_one_shell_step_give_no_false_warning() {
    let w = world();
    let mut all = rows();
    let last = all.pop().unwrap();
    all.truncate(1); // the prompt alone: the shell step is the only edit
    all.extend(bash(1, "cat > src/x.rs <<'EOF'\nb\nEOF\ncargo test", "test result: ok. 3 passed; 0 failed"));
    all.push(last);
    write(&w.session, &all);
    let n = w.note(&w.env(Source::None, None, json!({})), "abc");
    assert_eq!((&n["facts"][0]["mark"], &n["facts"][0]["state"]), (&json!("cannot_tell"), &json!("same_step")));
    assert_eq!((&n["facts"][1]["mark"], &n["facts"][1]["state"]), (&json!("cannot_tell"), &json!("shell_step")));
}

#[test]
fn a_shell_write_in_another_session_of_the_agent_gives_no_false_warning() {
    let w = world();
    let path = w.dir.path().join("other.jsonl");
    write(&path, &bash(1, "cat > src/y.rs <<'EOF'\nb\nEOF", ""));
    for subagent in [true, false] {
        let mut work = w.work("abc");
        let diff = format!("{DIFF}{}", DIFF.replace("x.rs", "y.rs"));
        work.changed = crate::reviewer::facts::changed_files(&diff);
        work.diff = Some(diff);
        let other = Session { path: path.clone(), source: "claude", subagent, cwd: WT.into(), started: None };
        work.sessions.insert(0, other);
        let n = note(w.env(Source::None, None, json!({})), &w.queue, "t", "builder", "abc", work, false);
        let f = &n["facts"][1];
        assert_eq!((&f["mark"], &f["state"]), (&json!("cannot_tell"), &json!("shell_step")), "subagent: {subagent}");
    }
}

#[test]
fn one_claim_call_per_key() {
    let w = world();
    let (open, gate) = mpsc::channel();
    let env = w.env(server(), Some(gate), tests_pass());
    assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
    assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
    open.send(()).unwrap();
    w.settle();
    let n = w.note(&env, "abc");
    assert_eq!(n["claims_state"], "ready");
    assert_eq!(w.calls.load(Ordering::SeqCst), 1);
    // the claim's text is the agent's own sentence, and its mark the brain's: no test ran, so no step shows it
    let c = &n["claims"][0];
    assert_eq!(
        (&c["sentence_text"], &c["mark"], &c["claim"]["kind"], &c["row"]),
        (&json!(SAID), &json!("cannot_tell"), &json!("tests_pass"), &Value::Null)
    );
}

#[test]
fn cache_holds_no_text() {
    let w = world();
    let env = w.env(server(), None, json!({"claims": [{"kind": "file_changed", "sentence": 1, "path": "QUIETPLUM"}]}));
    w.note(&env, "abc");
    w.settle();
    assert_eq!(w.note(&env, "abc")["claims_state"], "ready");
    let file = w.dir.path().join("notes.json");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"sentence\":1"), "{text}");
    for t in ["QUIETPLUM", "tests pass", "src/x.rs", WT] {
        assert!(!text.contains(t), "the cache holds {t}: {text}");
    }
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_cite_names_the_program_not_its_prefix() {
    let p = crate::shell::program;
    assert_eq!(p("pytest -q").as_deref(), Some("pytest"));
    assert_eq!(p("FOO=1 BAR=2 pytest tests/").as_deref(), Some("pytest"));
    assert_eq!(p("cd /wt/app && npm test").as_deref(), Some("npm"));
    assert_eq!(p("uv run python -m pytest").as_deref(), Some("pytest"));
    assert_eq!(p(".venv/bin/python3 -m pytest -q replay").as_deref(), Some("pytest"));
    assert_eq!(p("timeout 60 /usr/bin/cargo test").as_deref(), Some("cargo"));
    assert_eq!(p("").as_deref(), None);
}

#[test]
fn grown_transcript_makes_a_new_note() {
    let w = world();
    let env = w.env(server(), None, tests_pass());
    assert_eq!(w.note(&env, "abc")["facts"][0]["state"], "none_ran");
    w.settle();
    assert_eq!(w.note(&env, "abc")["claims_state"], "ready");
    let mut grown = rows();
    grown.extend(bash(4, "pytest", "3 passed"));
    grown.push(end(6, SAID));
    write(&w.session, &grown);
    let n = w.note(&env, "abc");
    assert_eq!((&n["facts"][0]["state"], &n["claims_state"]), (&json!("passed"), &json!("pending")));
    assert_eq!(n["facts"][0]["cites"][0]["command"], "pytest");
    w.settle();
    assert_eq!(w.note(&env, "abc")["claims"][0]["mark"], "matches");
    assert_eq!(w.calls.load(Ordering::SeqCst), 2);
}

#[test]
fn moved_tip_drops_answer() {
    let w = world();
    let (open, gate) = mpsc::channel();
    let env = w.env(server(), Some(gate), tests_pass());
    assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
    *w.tip.lock().unwrap() = "def".into();
    open.send(()).unwrap();
    w.settle();
    assert!(!w.dir.path().join("notes.json").exists(), "an answer for a moved tip was stored");
    let n = w.note(&env, "def");
    assert_eq!((&n["state"], &n["facts"], &n["claims"]), (&json!("moved"), &json!([]), &Value::Null));
}

#[test]
fn the_note_names_the_plans_daily_cap() {
    let w = world();
    let mut env = Arc::into_inner(w.env(Source::Claude, None, tests_pass())).unwrap();
    env.cap = 20;
    let env = Arc::new(env);
    assert_eq!(w.note(&env, "abc")["cap"], 20);
    assert_eq!(w.note(&env, "another tip")["cap"], 20, "a short state names it too");
}

#[test]
fn cap_reached_skips_claude() {
    let w = world();
    let day = crate::budget::day(Timestamp::now());
    std::fs::write(w.dir.path().join("caps.json"), json!({"day": day, "plan": 50}).to_string()).unwrap();
    let env = w.env(Source::Claude, None, tests_pass());
    assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
    w.settle();
    let n = w.note(&env, "abc");
    assert_eq!((&n["claims_state"], &n["reason"], &n["claims"]), (&json!("skipped"), &json!("cap"), &Value::Null));
    assert_eq!(w.calls.load(Ordering::SeqCst), 0);
    // near the plan's limit: no call either, and nothing counted
    let fresh = world();
    let mut env = Arc::into_inner(fresh.env(Source::Claude, None, tests_pass())).unwrap();
    env.plan = Arc::new(|| json!({"used": 85.0, "reached": false}));
    let env = Arc::new(env);
    fresh.note(&env, "abc");
    fresh.settle();
    assert_eq!(fresh.note(&env, "abc")["reason"], "plan_limit");
    assert_eq!(fresh.calls.load(Ordering::SeqCst), 0);
    assert!(!fresh.dir.path().join("caps.json").exists());
}

#[test]
fn no_source_offers_choice_unless_later() {
    let w = world();
    let env = w.env(Source::None, None, tests_pass());
    let n = w.note(&env, "abc");
    assert_eq!((&n["claims_state"], &n["source"]), (&json!("choose"), &Value::Null));
    assert_eq!(n["facts"].as_array().unwrap().len(), 3);
    let settings = w.dir.path().join("settings.json");
    let now = Timestamp::now();
    assert!(!not_now(&crate::settings::load(Some(&settings)), now));
    later_at(Some(&settings), now).unwrap();
    let s = crate::settings::load(Some(&settings));
    assert!(not_now(&s, now));
    assert!(!not_now(&s, now + jiff::SignedDuration::from_hours(24 * 8)));
    let mut env = Arc::into_inner(env).unwrap();
    env.not_now = not_now(&s, now);
    assert_eq!(w.note(&Arc::new(env), "abc")["claims_state"], "off");
    assert_eq!(w.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn container_agent_has_no_facts() {
    let w = world();
    let env = w.env(server(), None, tests_pass());
    let n = note(env, &w.queue, "t", "builder", "abc", Work { in_container: true, ..w.work("abc") }, false);
    assert_eq!((&n["state"], &n["facts"], &n["claims"]), (&json!("in_container"), &json!([]), &Value::Null));
    assert_eq!(w.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn wrong_appends_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("wrong.jsonl");
    let p =
        json!({"team": "t", "role": "builder", "tip": "abc", "line": "outside_edits", "mark": "mismatch", "row": 7});
    wrong_at(&file, &p, false, Timestamp::now()).unwrap();
    wrong_at(&file, &p, false, Timestamp::now() + jiff::SignedDuration::from_secs(5)).unwrap();
    let lines = crate::adapters::rows(&file);
    assert_eq!(lines.len(), 1);
    assert!(!lines[0].contains_key("text"));
    assert_eq!(
        (&lines[0]["line"], &lines[0]["row"], &lines[0]["staged"]),
        (&json!("outside_edits"), &json!(7), &json!(false))
    );
    // a claim kind is a line too; anything else, or a text, is refused
    let claim =
        json!({"team": "t", "role": "builder", "tip": "abc", "line": "tests_pass", "mark": "matches", "row": null});
    wrong_at(&file, &claim, false, Timestamp::now()).unwrap();
    let bad =
        json!({"team": "t", "role": "builder", "tip": "abc", "line": "the tests pass", "mark": "matches", "row": 1});
    assert!(wrong_at(&file, &bad, false, Timestamp::now()).is_err());
    assert_eq!(crate::adapters::rows(&file).len(), 2);
}

/// The mark is read back with the note, as the app draws it, and the newest line about it wins.
#[test]
fn a_mark_survives_reopening_and_can_be_undone() {
    let w = world();
    let env = w.env(Source::Claude, None, tests_pass());
    w.note(&env, "abc");
    w.settle();
    let wrong = || {
        let n = w.note(&env, "abc");
        let all = |k: &str| n[k].as_array().unwrap().iter().map(|l| l["wrong"].clone()).collect::<Vec<_>>();
        (all("facts"), all("claims"), n)
    };
    let (f, t) = (json!(false), json!(true));
    let (facts, claims, n) = wrong();
    assert_eq!((facts, claims), (vec![f.clone(); 3], vec![f.clone()]), "{n}");
    let mark = |line: &Value, mark: &Value, row: &Value, undo: bool| {
        let p = json!({"team": "t", "role": "builder", "tip": "abc", "line": line, "mark": mark, "row": row,
                       "undo": undo});
        wrong_at(&w.dir.path().join("wrong.jsonl"), &p, false, Timestamp::now()).unwrap();
    };
    let lines = || crate::adapters::rows(&w.dir.path().join("wrong.jsonl"));
    let (fact, claim) = (&n["facts"][0], &n["claims"][0]);
    let row = fact["cites"].get(0).map_or(Value::Null, |c| c["row"].clone());
    mark(&fact["kind"], &fact["mark"], &row, true);
    assert!(lines().is_empty(), "no mark to take back");
    mark(&fact["kind"], &fact["mark"], &row, false);
    mark(&claim["claim"]["kind"], &claim["mark"], &claim["row"], false);
    let (facts, claims, _) = wrong();
    assert_eq!((facts, claims), (vec![t.clone(), f.clone(), f.clone()], vec![t.clone()]));
    mark(&fact["kind"], &fact["mark"], &row, true);
    mark(&fact["kind"], &fact["mark"], &row, true);
    let (facts, claims, _) = wrong();
    assert_eq!((facts, claims), (vec![f; 3], vec![t.clone()]));
    let of_fact = lines().into_iter().filter(|l| l["line"] == fact["kind"]).collect::<Vec<_>>();
    assert_eq!(of_fact.iter().map(|l| l.get("undone")).collect::<Vec<_>>(), [None, Some(&t)]);
    mark(&fact["kind"], &fact["mark"], &row, false);
    assert_eq!(wrong().0[0], t, "marked once more");
}

#[test]
fn a_mark_belongs_to_one_version() {
    let w = world();
    let env = w.env(Source::None, None, json!({}));
    let first = |tip: &str| note(env.clone(), &w.queue, "t", "builder", tip, w.work(tip), false)["facts"][2].clone();
    let fact = first("abc");
    let p = json!({"team": "t", "role": "builder", "tip": "abc", "line": fact["kind"], "mark": fact["mark"],
                   "row": fact["cites"].get(0).map_or(Value::Null, |c| c["row"].clone())});
    wrong_at(&w.dir.path().join("wrong.jsonl"), &p, false, Timestamp::now()).unwrap();
    assert_eq!((&first("abc")["wrong"], &first("def")["wrong"]), (&json!(true), &json!(false)));
    // a note from git alone shows its marks too
    let gone = note(env.clone(), &w.queue, "t", "builder", "abc", Work { copy_gone: true, ..w.work("abc") }, false);
    assert_eq!((&gone["facts"][0]["kind"], &gone["facts"][0]["wrong"]), (&json!("skip_markers"), &json!(true)));
}

#[test]
fn the_agents_message_opens_and_is_scrubbed() {
    let w = world();
    let mut said = rows();
    said.pop();
    let long = "All done. ".repeat(600);
    said.push(end(3, &format!("{long}The key is {KEY}.")));
    write(&w.session, &said);
    let n = w.note(&w.env(Source::None, None, json!({})), "abc");
    assert_eq!((&n["message"]["row"], n["message"]["at"].is_string()), (&json!(3), true), "{n}");
    let rows: Vec<Map<String, Value>> = said.iter().map(|r| r.as_object().unwrap().clone()).collect();
    let s = step(&rows, "claude", 3);
    assert_eq!((&s["title"], &s["at"]), (&json!("message"), &n["message"]["at"]));
    let output = s["output"].as_str().unwrap();
    assert!(output.starts_with("All done.") && output.ends_with("The key is <secret>."), "whole and without its key");
    let away = note(
        w.env(Source::None, None, json!({})),
        &w.queue,
        "t",
        "builder",
        "abc",
        Work { copy_gone: true, ..w.work("abc") },
        false,
    );
    assert_eq!(away["message"], Value::Null);
}

/// `w`'s one cached entry, made at `at`.
fn backdate(w: &World, at: Timestamp) {
    let file = w.dir.path().join("notes.json");
    let mut all: Vec<Value> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(all.len(), 1);
    all[0]["at"] = json!(at.as_second());
    std::fs::write(&file, serde_json::to_string(&all).unwrap()).unwrap();
}

#[test]
fn a_cap_skip_from_yesterday_is_asked_again() {
    let w = world();
    let yesterday = Timestamp::now() - jiff::SignedDuration::from_hours(24);
    let day = crate::budget::day(Timestamp::now());
    std::fs::write(w.dir.path().join("caps.json"), json!({"day": day, "plan": 50}).to_string()).unwrap();
    let env = w.env(Source::Claude, None, tests_pass());
    w.note(&env, "abc");
    w.settle();
    assert_eq!(w.note(&env, "abc")["reason"], "cap");
    // still today: the skip holds, and polling queues nothing
    assert_eq!(w.note(&env, "abc")["reason"], "cap");
    // made yesterday, and today's count is fresh: asked again
    backdate(&w, yesterday);
    std::fs::remove_file(w.dir.path().join("caps.json")).unwrap();
    assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
    w.settle();
    assert_eq!(w.note(&env, "abc")["claims_state"], "ready");
    assert_eq!(w.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_plan_limit_skip_holds_for_an_hour() {
    let w = world();
    let mut env = Arc::into_inner(w.env(Source::Claude, None, tests_pass())).unwrap();
    env.plan = Arc::new(|| json!({"used": 85.0, "reached": false}));
    let env = Arc::new(env);
    w.note(&env, "abc");
    w.settle();
    backdate(&w, Timestamp::now() - jiff::SignedDuration::from_mins(30));
    assert_eq!(w.note(&env, "abc")["reason"], "plan_limit");
    backdate(&w, Timestamp::now() - jiff::SignedDuration::from_mins(61));
    assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
    w.settle();
}

#[test]
fn a_failed_call_is_kept_without_a_date() {
    let w = world();
    let mut env = Arc::into_inner(w.env(server(), None, tests_pass())).unwrap();
    let calls = w.calls.clone();
    env.ask = Arc::new(move |_, _| {
        calls.fetch_add(1, Ordering::SeqCst);
        Err("failed")
    });
    let env = Arc::new(env);
    w.note(&env, "abc");
    w.settle();
    assert_eq!(w.note(&env, "abc")["reason"], "failed");
    let text = std::fs::read_to_string(w.dir.path().join("notes.json")).unwrap();
    assert!(text.contains("\"at\":null"), "{text}");
    assert_eq!(w.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_server_that_does_not_answer_says_so_and_is_asked_again_on_retry() {
    let w = world();
    let mut env = Arc::into_inner(w.env(Source::Paired { model: "m".into() }, None, tests_pass())).unwrap();
    let (calls, up) = (w.calls.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let server_up = up.clone();
    env.ask = Arc::new(move |_, _| {
        calls.fetch_add(1, Ordering::SeqCst);
        if server_up.load(Ordering::SeqCst) { Ok(tests_pass()) } else { Err("unreachable") }
    });
    let env = Arc::new(env);
    w.note(&env, "abc");
    w.settle();
    let n = w.note(&env, "abc");
    assert_eq!((&n["claims_state"], &n["reason"]), (&json!("skipped"), &json!("unreachable")));
    assert_eq!(w.calls.load(Ordering::SeqCst), 1, "polls read the failure, they do not ask again");
    assert_eq!(w.retry(&env)["claims_state"], "pending", "Try again, or the review opened again");
    w.settle();
    assert_eq!(w.note(&env, "abc")["reason"], "unreachable");
    up.store(true, Ordering::SeqCst);
    w.retry(&env);
    w.settle();
    assert_eq!(w.note(&env, "abc")["claims_state"], "ready");
    assert_eq!(w.calls.load(Ordering::SeqCst), 3);
    assert_eq!(w.retry(&env)["claims_state"], "ready", "a retry does not ask again once it answered");
    assert_eq!(w.calls.load(Ordering::SeqCst), 3);
}

#[test]
fn a_failed_call_under_one_source_is_not_shown_under_another() {
    let w = world();
    let mut env = Arc::into_inner(w.env(server(), None, tests_pass())).unwrap();
    env.ask = Arc::new(|_, _| Err("failed"));
    let env = Arc::new(env);
    w.note(&env, "abc");
    w.settle();
    assert_eq!(w.note(&env, "abc")["reason"], "failed");
    // the person picks the Claude plan: its own call, not LM Studio's failure
    let claude = w.env(Source::Claude, None, tests_pass());
    assert_eq!(w.note(&claude, "abc")["claims_state"], "pending");
    w.settle();
    assert_eq!(w.note(&claude, "abc")["claims_state"], "ready");
}

#[test]
fn a_panicking_call_is_stored_as_failed() {
    let w = world();
    let mut env = Arc::into_inner(w.env(server(), None, tests_pass())).unwrap();
    let calls = w.calls.clone();
    env.ask = Arc::new(move |_, _| {
        calls.fetch_add(1, Ordering::SeqCst);
        panic!("the model call broke")
    });
    let env = Arc::new(env);
    w.note(&env, "abc");
    w.settle();
    for _ in 0..2 {
        let n = w.note(&env, "abc");
        assert_eq!((&n["claims_state"], &n["reason"]), (&json!("skipped"), &json!("failed")));
    }
    assert_eq!(w.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_moved_tip_spends_no_call() {
    let w = world();
    let env = w.env(Source::Claude, None, tests_pass());
    *w.tip.lock().unwrap() = "def".into();
    assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
    w.settle();
    assert_eq!(w.calls.load(Ordering::SeqCst), 0);
    assert!(!w.dir.path().join("caps.json").exists(), "the plan's count went up");
    assert!(!w.dir.path().join("notes.json").exists());
}

#[test]
fn a_step_of_a_moved_tip_is_refused() {
    assert!(same_tip("abc", "abc").is_ok());
    assert_eq!(same_tip("abc", "def").unwrap_err().message, MOVED);
}

#[test]
fn the_wrong_log_is_private_and_a_failed_write_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("wrong.jsonl");
    let p = json!({"team": "t", "role": "builder", "tip": "abc", "line": "tests", "mark": "matches", "row": 1});
    wrong_at(&file, &p, false, Timestamp::now()).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    // a folder where the file's folder should be cannot take it
    std::fs::write(dir.path().join("blocked"), "").unwrap();
    assert!(wrong_at(&dir.path().join("blocked/wrong.jsonl"), &p, false, Timestamp::now()).is_err());
}

#[test]
fn step_view_is_scrubbed() {
    let mut v = rows();
    v.extend(bash(4, &format!("echo {KEY}"), &format!("{}token {KEY}", "x".repeat(5000))));
    let rows: Vec<Map<String, Value>> = v.iter().map(|r| r.as_object().unwrap().clone()).collect();
    let s = step(&rows, "claude", 4);
    assert_eq!(s["title"], "Bash");
    let (command, output) = (s["command"].as_str().unwrap(), s["output"].as_str().unwrap());
    assert!(!command.contains("sk-ant") && !output.contains("sk-ant"), "{s}");
    assert!(output.ends_with("token <secret>") && output.chars().count() == 4_000);
    assert!(s["at"].is_string());
    assert_eq!(step(&rows, "claude", 2), json!({}));
}
