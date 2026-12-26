//! One queue for the full test runs and builds of every team on this Mac (Settings › Teams).
//!
//! The gate hook of a Claude Code or Codex agent asks for its turn (`queue.ask`) before such a command and asks again
//! every second until it has it, so the agent waits inside its own tool call and reads no message. A hook that no longer
//! asks gives up its place. Whether a job still runs is read from the Mac's processes, never from the agent, so a
//! crash can't leave the queue closed. Assieme's own test runs wait here too ([`turn`]).
use crate::prelude::*;
use crate::server::typed;
use crate::{detect, panes, settings, shell, util};
use serde_json::json;
use std::time::Duration;

/// A job that has waited this long starts anyway: below the 10 minutes Claude Code and Codex give a hook.
pub const LONGEST_WAIT: Duration = Duration::from_secs(9 * 60);
/// How often a waiting job asks again.
pub const ASKS_EVERY: Duration = Duration::from_secs(1);
/// A waiting job that has not asked for this long was stopped.
const GIVEN_UP_S: f64 = 5.0;
/// A job counts for this long before its process shows. One held up by a permission request counts again once it runs.
const STARTS_WITHIN_S: f64 = 10.0;
/// A job that never showed is forgotten.
const FORGOTTEN_S: f64 = 3600.0;
/// How long the ends of waits are kept for the reports.
const KEPT_MS: i64 = 2 * 86_400_000;

/// One full test run or build.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Job {
    /// The process that waits for it: the hook.
    pub ticket: i64,
    /// The first process of the agent's terminal: the command runs below it.
    pub root: u32,
    pub terminal: String,
    pub session: String,
    /// The tool call. Claude Code's log has the same id, Codex's has another.
    pub call: String,
    /// "test", "build" or "job" (a command the project lists as heavy).
    pub what: String,
    pub label: String,
    /// A part of the command that its process shows as it is.
    pub part: String,
    #[serde(skip)]
    pub(crate) since: Timestamp,
    #[serde(skip)]
    pub(crate) asked: Timestamp,
    #[serde(skip)]
    pub(crate) turn: Option<Timestamp>,
    /// The person clicked Start it now.
    #[serde(skip)]
    pub(crate) now: bool,
    #[serde(skip)]
    pub(crate) seen: bool,
    #[serde(skip)]
    pub(crate) runs: bool,
    /// Assieme's own test run: it runs until its [`Turn`] is dropped.
    #[serde(skip)]
    pub(crate) own: bool,
}

/// What a command would run, when that is a full test run, a build, or a command the project lists as heavy: (what,
/// label). A narrow test, a type check, a watcher and `--help` never wait.
pub fn heavy(command: &str, cwd: Option<&str>) -> Option<(&'static str, String)> {
    static QUICK: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"--(help|version|list|dry-run|collect-only)\b").expect("a fixed pattern"));
    let extra = detect::project_heavy(cwd);
    shell::commands_of(Some(command)).iter().filter(|c| !panes::SERVES.is_match(c) && !QUICK.is_match(c)).find_map(
        |c| {
            let known = detect::heavy_runs(c, &extra).into_iter().find_map(|(kind, full, label)| match kind.as_str() {
                "test" if full => Some(("test", label)),
                "build" if label != "tsc" => Some(("build", label)),
                "project" => Some(("job", label)),
                _ => None,
            });
            known.or_else(|| shell::segments(c)?.iter().find_map(|s| own_tests(s)).map(|label| ("test", label)))
        },
    )
}

