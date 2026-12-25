//! Agents that wait for a sign-in or for Docker (21 Dec): saved with their team but not started, and started by the
//! brain's tick, also while the app is closed, once their condition holds. Nothing repeats while they wait: no
//! notification, no retry of a failed start. An agent removed from its team meanwhile never starts.
use super::*;

pub(super) const FILE: &str = "waiting.json";

/// `[{role, for}]` of the team in `folder`; `for` is `{kind: "signin", agent}` or `{kind: "docker"}`.
pub fn waiting(folder: &Path) -> Vec<Value> {
    std::fs::read_to_string(folder.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok())
        .unwrap_or_default()
}

pub(super) fn save_waiting(folder: &Path, rows: &[Value]) -> Result<(), BrainError> {
    let file = folder.join(FILE);
    let done = if rows.is_empty() {
        std::fs::remove_file(&file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    } else {
        std::fs::write(&file, serde_json::to_string(rows).unwrap_or_default())
    };
    done.map_err(|e| BrainError::new(e.to_string()))
}

/// What a waiting agent's row says, and the Activity line once it starts.
pub fn waits_for(w: &Value) -> (String, String) {
    match w["kind"].as_str() {
        Some("docker") => {
            ("Starts once Docker is running and its container is built".into(), "Its container is ready now.".into())
        }
        _ => {
            let name = launch::name_of(w["agent"].as_str().unwrap_or(""));
            (format!("Starts once {name} is signed in"), format!("{name} is signed in now."))
        }
    }
}

/// Whether `w` holds now for an agent of kind `agent`: its sign-in, or a container ready to run.
pub fn met(w: &Value, agent: &str) -> bool {
    match w["kind"].as_str() {
        Some("signin") => crate::setup::signed_in_now(w["agent"].as_str().unwrap_or(agent)),
        Some("docker") => d2::container_problem(agent).is_none(),
        _ => false,
    }
}

impl Starter {
    /// The brain's tick: each waiting agent of a running team whose condition `met` now holds starts, once. Returns
    /// the agents started, as "team/role".
    pub fn start_waiting(&self, met: &dyn Fn(&Value, &str) -> bool) -> Vec<String> {
        let mut out = vec![];
        let Ok(dirs) = std::fs::read_dir(&self.teams) else { return out };
        for folder in dirs.flatten().map(|d| d.path()).filter(|f| f.join(FILE).is_file()) {
            let Ok(tm) = preset::load(&folder, true) else { continue };
            let live = self
                .rt
                .list(&BTreeMap::from([(team::TEAM.to_string(), tm.name.clone())]), false)
                .unwrap_or_default()
                .iter()
                .any(|r| r["state"] == "live");
            if !live {
                continue; // a stopped team starts nobody; Start again brings its agents back
            }
            let mut left = vec![];
            for w in waiting(&folder) {
                let role = w["role"].as_str().unwrap_or("");
                let Some(r) = tm.roles.iter().find(|r| r.name == role) else { continue }; // removed: forgotten
                if !met(&w["for"], &r.agent) {
                    left.push(w);
                    continue;
                }
                // started once: a start that fails shows on its row, like any other, and is not tried again
                let got = worktree::ensure(&tm, r).map_err(|e| BrainError::new(e.to_string())).and_then(|_| {
                    team::start(&tm, bring_back::goal(&tm, r).as_deref(), &self.rt, &|_| true, Some(role))
                });
                let ok = got.as_ref().is_ok_and(|s| s.iter().any(|s| !matches!(s.state.as_str(), "exited" | "failed")));
                crate::live::record(crate::live::Record {
                    action: "start_waiting",
                    agent: role,
                    reason: &waits_for(&w["for"]).1,
                    failed: !ok,
                    detail: &got.err().map(|e| e.message).unwrap_or_default(),
                    team: Some(&tm.name),
                    by: "assieme",
                    ..Default::default()
                });
                out.push(format!("{}/{role}", tm.name));
            }
            let _ = save_waiting(&folder, &left);
        }
        out
    }
}
