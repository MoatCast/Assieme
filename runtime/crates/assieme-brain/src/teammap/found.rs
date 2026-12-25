//! Teams started outside Assieme: agents found running in a repository, grouped by its main checkout.
use super::*;
use crate::util::lock;

/// The found team an agent belongs to: the person's choice, else its repository (a worktree counts as the project it
/// was made from), else its folder.
fn group_of(a: &Agent, st_groups: &Map<String, Value>) -> String {
    if let Some(chosen) =
        real(a.cwd.as_deref()).and_then(|c| st_groups.get(&c)).and_then(Value::as_str).filter(|c| !c.is_empty())
    {
        return chosen.into();
    }
    let cwd = a.cwd.as_deref().unwrap_or("").trim_end_matches('/');
    // the worktree of a team that's no longer running
    let cwd = cwd.split("/.assieme/worktrees/").next().unwrap_or(cwd);
    let repo = repository(cwd);
    Path::new(&repo).file_name().map_or("Other folders".into(), |f| f.to_string_lossy().into())
}

/// The main checkout of the repository a folder is in; the folder itself outside git. Asked once per folder: the
/// team view polls every few seconds. shortcut: a folder that later moves into another repository keeps its first
/// answer until the brain restarts.
pub(super) fn repository(cwd: &str) -> String {
    static KNOWN: LazyLock<Mutex<BTreeMap<String, String>>> = LazyLock::new(Mutex::default);
    if let Some(hit) = lock(&KNOWN).get(cwd) {
        return hit.clone();
    }
    if asks_first(Some(cwd)) {
        // The folder itself until git has answered, which can take as long as the person does.
        lock(&KNOWN).insert(cwd.into(), cwd.into());
        let folder = cwd.to_string();
        std::thread::spawn(move || {
            let got = ask_git(&folder);
            lock(&KNOWN).insert(folder, got);
        });
        return cwd.into();
    }
    let got = ask_git(cwd);
    lock(&KNOWN).insert(cwd.into(), got.clone());
    got
}

fn ask_git(cwd: &str) -> String {
    let asked = (!cwd.is_empty() && Path::new(cwd).is_dir())
        .then(|| {
            std::process::Command::new("git")
                .args(["-C", cwd, "rev-parse", "--path-format=absolute", "--git-common-dir"])
                .output()
                .ok()
        })
        .flatten()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|c| !c.is_empty());
    asked.map_or_else(|| cwd.to_string(), |c| crate::worktree::checkout_of(&c).unwrap_or(c))
}

/// In the brain, the folders Assieme's terminals run in. None on the command line, which has its terminal's access.
static OURS: Mutex<Option<BTreeSet<String>>> = Mutex::new(None);

/// From here on, `asks_first` holds: the brain calls it before it reads any log.
pub fn guard_folders() {
    lock(&OURS).get_or_insert_default();
}

/// The folders of these terminal rows are Assieme's own.
pub fn note_folders(rows: &[Value]) {
    if let Some(ours) = lock(&OURS).as_mut() {
        *ours = rows.iter().filter_map(|r| r["cwd"].as_str().map(String::from)).collect();
    }
}

/// Whether reading this folder can make macOS ask the person for access, which holds the read until they answer: it is
/// in Documents, Desktop or Downloads, and no agent Assieme started works there. Looking a path up never asks.
pub fn asks_first(cwd: Option<&str>) -> bool {
    let (Some(cwd), Some(ours)) = (cwd, &*lock(&OURS)) else { return false };
    let (path, home) = (Path::new(cwd), PathBuf::from(crate::rules::home()));
    ["Documents", "Desktop", "Downloads"].iter().any(|d| path.starts_with(home.join(d)))
        && !cwd.contains("/.assieme/worktrees/")
        && !ours.iter().any(|o| path.starts_with(o))
}

/// Suggested answers run the person's own agent in a folder of ours: that session isn't one of their agents.
pub fn is_own_session(a: &Agent) -> bool {
    is_own_cwd(a.cwd.as_deref())
}