/// The project's own full test command: a justfile's `test` or `check`, a shell script named after the tests with no
/// part of them given, or the command the person chose in Review.
// shortcut: a command chosen for one team counts in every project, upgrade by giving the hook its team's name
fn own_tests(segment: &[String]) -> Option<String> {
    let plain = |words: &[String]| -> Vec<String> {
        let to = words.iter().position(|w| w.contains(['<', '>'])).unwrap_or(words.len());
        shell::core(&words[..to]).iter().filter(|w| *w != "--silent").cloned().collect()
    };
    let words = plain(segment);
    let just = words.len() == 2
        && util::base_name(&words[0]) == "just"
        && (words[1] == "test" || words[1] == "check" || words[1].starts_with("test-"));
    static SCRIPT: LazyLock<regex::Regex> = LazyLock::new(|| {
        let names = r"(^|/)([\w.-]*[-_.])?(py)?tests?([-_][\w-]*)?\.sh$|/(run[-_])?tests?$";
        regex::Regex::new(names).expect("a fixed pattern")
    });
    let from = usize::from(words.first().is_some_and(|w| ["sh", "bash", "zsh"].contains(&util::base_name(w))));
    if words.get(from).is_some_and(|w| SCRIPT.is_match(w)) && detect::is_full(&words[from + 1..]) {
        return Some(words[from].clone()); // its path: `test` alone would match other processes
    }
    let chosen = || !words.is_empty() && crate::review::chosen_tests().iter().any(|argv| plain(argv) == words);
    (just || chosen()).then(|| words.join(" "))
}

/// The longest part of `command` without a quote, a backslash or a line break: the shell that runs it may write those
/// another way.
pub fn part(command: &str) -> String {
    let parts = command.split(['\'', '"', '\\', '\n']).map(str::trim);
    parts.max_by_key(|p| p.len()).unwrap_or("").into()
}

#[derive(Default)]
pub struct Queue {
    jobs: Vec<Job>,
    /// The last moment each session waited here.
    held: BTreeMap<String, Timestamp>,
}

fn secs(a: Timestamp, b: Timestamp) -> f64 {
    (a - b).as_secs_f64()
}

impl Queue {
    /// Whether `job` may start. `limit`: how many run at once, 0 for no limit. `ps`: `panes::processes`.
    pub fn ask(&mut self, job: Job, limit: i64, now: Timestamp, ps: &dyn Fn() -> Option<String>) -> bool {
        self.jobs.retain(|j| j.turn.is_some() || j.ticket == job.ticket || secs(now, j.asked) <= GIVEN_UP_S);
        let i = self.jobs.iter().position(|j| j.ticket == job.ticket).unwrap_or_else(|| {
            self.jobs.push(Job { since: now, ..job });
            self.jobs.len() - 1
        });
        self.jobs[i].asked = now;
        if self.jobs[i].turn.is_some() {
            return true;
        }
        self.look(now, ps);
        let Some(i) = self.jobs.iter().position(|j| j.asked == now && j.turn.is_none() && j.ticket == job.ticket)
        else {
            return true;
        };
        let mine = &self.jobs[i];
        // an agent's own jobs never hold it up: it may have to act for them to end
        let others = || self.jobs.iter().enumerate().filter(|(_, j)| j.root != mine.root);
        let before = others().filter(|(n, j)| if j.turn.is_some() { j.runs } else { *n < i }).count() as i64;
        let waited = secs(now, mine.since);
        let starts = mine.now || limit == 0 || before < limit || waited >= LONGEST_WAIT.as_secs_f64();
        if (!starts || waited > 0.0) && !mine.session.is_empty() {
            self.held.retain(|_, at| secs(now, *at) < FORGOTTEN_S);
            self.held.insert(self.jobs[i].session.clone(), now);
        }
        if starts {
            (self.jobs[i].turn, self.jobs[i].runs) = (Some(now), true);
        }
        starts
    }

    /// Reads which of the started jobs still run. Processes that can't be read count as ended.
    fn look(&mut self, now: Timestamp, ps: &dyn Fn() -> Option<String>) {
        if !self.jobs.iter().any(|j| j.turn.is_some() && !j.own) {
            return;
        }
        let ps = ps().unwrap_or_default();
        self.jobs.retain_mut(|j| {
            let Some(turn) = j.turn.filter(|_| !j.own) else { return true };
            let shows = |text: &str| !text.is_empty() && panes::cpu_in(&ps, j.root, text).is_some();
            // a shell may hand its place to the last command, whose own words then show without the shell's
            let alive = shows(&j.part) || j.what != "job" && shows(&j.label);
            let ended = j.seen && !alive;
            j.seen |= alive;
            let age = secs(now, turn);
            j.runs = alive || age < STARTS_WITHIN_S;
            !ended && (alive || age < FORGOTTEN_S)
        });
    }

