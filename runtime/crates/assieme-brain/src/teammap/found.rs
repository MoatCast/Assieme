//! Teams started outside Assieme: agents found running in a repository, grouped by its main checkout.
use super::*;

/// The found team an agent belongs to: the person's choice, else its repository (a worktree counts as the project it
/// was made from), else its folder.
pub fn group_of(a: &Agent, st_groups: &Map<String, Value>) -> String {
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
    if let Some(hit) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(cwd) {
        return hit.clone();
    }
    let asked = (!cwd.is_empty() && Path::new(cwd).is_dir())
        .then(|| {
            std::process::Command::new("git")
                .args(["-C", cwd, "rev-parse", "--path-format=absolute", "--git-common-dir"])
                .output()
                .ok()
        })
        .flatten()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .filter(|c| !c.as_os_str().is_empty());
    let got = match asked {
        Some(c) if c.file_name().is_some_and(|f| f == ".git") => c.parent().map(|p| p.to_string_lossy().into_owned()),
        Some(c) => Some(c.to_string_lossy().into_owned()),
        None => None,
    };
    let got = got.unwrap_or_else(|| cwd.to_string());
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(cwd.into(), got.clone());
    got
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
    let in_copy = |a: &Agent| a.cwd.as_deref().is_some_and(|c| c.contains("/.assieme/worktrees/"));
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
    out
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