pub fn is_own_cwd(cwd: Option<&str>) -> bool {
    real(cwd) == real(crate::answers::default_workdir().to_str())
}

/// The folders Assieme's own agents work in: running terminals', and those of terminals that ended within the time
/// a closed session still reads as open (`EXIT_GRACE`). Without the second, a read-only agent, which works in the
/// project folder itself, shows as an agent started outside Assieme for a while after its team stops.
pub fn assieme_cwds(rows: &[Value], now_ms: u64) -> BTreeSet<String> {
    let grace_ms = (status::EXIT_GRACE * 1000.0) as u64 + 60_000;
    rows.iter()
        .filter(|r| {
            r["state"] == "live" || r["finished_ms"].as_u64().is_some_and(|f| now_ms.saturating_sub(f) <= grace_ms)
        })
        .filter_map(|r| r["cwd"].as_str().map(String::from))
        .collect()
}

/// Teams of agents started outside Assieme, in the order they first appear. Closed sessions don't make a team.
pub fn found_groups(
    agents: &[Agent],
    st_groups: &Map<String, Value>,
    taken_cwds: &BTreeSet<String>,
) -> Vec<(String, Vec<Agent>)> {
    let taken: BTreeSet<String> = taken_cwds.iter().filter_map(|c| real(Some(c))).collect();
    let mut out: Vec<(String, Vec<Agent>)> = vec![];
    // An agent in one of Assieme's own copies is a team's, even after its terminal stopped (a merge, say).
    // The log of one just brought in still names its old folder: Claude Code keeps it under the copy's.
    let in_copy = |a: &Agent| {
        a.cwd.as_deref().is_some_and(|c| c.contains("/.assieme/worktrees/"))
            || a.path.to_string_lossy().contains("--assieme-worktrees-")
    };
    for a in agents.iter().filter(|a| {
        a.state != status::EXITED
            && !real(a.cwd.as_deref()).is_some_and(|c| taken.contains(&c))
            && !is_own_session(a)
            && !in_copy(a)
    }) {
        let g = group_of(a, st_groups);
        match out.iter_mut().find(|x| x.0 == g) {
            Some(x) => x.1.push(a.clone()),
            None => out.push((g, vec![a.clone()])),
        }
    }
    // Two sessions in one folder have the same name: every one but the first gets a number, so each has its own row.
    for (_, group) in &mut out {
        let mut taken: BTreeSet<String> = BTreeSet::new();
        for a in group {
            let (own, mut n) = (a.name.clone(), 2);
            while !taken.insert(a.name.clone()) {
                a.name = format!("{own}-{n}");
                n += 1;
            }
        }
    }
    out
}

/// The last steps of a log as a terminal would show them: what was asked, what the agent said and the calls it made.
pub(super) fn screen(steps: &[crate::ladder::window::Step]) -> String {
    use crate::ladder::window::What;
    let line = |s: &crate::ladder::window::Step| match s.what {
        What::Prompt => s.line.split_once(": ").map(|(_, said)| format!("> {said}")),
        What::Say => s.line.split_once(": ").map(|(_, said)| said.to_string()),
        What::Call { .. } => Some(format!("• {}", s.line)),
        What::Error { .. } | What::Limit => Some(s.line.clone()),
        _ => None, // results, notes and the turn's end
    };
    let mut last: Vec<String> = steps.iter().rev().filter_map(line).take(40).collect();
    last.reverse();
    last.join("\n")
}

/// Agents started outside Assieme, in the shape of the core's rows. They can only be watched.
pub(super) fn found_rows(name: &str, agents: &[Agent]) -> Vec<Value> {
    agents
        .iter()
        .map(|a| json!({"address": format!("log:{}", a.name), "state": if a.state == "exited" { "finished" } else { "live" },
                        "status": null, "cwd": a.cwd, "created_ms": 0, "argv": [if a.source == "codex" { "codex" } else { "claude" }],
                        "labels": {team::TEAM: name, team::ROLE: a.name}}))
        .collect()
}