    /// "Start it now": the jobs that wait in this terminal start beside the ones that run. False when none waits.
    pub fn start_now(&mut self, terminal: &str) -> bool {
        let mut waits = self.jobs.iter_mut().filter(|j| j.terminal == terminal && j.turn.is_none()).peekable();
        let any = waits.peek().is_some();
        waits.for_each(|j| j.now = true);
        any
    }

    /// The jobs of an agent's terminal, for its line and its panel; None when it has none.
    pub fn of_terminal(&self, terminal: &str, now: Timestamp) -> Option<Value> {
        let live = |j: &&Job| if j.turn.is_some() { j.runs } else { secs(now, j.asked) <= GIVEN_UP_S };
        let mine = || self.jobs.iter().filter(live).filter(|j| j.terminal == terminal);
        let Some(j) = mine().find(|j| j.turn.is_none()) else {
            return mine().find(|j| j.seen).map(|j| json!({"waits": false, "what": j.what}));
        };
        let first = self.jobs.iter().filter(live).find(|o| o.turn.is_some() && o.root != j.root);
        let behind = first.map(|o| json!({"terminal": o.terminal, "what": o.what, "review": o.own}));
        let at = j.since.checked_add(LONGEST_WAIT).unwrap_or(j.since);
        Some(json!({"waits": true, "what": j.what, "label": j.label, "at": panes::hhmm(at), "behind": behind}))
    }

    /// The last moment this session's agent waited for its turn: its silence and its lack of progress count from here.
    pub fn held_until(&self, session: &str) -> Option<Timestamp> {
        self.held.get(session).copied()
    }
}

static QUEUE: LazyLock<Mutex<Queue>> = LazyLock::new(Mutex::default);

fn queue() -> std::sync::MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn limit() -> i64 {
    settings::load(None)["heavy_jobs"].as_i64().unwrap_or(1)
}

pub(crate) fn ask(job: Job) -> bool {
    let (ticket, now) = (job.ticket, crate::status::now_utc());
    let mut q = queue();
    let starts = q.ask(job, limit(), now, &panes::processes);
    let job = q.jobs.iter().find(|j| j.ticket == ticket).cloned();
    drop(q);
    if let Some(job) = job.filter(|j| starts && !j.own && secs(now, j.since) >= GIVEN_UP_S) {
        note_wait(&job, now);
    }
    starts
}

/// Reads which jobs still run, before a view shows them: with nobody waiting, no hook asks.
pub fn refresh(now: Timestamp) {
    queue().look(now, &panes::processes);
}

pub fn of_terminal(terminal: &str, now: Timestamp) -> Option<Value> {
    queue().of_terminal(terminal, now)
}

pub fn held_until(session: &str) -> Option<Timestamp> {
    queue().held_until(session)
}

pub fn start_now(terminal: &str) -> bool {
    queue().start_now(terminal)
}

/// Whether this session waits for a turn now: its log already shows the job as started.
pub fn holds(session: &str) -> bool {
    queue().jobs.iter().any(|j| j.session == session && j.turn.is_none())
}

/// Whether a job of this session has had its turn.
pub fn let_through(session: &str) -> bool {
    queue().jobs.iter().any(|j| j.session == session && j.turn.is_some())
}

fn waits_file() -> PathBuf {
    crate::quiet::state_dir().join("queue-waits.json")
}

/// A wait that ended with the job's turn; the times are milliseconds.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Wait {
    call: String,
    label: String,
    since: i64,
    turn: i64,
}

