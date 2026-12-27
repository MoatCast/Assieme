//! F5 context meter additions, F6 heavy-job guard, F7 retry loops: reading commands, and the
//! checks. No command, output or message text is kept: only program names, counts, times and a failure's fingerprint.
//! Every finding says what is wrong, why it matters and the one thing that fixes it.
use crate::adapters::secs;
use crate::model::{HUMAN, Job};
use crate::prelude::*;
use crate::shell::{core, one_of, re, segments};
use crate::util;
use crate::util::base_name;
use regex::Regex;
use serde_json::json;
use std::collections::HashSet;
use std::hash::Hash;

pub const GROWTH_FLAG: i64 = 150_000; // tokens per active hour, in the report
pub const GROWTH_LIVE: i64 = 100_000; // tokens per active hour, live, and only when it nears a known memory size
pub const FULL_SOON_MINUTES: f64 = 30.0;
pub const GROWTH_MIN_HOURS: f64 = 0.5;
pub const ACTIVE_GAP: f64 = 1800.0; // a longer silence is not active time
pub const COMPACTED: f64 = 0.7; // context below this share of the call before it means it was compacted
pub const IDLE_SHARE: f64 = 0.25;
pub const IDLE_MIN_TOKENS: i64 = 5_000_000;
pub const HOG_SHARE: f64 = 0.7;
pub const HOG_MIN_TOKENS: i64 = 20_000_000;
pub const OVERLAP_MIN: f64 = 60.0;
pub const FULL_REPEATS: usize = 3;
pub const REPEAT_MIN_SECONDS: f64 = 180.0;
pub const LOOP_TURNS: usize = 3;
pub const LOOP_TOTAL: usize = 3;
pub const LOOP_WINDOW: f64 = 2.0 * 3600.0;
pub const LOOP_LIVE: f64 = 30.0 * 60.0;
pub const REVIEW_ROUNDS: usize = 5;
pub const FIX_CYCLES: i64 = 5;

use crate::shell::commands_of;

fn is_main(branch: Option<&str>) -> bool {
    matches!(branch, None | Some("" | "main" | "master" | "HEAD"))
}

const NARROW_FLAGS: &str = "-k -run --lf --last-failed --failed -t --testnamepattern --filter --package -p --test --changed --test-name-pattern \
    --test-skip-pattern --test-only --test-shard";
const WHOLE: &str = "run . ./... tests test tests/ test/ -- src src/";
const CHANGE_TOOLS: &str = "Edit Write NotebookEdit MultiEdit Agent Task apply_patch spawn_agent js";
const READ_ONLY: &str = "ls cat head tail grep egrep rg find wc awk sed pwd cd echo printf date sleep which jq sort uniq \
    cut tr stat file du df true test tree ps asm hc basename dirname realpath diff nl less column xargs";
const READ_ONLY_GIT: &str =
    "status log diff show branch rev-parse blame remote ls-files describe fetch merge-base shortlog worktree";
const READ_ONLY_GH: &str = "view list checks status diff";
const HEAVY_WORDS: [(&str, &str); 4] = [
    (
        "test",
        "pytest,py.test,unittest,tox,nox,vitest,jest,mocha,rspec,phpunit,ctest,cargo test,cargo nextest,go test,\
        npm test,npm run test,pnpm test,pnpm run test,yarn test,yarn run test,bun test,bun run test,node --test,deno test,\
        make test,make check,\
        mvn test,gradle test,gradlew test,swift test,xcodebuild test,dotnet test,mix test",
    ),
    (
        "build",
        "cargo build,cargo tauri build,tauri build,vite build,npm run build,pnpm build,pnpm run build,yarn build,\
        yarn run build,bun run build,next build,tsc,go build,swift build,docker build,xcodebuild,mvn package,mvn install,\
        gradle build,gradlew build,make build,make all",
    ),
    ("ci", "gh workflow run,gh run rerun"),
    ("review", "codex review,gh pr review,coderabbit"),
];

static HEAVY: LazyLock<Vec<(&str, Vec<&str>)>> = LazyLock::new(|| {
    let mut out: Vec<_> = HEAVY_WORDS
        .iter()
        .flat_map(|(kind, words)| words.split(',').map(move |w| (*kind, w.split_whitespace().collect::<Vec<_>>())))
        .collect();
    out.sort_by_key(|(_, w)| std::cmp::Reverse(w.len())); // the longest match wins: `xcodebuild test` first
    out
});

