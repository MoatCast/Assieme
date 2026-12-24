//! The steps of a merge that commits the person's own edits first: which one runs now, and a stop before the commit.
use super::*;
use std::sync::{MutexGuard, TryLockError};
use std::time::Instant;

/// `step`: `checks` while the project's own hooks can stop the commit, `commit` without such hooks, `merge` once the
/// commit is there; None before git starts, while the merge may still wait for another one to end.
pub(super) struct Now {
    step: Option<&'static str>,
    at: Instant,
    /// The checkout, the commits to look among, and the message of the one that takes the edits in `files`.
    commit: [String; 3],
    files: Vec<String>,
    stop: bool,
    changed: Vec<String>,
    ended: bool,
}

impl Now {
    fn go(&mut self, step: &'static str) {
        (self.step, self.at) = (Some(step), Instant::now());
    }

    /// git runs the hooks and the commit as one command, and a hook after the commit can hold it up: git's log says
    /// whether the commit is there.
    fn look(&mut self) {
        let [checkout, since, message] = &self.commit;
        if matches!(self.step, Some("checks" | "commit"))
            && ours(checkout, &made(checkout, since), message, &self.files).is_some()
        {
            self.go("merge");
        }
    }
}

/// One merge while it runs. It is taken off the list however the merge ends.
pub(super) struct Steps {
    state: Arc<Mutex<State>>,
    key: (String, String),
    now: Arc<Mutex<Now>>,
}

impl Drop for Steps {
    fn drop(&mut self) {
        lock(&self.state).merging.remove(&self.key);
        lock(&self.now).ended = true;
    }
}

fn stopped(changed: &[String]) -> ReviewError {
    let more = if changed.is_empty() { String::new() } else { format!(" Changed: {}.", changed.join(", ")) };
    err(format!("The merge was stopped before your edits were committed.{more}"))
}

impl Steps {
    /// Waits until no other merge runs, or for a stop.
    pub(super) fn turn<'a>(&self, one_at_a_time: &'a Mutex<()>) -> Result<MutexGuard<'a, ()>, ReviewError> {
        loop {
            match one_at_a_time.try_lock() {
                Ok(turn) => return Ok(turn),
                Err(TryLockError::Poisoned(e)) => return Ok(e.into_inner()),
                Err(TryLockError::WouldBlock) if lock(&self.now).stop => return Err(stopped(&[])),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }

    /// Right before the edits are committed on what `checkout` has now.
    pub(super) fn committing(&self, checkout: &str, message: &str, files: &[String]) -> Result<(), ReviewError> {
        let mut now = lock(&self.now);
        if now.stop {
            return Err(stopped(&[]));
        }
        let since = format!("{}..HEAD", git(checkout, &["rev-parse", "HEAD"]).out.trim());
        now.commit = [checkout.into(), since, message.into()];
        now.files = files.to_vec();
        now.go(if has_checks(checkout) { "checks" } else { "commit" });
        Ok(())
    }

    /// Whether to end the commit now: it was asked for, and the commit is not there yet.
    pub(super) fn ends(&self) -> bool {
        let mut now = lock(&self.now);
        if now.stop {
            now.look();
        }
        now.stop && now.step != Some("merge")
    }

    /// The refusal when the commit failed because of a stop, with the files a check had changed by then.
    pub(super) fn ended(&self, changed: &[String]) -> Option<ReviewError> {
        let mut now = lock(&self.now);
        now.changed = changed.to_vec();
        now.stop.then(|| stopped(changed))
    }

    /// The edits are committed, or there were none any more: from here on a stop is refused.
    pub(super) fn merging(&self) -> Result<(), ReviewError> {
        let mut now = lock(&self.now);
        if now.stop && now.step.is_none() {
            return Err(stopped(&[]));
        }
        if now.step != Some("merge") {
            now.go("merge");
        }
        Ok(())
    }
}

impl Review {
    /// From before the merge waits for its turn: a stop then counts as well.
    pub(super) fn begin_steps(&self, team: &str, role: &str) -> Result<Steps, ReviewError> {
        let key = (team.to_string(), role.to_string());
        let mut st = lock(&self.state);
        if st.merging.contains_key(&key) {
            return Err(err(format!("Assieme is already merging {role}'s work.")));
        }
        let now = Now {
            step: None,
            at: Instant::now(),
            commit: Default::default(),
            files: vec![],
            stop: false,
            changed: vec![],
            ended: false,
        };
        let now = Arc::new(Mutex::new(now));
        st.merging.insert(key.clone(), now.clone());
        Ok(Steps { state: self.state.clone(), key, now })
    }

    fn merging_now(&self, team: &str, role: &str) -> Option<Arc<Mutex<Now>>> {
        lock(&self.state).merging.get(&(team.to_string(), role.to_string())).cloned()
    }

    /// `review.merge_step`: where a merge that commits the person's edits is, and for how many seconds; Null when none
    /// runs. In seconds, as the clock of a connected machine can differ from this one's.
    pub fn merge_step(&self, team: &str, role: &str) -> Result<Value, ReviewError> {
        let Some(now) = self.merging_now(team, role) else { return Ok(Value::Null) };
        let mut now = lock(&now);
        now.look();
        Ok(json!({"step": now.step, "seconds": now.at.elapsed().as_secs()}))
    }

    /// `review.merge_stop`: ends the merge before the person's edits are committed, and answers once it has: `changed`
    /// are the listed files a check had changed by then. Refused after the commit; the merge then goes on.
    pub fn merge_stop(&self, team: &str, role: &str) -> Result<Value, ReviewError> {
        let none = || err(format!("No merge of {role} is waiting for your project's checks."));
        let now = self.merging_now(team, role).ok_or_else(none)?;
        {
            let mut now = lock(&now);
            now.look();
            now.stop = now.step != Some("merge");
        }
        let until = Instant::now() + Duration::from_secs(15);
        while Instant::now() < until {
            let now = lock(&now);
            match (now.step, now.ended) {
                (Some("merge"), _) => return Err(err("Your edits are committed, so the merge goes on.")),
                (_, true) => return Ok(json!({"changed": now.changed})),
                _ => drop(now),
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(err("Your project's checks have not ended yet. Try again in a moment."))
    }
}