pub fn waits() -> Vec<Wait> {
    std::fs::read(waits_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// When a job of an agent's log got its turn, if it waited: in the log it starts when it asked. Codex gives its hook
/// another id (`exec-…`) than its log, so its jobs are found by what they run and when.
pub fn turn_of(waits: &[Wait], call: &str, label: &str, start: Timestamp) -> Option<Timestamp> {
    let near = |w: &Wait| (w.since - start.as_millisecond()).abs() <= (GIVEN_UP_S * 1000.0) as i64;
    let same = |w: &&Wait| w.call == call || w.call.starts_with("exec-") && w.label == label && near(w);
    waits.iter().find(same).and_then(|w| Timestamp::from_millisecond(w.turn).ok())
}

fn note_wait(job: &Job, now: Timestamp) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let (since, turn) = (job.since.as_millisecond(), now.as_millisecond());
    let mut all = waits();
    all.retain(|w| turn - w.turn < KEPT_MS);
    all.push(Wait { call: job.call.clone(), label: job.label.clone(), since, turn });
    let _ = std::fs::write(waits_file(), json!(all).to_string());
}

/// Assieme's own test run has its turn until this is dropped.
pub struct Turn(i64);

impl Drop for Turn {
    fn drop(&mut self) {
        queue().jobs.retain(|j| j.ticket != self.0);
    }
}

/// Waits for the turn of one of Assieme's own test runs. `waits` is called once, when it doesn't start at once.
pub fn turn(waits: impl FnOnce()) -> Turn {
    static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(-1);
    let ticket = NEXT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    // no process has a number this high, so no two runs count as one agent's
    let root = u32::MAX - ticket.unsigned_abs() as u32;
    let turn = Turn(ticket);
    let job = Job { ticket, root, what: "test".into(), own: true, ..Default::default() };
    let mut waits = Some(waits);
    while !ask(job.clone()) {
        if let Some(waits) = waits.take() {
            waits();
        }
        std::thread::sleep(ASKS_EVERY);
    }
    turn
}

/// `queue.ask`, from the gate hook: `{"wait": bool}`.
pub fn handlers() -> Handlers {
    vec![("queue.ask", typed(|job: Job| Ok(json!({"wait": !ask(job)}))))]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + s).unwrap()
    }

    /// An agent's `cargo test`, asked by the hook with this process id in the terminal `t<root>`.
    fn job(ticket: i64, root: u32) -> Job {
        Job {
            ticket,
            root,
            terminal: format!("t{root}"),
            session: format!("s{root}"),
            what: "test".into(),
            label: "cargo test".into(),
            part: "cargo test --workspace".into(),
            ..Default::default()
        }
    }

    /// The Mac's processes: two agents, and `cargo test` below each of `running`.
    fn ps(running: &[u32]) -> Option<String> {
        let mut out = "10 1 0.0 claude --settings x\n20 1 0.0 codex\n30 1 0.0 claude\n".to_string();
        for r in running {
            out += &format!("{r}1 {r} 3.0 /bin/zsh -c eval 'cargo test --workspace' < /dev/null\n");
        }
        Some(out)
    }

    #[test]
    fn the_second_job_waits_until_the_first_has_ended() {
        let mut q = Queue::default();
        assert!(q.ask(job(1, 10), 1, t(0), &|| ps(&[])));
        assert!(!q.ask(job(2, 20), 1, t(1), &|| ps(&[])), "the first is about to start");
        assert!(!q.ask(job(2, 20), 1, t(3), &|| ps(&[10])));
        assert!(!q.ask(job(2, 20), 1, t(5), &|| ps(&[10])));
        assert!(q.ask(job(2, 20), 1, t(6), &|| ps(&[])), "it starts by itself");
        assert!(!q.ask(job(3, 30), 1, t(7), &|| ps(&[20])), "and holds the turn now");
    }

    #[test]
    fn jobs_start_in_the_order_they_asked() {
        let mut q = Queue::default();
        q.ask(job(1, 10), 1, t(0), &|| ps(&[]));
        q.ask(job(2, 20), 1, t(1), &|| ps(&[10]));
        q.ask(job(3, 30), 1, t(2), &|| ps(&[10]));
        assert!(!q.ask(job(3, 30), 1, t(3), &|| ps(&[])), "codex asked first");
        assert!(q.ask(job(2, 20), 1, t(3), &|| ps(&[])));
    }

    #[test]
    fn a_stopped_hook_and_a_crashed_agent_give_up_their_place() {
        let mut q = Queue::default();
        q.ask(job(1, 10), 1, t(0), &|| ps(&[]));
        q.ask(job(2, 20), 1, t(1), &|| ps(&[10]));
        // the hook of agent 20 is stopped; agent 10 crashes with its tests
        assert!(q.ask(job(3, 30), 1, t(8), &|| Some("30 1 0.0 claude\n".into())));
    }

    #[test]
    fn a_job_that_never_ran_holds_the_turn_for_seconds_only() {
        let mut q = Queue::default();
        q.ask(job(1, 10), 1, t(0), &|| ps(&[])); // refused by a rule, say
        assert!(!q.ask(job(2, 20), 1, t(4), &|| ps(&[])));
        assert!(!q.ask(job(2, 20), 1, t(9), &|| ps(&[])));
        assert!(q.ask(job(2, 20), 1, t(11), &|| ps(&[])));
        // a permission request held it up: once it runs, it counts
        assert!(!q.ask(job(3, 30), 1, t(25), &|| ps(&[10])));
    }

    #[test]
    fn an_agent_never_waits_for_its_own_job() {
        let mut q = Queue::default();
        q.ask(job(1, 10), 1, t(0), &|| ps(&[]));
        assert!(q.ask(job(2, 10), 1, t(5), &|| ps(&[10])));
    }

    #[test]
    fn a_job_starts_anyway_after_nine_minutes_or_when_the_person_says_so() {
        let mut q = Queue::default();
        q.ask(job(1, 10), 1, t(0), &|| ps(&[]));
        for s in 1..=540 {
            assert!(!q.ask(job(2, 20), 1, t(s), &|| ps(&[10])), "{s}");
        }
        assert!(q.ask(job(2, 20), 1, t(541), &|| ps(&[10])));
        assert!(!q.ask(job(3, 30), 1, t(542), &|| ps(&[10, 20])));
        assert!(!q.start_now("t10"), "it runs already");
        assert!(q.start_now("t30"));
        assert!(q.ask(job(3, 30), 1, t(543), &|| ps(&[10, 20])));
    }

    #[test]
    fn the_setting_says_how_many_run_at_once() {
        let mut q = Queue::default();
        q.ask(job(1, 10), 2, t(0), &|| ps(&[]));
        assert!(q.ask(job(2, 20), 2, t(1), &|| ps(&[10])));
        assert!(!q.ask(job(3, 30), 2, t(2), &|| ps(&[10, 20])));
        assert!(q.ask(job(3, 30), 0, t(3), &|| ps(&[10, 20])), "no limit");
    }

    #[test]
    fn the_agents_line_says_what_it_waits_for_and_until_when() {
        let mut q = Queue::default();
        q.ask(job(1, 10), 1, t(0), &|| ps(&[]));
        q.ask(job(2, 20), 1, t(1), &|| ps(&[10]));
        let waits = q.of_terminal("t20", t(2)).unwrap();
        assert_eq!((&waits["waits"], &waits["what"]), (&json!(true), &json!("test")));
        assert_eq!(waits["at"], panes::hhmm(t(541)));
        assert_eq!((&waits["behind"]["terminal"], &waits["behind"]["what"]), (&json!("t10"), &json!("test")));
        assert_eq!(q.of_terminal("t10", t(2)).unwrap()["waits"], false);
        assert_eq!(q.held_until("s20"), Some(t(1)));
        assert_eq!((q.held_until("s10"), q.of_terminal("t30", t(2))), (None, None));
    }

    #[test]
    fn only_full_test_runs_and_builds_wait() {
        let _scratch = crate::testkit::scratch("queue-heavy");
        let what = |c: &str| heavy(c, None).map(|h| h.0);
        for c in ["cargo test", "npm test 2>&1 | tail -20", "cd app && npm test -- --run", "just check", "just test"] {
            assert_eq!(what(c), Some("test"), "{c}");
        }
        // the team rules ask agents to limit their jobs: such a run is still the full one
        for c in ["go test -p 8 ./...", "make -j8 test", "make -j 8 test", "pytest -n auto", "cargo test --jobs=8"] {
            assert_eq!(what(c), Some("test"), "{c}");
        }
        assert_eq!(what("make -j8 build"), Some("build"));
        for c in ["cargo build --release", "npx tauri build", "npm run build"] {
            assert_eq!(what(c), Some("build"), "{c}");
        }
        for c in [
            "cargo test -p brain queue",
            "npx vitest run src/a.test.ts",
            "npx tsc --noEmit",
            "just _test \"-p x\"",
            "cargo test --help",
            "npx vitest --watch",
            "git commit -m 'cargo test'",
            "just fmt",
            "ls",
        ] {
            assert_eq!(what(c), None, "{c}");
        }
        // a project's own test script, unless it is given a part of the tests
        for c in ["./scripts/run_test.sh", "bash scripts/test.sh -q", "scripts/pytest-wait.sh --tb=short", "bin/test"] {
            assert_eq!(what(c), Some("test"), "{c}");
        }
        for c in [
            "scripts/run_test.sh tests/test_api.py",
            "scripts/test.sh -k login",
            "test -f a.sh",
            "cat test.sh",
            "scripts/latest.sh",
            "python3 test_check.py",
        ] {
            assert_eq!(what(c), None, "{c}");
        }
        // the command the person chose in Review
        std::fs::create_dir_all(crate::quiet::state_dir()).unwrap();
        let file = crate::quiet::state_dir().join("team-tests.json");
        std::fs::write(file, r#"{"crew": {"dir": "", "argv": ["make", "verify", "--silent"]}}"#).unwrap();
        assert_eq!(heavy("make verify > out.txt", None), Some(("test", "make verify".into())));
        assert_eq!(what("make verify-docs"), None);
    }

    #[test]
    fn the_part_of_a_command_that_its_process_shows() {
        assert_eq!(part("cd \"/a b\" && cargo test --workspace"), "&& cargo test --workspace");
        assert_eq!(part("cargo test\necho 'x'"), "cargo test");
    }

    #[test]
    fn assiemes_own_test_run_waits_and_holds_the_turn_until_it_ends() {
        let _scratch = crate::testkit::scratch("queue-own");
        let first = turn(|| panic!("nobody runs"));
        let agent = || job(2, 20);
        assert!(!ask(agent()));
        assert!(holds("s20") && !let_through("s20"));
        assert_eq!(of_terminal("t20", crate::status::now_utc()).unwrap()["behind"]["review"], true);
        drop(first);
        assert!(ask(agent()) && let_through("s20") && !holds("s20"));
        // the next one waits for the agent's job until that has not started for 10 seconds
        let told = std::cell::Cell::new(false);
        queue().jobs[0].turn = Some(crate::status::now_utc() - Duration::from_secs(9));
        drop(turn(|| told.set(true)));
        assert!(told.get());
    }

    #[test]
    fn the_end_of_a_wait_is_kept_for_the_reports() {
        let _scratch = crate::testkit::scratch("queue-waits");
        std::fs::create_dir_all(crate::quiet::state_dir()).unwrap();
        let wait = |call: &str, s: i64| Job { call: call.into(), since: t(s), ..job(1, 10) };
        note_wait(&wait("old", 0), t(60));
        note_wait(&wait("c1", 200_000), t(200_090));
        note_wait(&wait("exec-7f", 200_500), t(200_600));
        let all = waits();
        assert_eq!(all.len(), 2, "two days are kept");
        assert_eq!(turn_of(&all, "c1", "cargo test", t(199_999)), Some(t(200_090)));
        assert_eq!(turn_of(&all, "c2", "cargo test", t(200_000)), None, "beside it, and at once");
        // Codex's log has another id for the call than its hook
        assert_eq!(turn_of(&all, "call_9", "cargo test", t(200_498)), Some(t(200_600)));
        assert_eq!(turn_of(&all, "call_9", "npm test", t(200_498)), None);
        assert_eq!(turn_of(&all, "call_9", "cargo test", t(200_700)), None);
    }
}