static COMMIT_MESSAGE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"\bgit\s+commit\b[^\n]*?\s(?:-\w*m|--message)[\s=]+(?:["']?\$\(cat\s+<<-?\s*['"]?\w+['"]?\s*\n\s*|["'])?\s*([^\n]*)"#,
    )
});
static FIX_SUBJECT: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^\W*(fix|fixes|fixed|bugfix|hotfix|address|re-?review|revert)\b"));
static LOG_NOISE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)^(exit code|script (completed|failed)|wall time|output:|process exited|chunk id|original token)")
});
static CODEX_FAILED: LazyLock<Regex> =
    LazyLock::new(|| re(r#"Script failed|Process exited with code [1-9]|"?exit_code"?\s*[:=]\s*[1-9]"#));
static REDIRECT: LazyLock<Regex> = LazyLock::new(|| re(r"^\d*>"));

/// `str.isdigit()`.
fn isdigit(s: &str) -> bool {
    !s.is_empty() && s.chars().all(char::is_numeric)
}

/// No path or selector means the whole suite. Anything unclear counts as narrow, so it errs towards quiet.
pub(crate) fn is_full(rest: &[String]) -> bool {
    static REDIRECTED: LazyLock<Regex> = LazyLock::new(|| re(r"^\d*[<>]"));
    for w in rest {
        if REDIRECTED.is_match(w) {
            break;
        }
        let flag = w.split('=').next().unwrap_or("").to_lowercase();
        if one_of(NARROW_FLAGS, &w.to_lowercase()) || (w.starts_with('-') && one_of(NARROW_FLAGS, &flag)) {
            return false;
        }
        if !w.starts_with('-') && !one_of(WHOLE, w) && !isdigit(w) {
            return false;
        }
    }
    true
}

/// The words without a limit on parallel jobs (`-j8`, `-p 8`, `-n auto`): it narrows no test run.
fn without_jobs(words: &[String]) -> Vec<String> {
    static LIMIT: LazyLock<Regex> = LazyLock::new(|| re(r"^(-j|--jobs=?)(\d+|auto)?$"));
    static COUNT: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d+%?|auto|logical)$"));
    let mut out: Vec<String> = vec![];
    for w in words {
        if COUNT.is_match(w) && out.last().is_some_and(|l| ["-j", "--jobs", "-p", "-n"].contains(&l.as_str())) {
            out.pop();
        } else {
            out.push(w.clone());
        }
    }
    out.retain(|w| !LIMIT.is_match(w));
    out
}

/// A shell command -> [(kind, full suite?, label)]. Labels name the program, never its arguments.
pub fn heavy_runs(command: &str, extra: &[String]) -> Vec<(String, bool, String)> {
    let mut out = vec![];
    for seg in segments(command).unwrap_or_default() {
        let words = core(&seg);
        if words.is_empty() {
            continue;
        }
        let text = words.join(" ");
        if extra.iter().any(|p| text == *p || text.starts_with(&format!("{p} "))) {
            out.push(("project".into(), false, base_name(&words[0]).into()));
            continue;
        }
        let words = without_jobs(words);
        if words.is_empty() {
            continue;
        }
        let names: Vec<&str> = std::iter::once(base_name(&words[0]))
            .chain(words[1..].iter().map(|w| w.split(':').next().unwrap_or("")))
            .collect();
        for (kind, want) in HEAVY.iter() {
            if names.len() >= want.len() && names[..want.len()] == want[..] {
                let full = *kind == "test" && is_full(&words[want.len()..]);
                out.push((kind.to_string(), full, want.join(" ")));
                break;
            }
        }
    }
    out
}

/// The justfile recipe that `words` run, when its name is one for tests: `test`, `check` or `test-…`.
// shortcut: not in `heavy_runs`, whose answers the stuck-agent reader was trained on, upgrade when it is trained again
pub(crate) fn just_tests(words: &[String]) -> Option<&str> {
    let recipe = words.get(1).filter(|_| base_name(&words[0]) == "just")?;
    (recipe == "test" || recipe == "check" || recipe.starts_with("test-")).then_some(recipe)
}

/// What a command checks: the program of its test run or build, so a narrower run counts as the same check; else the
/// command itself, hashed.
pub(crate) fn check_of(command: &str, cwd: Option<&str>) -> String {
    let extra = project_heavy(cwd);
    let run = commands_of(Some(command)).iter().find_map(|c| heavy_runs(c, &extra).into_iter().next());
    run.map_or_else(|| crate::ladder::nudge::command_key(command), |r| r.2)
}

/// Where a project lists its own heavy commands.
pub(crate) fn heavy_file(cwd: Option<&str>) -> PathBuf {
    Path::new(cwd.unwrap_or("")).join(".assieme/heavy.txt")
}

/// A project's own heavy commands: `.assieme/heavy.txt`, one command prefix per line.
pub fn project_heavy(cwd: Option<&str>) -> Vec<String> {
    if crate::teammap::asks_first(cwd) {
        return vec![];
    }
    let Ok(bytes) = std::fs::read(heavy_file(cwd)) else { return vec![] };
    let text = String::from_utf8_lossy(&bytes);
    crate::adapters::text_lines(&text)
        .into_iter()
        .map(|l| l.trim_matches(char::is_whitespace))
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

/// Could this call have changed anything? Only what is known to be read-only says no.
pub fn changes_something(tool: Option<&str>, command: Option<&str>) -> bool {
    if tool.is_some_and(|t| one_of(CHANGE_TOOLS, t) || t.starts_with("mcp__")) {
        return true;
    }
    let Some(command) = command.filter(|c| !c.is_empty()) else { return false };
    let Some(segments) = segments(command) else { return true };
    for seg in segments {
        let words = core(&seg);
        let Some(first) = words.first() else { continue };
        let base = base_name(first);
        if words.iter().any(|w| REDIRECT.is_match(w)) || (base == "sed" && words.iter().any(|w| w == "-i")) {
            return true;
        }
        if base == "git" && words.get(1).is_some_and(|w| one_of(READ_ONLY_GIT, w)) {
            continue;
        }
        if base == "gh" && words.get(2).is_some_and(|w| one_of(READ_ONLY_GH, w)) {
            continue;
        }
        if !one_of(READ_ONLY, base) {
            return true;
        }
    }
    false
}

/// A text with its paths and numbers blanked out.
pub(crate) fn scrub(text: &str) -> String {
    static PATH: LazyLock<Regex> = LazyLock::new(|| re(r"[\w.~-]*/[^\s:]*"));
    static DIGITS: LazyLock<Regex> = LazyLock::new(|| re(r"\d+"));
    DIGITS.replace_all(&PATH.replace_all(text, "/"), "n").into_owned()
}

/// Failed output -> a fingerprint that ignores numbers and paths, or None if it says nothing. The text isn't kept.
pub fn failure_sig(text: &str) -> Option<String> {
    use sha1::{Digest, Sha1};
    let lines: Vec<&str> = util::lines(text)
        .into_iter()
        .map(|x| x.trim_matches(char::is_whitespace))
        .filter(|x| !x.is_empty() && !LOG_NOISE.is_match(x))
        .collect();
    let tail = lines[lines.len().saturating_sub(2)..].join(" ").to_lowercase();
    let tail = scrub(&tail);
    if tail.chars().count() < 20 {
        return None;
    }
    Some(util::hex(&Sha1::digest(tail.as_bytes())[..6]))
}

pub fn codex_failed(text: &str) -> bool {
    let head: String = text.chars().take(4000).collect();
    CODEX_FAILED.is_match(&head)
}

pub fn is_fix_commit(command: &str) -> bool {
    COMMIT_MESSAGE.captures(command).is_some_and(|m| FIX_SUBJECT.is_match(&m[1]))
}

/// One tool call in a Session -> what F5, F6 and F7 need from it. Returns the index of the heavy job it started.
pub fn note_call(
    s: &mut Session,
    tool: Option<&str>,
    command: Option<&str>,
    ts: Timestamp,
    call_id: &str,
    branch: Option<&str>,
) -> Option<usize> {
    let cmds = commands_of(command);
    let raw = command.unwrap_or("");
    if let Some(turn) = s.turns.last_mut() {
        // Codex calls Assieme's tools from a script
        turn.recorded |=
            [tool.unwrap_or(""), raw].iter().any(|t| t.contains("__check_finding") || t.contains("__report_finding"));
    }
    if let Some(turn) = s.turns.last_mut().filter(|t| !t.changed) {
        turn.changed = changes_something(tool, None)
            || cmds.iter().any(|c| changes_something(tool, Some(c)))
            || raw.contains("apply_patch")
            || (raw.contains("exec_command") && cmds.is_empty());
    }
    if let Some(b) = branch.filter(|b| !is_main(Some(b))) {
        for c in &cmds {
            if is_fix_commit(c) {
                s.cycles.add(b.into(), 1);
            }
        }
    }
    let extra = project_heavy(s.cwd.as_deref());
    let runs: Vec<_> = cmds.iter().flat_map(|c| heavy_runs(c, &extra)).collect();
    if runs.is_empty() {
        return None;
    }
    s.jobs.push(Job { id: call_id.into(), start: ts, end: None, runs, branch: branch.map(String::from) });
    Some(s.jobs.len() - 1)
}

// --- the checks -----------------------------------------------------------------------------------------------------

/// What is wrong, why it matters, the fix, and `extra` (its numbers, and for an agent the message and button).
fn finding(kind: &str, agent: Option<&str>, what: String, why: String, fix: &str, extra: Value) -> Value {
    let line = format!("{what}. {why}. {fix}.");
    let mut f = json!({"kind": kind, "agent": agent, "what": what, "why": why, "fix": fix, "line": line,
                       "message": null, "label": null});
    f.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
    f
}

/// A time on the person's clock, `HH:MM`.
fn at(t: Timestamp) -> String {
    t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string()
}

/// A share as a whole percent: 0.125 -> "13%".
fn percent(x: f64) -> String {
    format!("{}%", (x * 100.0).round())
}

/// (time, context) calls -> runs between compactions, each as (growth per active hour, active hours).
fn runs(samples: &[(Timestamp, i64)]) -> Vec<(i64, f64)> {
    let mut order = samples.to_vec();
    order.sort();
    type Sample = (Timestamp, i64);
    let mut spans: Vec<(Sample, Sample, f64)> = vec![];
    for (i, &s) in order.iter().enumerate() {
        match spans.last_mut() {
            Some(run) if (s.1 as f64) >= order[i - 1].1 as f64 * COMPACTED => {
                let gap = secs(s.0, order[i - 1].0);
                run.2 += if gap <= ACTIVE_GAP { gap } else { 0.0 };
                run.1 = s;
            }
            _ => spans.push((s, s, 0.0)),
        }
    }
    spans
        .into_iter()
        .filter(|r| r.2 >= GROWTH_MIN_HOURS * 3600.0)
        .map(|(a, b, sec)| (((b.1 - a.1) as f64 / (sec / 3600.0)).round() as i64, sec / 3600.0))
        .collect()
}

/// Growth of the current run only, or 0.
pub fn growth_now(samples: &[(Timestamp, i64)]) -> i64 {
    let mut order = samples.to_vec();
    order.sort();
    let start = (1..order.len()).rev().find(|&i| (order[i].1 as f64) < order[i - 1].1 as f64 * COMPACTED);
    runs(&order[start.unwrap_or(0)..]).last().map_or(0, |r| r.0)
}

/// Sorted times -> the longest stretch that fits in the window.
fn in_window(times: &[Timestamp], seconds: f64) -> Vec<Timestamp> {
    let (mut best, mut start): (&[Timestamp], usize) = (&[], 0);
    for (end, &t) in times.iter().enumerate() {
        while secs(t, times[start]) > seconds {
            start += 1;
        }
        if end - start + 1 > best.len() {
            best = &times[start..=end];
        }
    }
    best.to_vec()
}

/// [(time, fingerprint, turn, label)] -> (label, times) for each failure that keeps coming back.
pub(crate) fn loops<T: Clone + Eq + Hash>(
    failures: &[(Timestamp, String, T, String)],
) -> Vec<(String, Vec<Timestamp>)> {
    let mut sigs: Vec<&String> = vec![];
    for f in failures {
        if !sigs.contains(&&f.1) {
            sigs.push(&f.1);
        }
    }
    let mut out = vec![];
    for sig in sigs {
        let rows: BTreeMap<Timestamp, &(Timestamp, String, T, String)> =
            failures.iter().filter(|f| f.1 == *sig).map(|f| (f.0, f)).collect();
        let times = in_window(&rows.keys().copied().collect::<Vec<_>>(), LOOP_WINDOW);
        let turns: HashSet<&T> = times.iter().map(|t| &rows[t].2).collect();
        if turns.len() >= LOOP_TURNS || times.len() >= LOOP_TOTAL {
            out.push((rows[times.last().unwrap()].3.clone(), times));
        }
    }
    out
}

fn loop_finding(agent: &str, (label, times): &(String, Vec<Timestamp>), mut extra: Value) -> Value {
    let history: Vec<String> = times[times.len().saturating_sub(3)..].iter().map(|t| at(*t)).collect();
    extra["count"] = json!(times.len());
    finding(
        "loop",
        Some(agent),
        format!(
            "{agent} may be going in circles: `{label}` failed {} times with similar output ({})",
            times.len(),
            history.join(", ")
        ),
        "Each try costs time and tokens".into(),
        "Have it try a different approach",
        extra,
    )
}

/// Every heavy job once, with its agent: a resumed session's log repeats the earlier rows.
fn unique_jobs(sessions: &[Session]) -> Vec<(&str, &Job)> {
    let mut seen: Vec<(&str, &Job)> = vec![];
    for s in sessions {
        for j in &s.jobs {
            if !seen.iter().any(|(_, k)| k.id == j.id) {
                seen.push((&s.agent, j));
            }
        }
    }
    seen
}

fn end(j: &Job) -> Timestamp {
    j.end.unwrap_or(j.start)
}

/// `d.setdefault(key, ...)` on an insertion-ordered list.
pub(crate) fn slot<K: PartialEq, V: Default>(list: &mut Vec<(K, V)>, key: K) -> &mut V {
    let i = list.iter().position(|(k, _)| *k == key).unwrap_or_else(|| {
        list.push((key, V::default()));
        list.len() - 1
    });
    &mut list[i].1
}

/// F5: context growth, idle wake-ups and one agent's share of the last hour. Returns the new columns per agent and
/// the tokens everyone used in the last hour.
fn context_findings(
    per: &[(&str, Vec<&Session>)],
    now: Option<Timestamp>,
    findings: &mut Vec<Value>,
) -> (Map<String, Value>, i64) {
    let hour_ago = now.map(|n| n - jiff::SignedDuration::from_hours(1));
    let in_hour = |ss: &Vec<&Session>| -> i64 {
        ss.iter().flat_map(|s| &s.samples).filter(|(t, _)| hour_ago.is_some_and(|h| *t >= h)).map(|x| x.1).sum()
    };
    let last_hour: Vec<(&str, i64)> = per.iter().map(|(n, ss)| (*n, in_hour(ss))).collect();
    let everyone: i64 = last_hour.iter().map(|x| x.1).sum();
    let mut agents = Map::new();
    for ((name, ss), (_, mine)) in per.iter().zip(&last_hour) {
        let idle = ss
            .iter()
            .flat_map(|s| &s.turns)
            .filter(|t| t.sender != HUMAN && t.channel != "subagent" && t.channel != "spawn" && !t.changed);
        let (idle_calls, idle_tokens) = idle.fold((0, 0), |(c, n), t| (c + t.calls, n + t.tokens));
        let total: i64 = ss.iter().map(|s| s.tokens).sum();
        let rate = ss.iter().flat_map(|s| runs(&s.samples)).map(|r| r.0).max().unwrap_or(0);
        let share = if everyone > 0 { json!((*mine as f64 / everyone as f64 * 1e4).round() / 1e4) } else { json!(0) };
        agents.insert(
            name.to_string(),
            json!({"growth_per_hour": rate, "idle_calls": idle_calls,
                                              "idle_tokens": idle_tokens, "share_last_hour": share}),
        );
        if rate >= GROWTH_FLAG {
            let (r, k) = (rate as f64, rate.div_euclid(1000));
            findings.push(finding(
                "growth",
                Some(name),
                format!("{name}: context grew {k}K tokens an hour"),
                format!(
                    "At that rate a 200K memory fills in about {:.0} min and a 1M memory in about {:.1} h, and \
                         every call re-reads it all",
                    200_000.0 / r * 60.0,
                    1_000_000.0 / r
                ),
                "Compact it at its next pause, or split the work",
                json!({"per_hour": rate}),
            ));
        }
        if total > 0 && idle_tokens >= IDLE_MIN_TOKENS && idle_tokens as f64 >= IDLE_SHARE * total as f64 {
            findings.push(finding(
                "idle",
                Some(name),
                format!(
                    "{name}: {:.1}M tokens ({:.0}% of its input) went on {idle_calls} calls in turns that changed \
                         nothing",
                    idle_tokens as f64 / 1e6,
                    100.0 * idle_tokens as f64 / total as f64
                ),
                "Other agents woke it, and it re-read its context without doing any work".into(),
                "Batch the notes it gets, or stop sending the routine ones",
                json!({"tokens": idle_tokens}),
            ));
        }
    }
    let hog = last_hour
        .iter()
        .fold(None, |b: Option<&(&str, i64)>, x| if b.is_some_and(|b| x.1 <= b.1) { b } else { Some(x) });
    if let Some((hog, n)) = hog
        && last_hour.iter().filter(|x| x.1 > 0).count() >= 2
        && everyone >= HOG_MIN_TOKENS
        && *n as f64 >= HOG_SHARE * everyone as f64
    {
        findings.push(finding(
            "share",
            Some(hog),
            format!("{hog}: {:.0}% of all input in the last hour", 100.0 * *n as f64 / everyone as f64),
            "One agent is spending most of what the team uses right now".into(),
            "Check it is on the work you want most, or give it a narrower task",
            json!({}),
        ));
    }
    (agents, everyone)
}

/// F6: heavy jobs (by start time) that overlapped, and full suites repeated within an hour. Returns the number of
/// overlaps, the most full runs in one hour, and the minutes of the costliest hour of them.
fn heavy_findings(jobs: &[(&str, &Job)], findings: &mut Vec<Value>) -> (usize, usize, f64) {
    let mut laps: Vec<(Timestamp, i64, String)> = vec![];
    for (i, (who, a)) in jobs.iter().enumerate() {
        for (other, b) in jobs[i + 1..].iter().take_while(|(_, b)| b.start < end(a)) {
            let seconds = secs(end(a).min(end(b)), b.start);
            if seconds >= OVERLAP_MIN {
                laps.push((b.start, seconds as i64, format!("{who}: {}; {other}: {}", a.runs[0].2, b.runs[0].2)));
            }
        }
    }
    if let Some(worst) = laps.iter().reduce(|w, o| if o.1 > w.1 { o } else { w }) {
        let n = laps.len();
        findings.push(finding(
            "overlap",
            None,
            format!(
                "Heavy jobs overlapped {n} time{}, the longest {} min at {} ({})",
                if n > 1 { "s" } else { "" },
                worst.1 / 60,
                at(worst.0),
                worst.2
            ),
            "They compete for the same CPU and memory, so both run slower".into(),
            "Have agents run heavy jobs one at a time",
            json!({"count": n, "longest_seconds": worst.1}),
        ));
    }
    let mut full: Vec<((&str, &str), Vec<&Job>)> = vec![];
    for (who, j) in jobs {
        for (_, _, label) in j.runs.iter().filter(|r| r.1) {
            slot(&mut full, (*who, label.as_str())).push(*j);
        }
    }
    let (mut worst_repeat, mut worst_minutes) = (0, 0f64);
    for ((who, label), runs) in &full {
        let cost: BTreeMap<Timestamp, f64> = runs.iter().map(|j| (j.start, secs(end(j), j.start))).collect();
        let most = in_window(&cost.keys().copied().collect::<Vec<_>>(), 3600.0);
        let seconds: f64 = most.iter().map(|t| cost[t]).sum();
        (worst_repeat, worst_minutes) = (worst_repeat.max(most.len()), worst_minutes.max(seconds / 60.0));
        if most.len() >= FULL_REPEATS && seconds >= REPEAT_MIN_SECONDS {
            findings.push(finding(
                "repeats",
                Some(who),
                format!("{who}: full suite ({label}) x{} in one hour, from {}", most.len(), at(most[0])),
                "A full run costs the most time and machine, and a narrow run usually answers the question".into(),
                "Have it run only the tests for what it changed, and the full suite once at the end",
                json!({"count": most.len()}),
            ));
        }
    }
    (laps.len(), worst_repeat, worst_minutes)
}

/// F7: the same failure coming back, review rounds, and fix cycles. Returns the number of failed commands, and the
/// most rounds and most cycles on one branch.
fn loop_findings(
    sessions: &[Session],
    per: &[(&str, Vec<&Session>)],
    jobs: &[(&str, &Job)],
    findings: &mut Vec<Value>,
) -> (usize, usize, i64) {
    let mut fail_total = 0;
    for (name, ss) in per {
        let rows: Vec<_> = ss.iter().flat_map(|s| s.failures.iter().cloned()).collect();
        fail_total += rows.len();
        findings.extend(loops(&rows).iter().map(|x| loop_finding(name, x, json!({}))));
    }
    type Round<'a> = (&'a str, &'a str, Option<&'a str>); // (sender, agent, branch)
    let mut round_times: Vec<(Round, Vec<Timestamp>)> = vec![];
    for s in sessions {
        for t in &s.turns {
            if let Some(ts) = t.ts
                && t.sender != HUMAN
                && format!("{} {}", t.sender, s.agent).to_lowercase().contains("review")
            {
                slot(&mut round_times, (&t.sender, &s.agent, t.branch.as_deref())).push(ts);
            }
        }
    }
    for (who, j) in jobs {
        slot(&mut round_times, ("", who, j.branch.as_deref()))
            .extend(j.runs.iter().filter(|r| r.0 == "review").map(|_| j.start));
    }
    // main holds many items, so only a burst of rounds there is one loop
    let rounds: Vec<_> = round_times
        .iter_mut()
        .map(|(k, v)| {
            v.sort();
            (*k, if is_main(k.2) { in_window(v, LOOP_WINDOW).len() } else { v.len() })
        })
        .collect();
    for ((sender, who, branch), n) in rounds.iter().filter(|r| r.1 > REVIEW_ROUNDS) {
        let with = if sender.is_empty() { String::new() } else { format!(" with {sender}") };
        findings.push(finding(
            "review",
            Some(who),
            format!("{who}: {n} review rounds on {}{with}", branch.filter(|b| !b.is_empty()).unwrap_or("main")),
            "Past this many rounds, reviews are rarely finding new problems".into(),
            "Decide what is good enough, or have a person settle it",
            json!({"count": n}),
        ));
    }
    let mut cycles: Vec<(&str, i64)> = vec![];
    for (b, n) in sessions.iter().flat_map(|s| &s.cycles.0) {
        *slot(&mut cycles, b.as_str()) += *n;
    }
    for (branch, n) in cycles.iter().filter(|c| c.1 > FIX_CYCLES) {
        findings.push(finding(
            "cycles",
            None,
            format!("{branch}: {n} fix cycles"),
            "One work item keeps coming back".into(),
            "Stop and look at the approach, or split the item",
            json!({"count": n}),
        ));
    }
    let most_rounds = rounds.iter().map(|r| r.1).max().unwrap_or(0);
    (fail_total, most_rounds, cycles.iter().map(|c| c.1).max().unwrap_or(0))
}

/// Sessions -> `{findings, agents: new columns per agent, detectors: each one's count and why it is quiet}`.
pub fn analyse(sessions: &[Session], now: Option<Timestamp>) -> Value {
    let mut findings: Vec<Value> = vec![];
    let mut per: Vec<(&str, Vec<&Session>)> = vec![];
    for s in sessions {
        slot(&mut per, &s.agent).push(s);
    }
    // in its agent's log a job starts when it asked for its turn
    let waits = crate::queue::waits();
    let jobs: Vec<(&str, Job)> = unique_jobs(sessions)
        .into_iter()
        .map(|(who, j)| {
            let turn = j.runs.iter().find_map(|r| crate::queue::turn_of(&waits, &j.id, &r.2, j.start));
            let turn = turn.unwrap_or(j.start);
            (who, Job { start: j.start.max(turn), ..j.clone() })
        })
        .collect();
    let mut jobs: Vec<(&str, &Job)> = jobs.iter().map(|(who, j)| (*who, j)).collect();
    jobs.sort_by_key(|(_, j)| j.start);
    let (agents, everyone) = context_findings(&per, now, &mut findings);
    let (overlaps, worst_repeat, worst_minutes) = heavy_findings(&jobs, &mut findings);
    let (fail_total, most_rounds, most_cycles) = loop_findings(sessions, &per, &jobs, &mut findings);

    let fired = |kind: &str| findings.iter().filter(|f| f["kind"] == kind).count();
    let most = |k: &str| agents.values().filter_map(|a| a[k].as_i64()).max().unwrap_or(0);
    let memory_full = crate::settings::threshold("memory_full");
    let detectors = [
        (
            "F5 growth",
            "growth",
            format!(
                "fastest {}K an hour in {} agents; flags at {}K here; live needs a known memory \
            size, {}K an hour and {} full within {} min",
                most("growth_per_hour").div_euclid(1000),
                agents.len(),
                GROWTH_FLAG / 1000,
                GROWTH_LIVE / 1000,
                percent(memory_full),
                FULL_SOON_MINUTES
            ),
        ),
        (
            "F5 idle",
            "idle",
            format!(
                "most by one agent {:.1}M; flags at {:.0}M and {} of its input",
                most("idle_tokens") as f64 / 1e6,
                IDLE_MIN_TOKENS as f64 / 1e6,
                percent(IDLE_SHARE)
            ),
        ),
        (
            "F5 share",
            "share",
            format!(
                "{:.1}M tokens in the last hour; flags one agent at {} of at least {:.0}M",
                everyone as f64 / 1e6,
                percent(HOG_SHARE),
                HOG_MIN_TOKENS as f64 / 1e6
            ),
        ),
        (
            "F6 overlap",
            "overlap",
            format!(
                "{} heavy jobs, {} overlaps of {OVERLAP_MIN} s or more; background jobs look \
            instant",
                jobs.len(),
                overlaps
            ),
        ),
        (
            "F6 repeats",
            "repeats",
            format!(
                "most full-suite runs in one hour {worst_repeat}, costliest {worst_minutes:.0} \
            min; flags at {FULL_REPEATS} runs and {} min together",
                REPEAT_MIN_SECONDS / 60.0
            ),
        ),
        (
            "F7 same failure",
            "loop",
            format!(
                "{fail_total} failed commands; flags at {LOOP_TURNS} turns or {LOOP_TOTAL} \
            times in {} h",
                LOOP_WINDOW / 3600.0
            ),
        ),
        (
            "F7 review rounds",
            "review",
            format!(
                "most on one branch {}; flags past {REVIEW_ROUNDS}; on main, within {} h",
                most_rounds,
                LOOP_WINDOW / 3600.0
            ),
        ),
        (
            "F7 fix cycles",
            "cycles",
            format!("most on one branch {most_cycles}; flags past {FIX_CYCLES}; main is not counted"),
        ),
    ];
    let detectors: Vec<Value> =
        detectors.iter().map(|(id, k, why)| json!({"id": id, "fired": fired(k), "reason": why})).collect();
    json!({"findings": findings, "agents": agents, "detectors": detectors})
}

/// What `status` and the fix cards show: only what is happening now, from each agent's log tail.
pub fn live_findings(agents: &[Agent], now: Timestamp) -> Vec<Value> {
    let mut out = vec![];
    let active: Vec<&Agent> = agents.iter().filter(|a| a.state != crate::status::EXITED).collect();
    let memory_full = crate::settings::threshold("memory_full"); // read once, not per agent
    for a in &active {
        let failures: Vec<_> =
            a.failures.iter().map(|f| (f.at, f.sig.clone(), f.turn_start, f.label.clone())).collect();
        // one that has stopped is not retrying: a message would only wake it
        let retrying = matches!(a.state.as_str(), crate::status::WORKING | crate::status::STUCK);
        for x in loops(&failures).iter().filter(|x| retrying && secs(now, *x.1.last().unwrap()) <= LOOP_LIVE) {
            let message = format!(
                "assieme: `{}` has failed {} times with similar output, and has not passed in between. If you have \
                 already changed your approach, carry on. If not, say what you have tried, then try a different one.",
                x.0,
                x.1.len()
            );
            out.push(loop_finding(
                &a.name,
                x,
                json!({"label": "Ask it to try another way", "message": message, "since": x.1[0].to_string()}),
            ));
        }
        let mut full: Vec<(&str, Vec<f64>)> = vec![];
        for h in a.heavy.iter().filter(|h| h.full && h.at >= now - jiff::SignedDuration::from_hours(1)) {
            slot(&mut full, h.label.as_str()).push(secs(a.heavy_end.get(&h.call_id).copied().unwrap_or(now), h.at));
        }
        for (label, times) in
            full.iter().filter(|(_, t)| t.len() >= FULL_REPEATS && t.iter().sum::<f64>() >= REPEAT_MIN_SECONDS)
        {
            let n = times.len();
            let hour = now - jiff::SignedDuration::from_hours(1);
            let first = a.heavy.iter().filter(|h| h.full && h.at >= hour && h.label == *label).map(|h| h.at).min();
            let first = first.unwrap_or(now);
            out.push(finding(
                "repeats",
                Some(&a.name),
                format!("{}: full suite ({label}) x{n} this hour", a.name),
                "A full run costs the most time and machine, and a narrow run usually answers the question".into(),
                "Have it run only the tests for what it changed",
                json!({"label": "Ask it to run fewer tests", "count": n, "since": first.to_string(), "message": format!("assieme: you have run the \
                       full suite {n} times this hour. From now on run a narrow run for the files you changed, and the \
                       full suite once before you finish.")}),
            ));
        }
        // a memory size only when the log proves it: Codex states it, and a Claude Code agent past 200K has 1M
        let known = if a.source == "codex" {
            a.context_limit.filter(|l| *l != 0)
        } else {
            (a.context > 200_000).then_some(1_000_000)
        };
        let rate = growth_now(&a.samples);
        let Some(known) = known.filter(|_| rate >= GROWTH_LIVE) else { continue };
        let minutes = (memory_full * known as f64 - a.context as f64) / rate as f64 * 60.0;
        if minutes <= FULL_SOON_MINUTES {
            let (share, k) = (percent(memory_full), known / 1000);
            let why = if minutes > 0.0 {
                format!("It reaches {share} of its {k}K memory in about {minutes:.0} min")
            } else {
                format!("It is already past {share} of its {k}K memory")
            };
            out.push(finding(
                "growth",
                Some(&a.name),
                format!("{}: context growing {}K tokens an hour", a.name, rate.div_euclid(1000)),
                format!("{why}, and every call re-reads it all"),
                "Compact it at its next pause",
                json!({"per_hour": rate}),
            ));
        }
    }
    let mut running: Vec<(Timestamp, &Agent, &crate::status::HeavyRun)> = active
        .iter()
        .flat_map(|a| {
            a.heavy
                .iter()
                .filter(|h| a.pending.iter().any(|(id, _)| *id == h.call_id))
                .filter(|_| !crate::queue::holds(&crate::status::session_id(a)))
                .map(move |h| (h.at, *a, h))
        })
        .collect();
    running.sort_by_key(|r| r.0);
    for pair in running.windows(2) {
        let ((_, first, one), (ts, a, other)) = (pair[0], pair[1]);
        let (first_label, label) = (&one.label, &other.label);
        // one that had its turn runs beside the other because the person or the setting lets it
        if !std::ptr::eq(a, first)
            && secs(now, ts) >= OVERLAP_MIN
            && !crate::queue::let_through(&crate::status::session_id(a))
        {
            out.push(finding("overlap", Some(&a.name), format!("{} ({first_label}) and {} ({label}) are both running heavy jobs", first.name, a.name),
                "They compete for the same CPU and memory, so both run slower".into(), "Have one wait for the other",
                json!({"label": "Ask it to wait", "since": ts.to_string(), "message": format!("assieme: {} is running a heavy job too. When yours \
                       ends, wait for it to finish before you start another.", first.name)})));
        }
    }
    out
}
