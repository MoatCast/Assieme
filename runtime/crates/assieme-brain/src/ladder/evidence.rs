//! The test-evidence check: were tests run on the edited files, on the tree the agent stopped on? A passing run means
//! "tests ran", never "done".
use super::events::{Event, Kind};
use crate::prelude::*;
use crate::worktree::git_env;
use std::ffi::OsStr;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Ran { passed: bool },
    NotRun,
    CannotTell,
}

pub const TEST_SAME_TREE: bool = true; // TEST_EVIDENCE: the run's tree hash must equal the stop's
pub const TEST_MUST_TOUCH_EDITED: bool = true; // TEST_EVIDENCE: the run must name an edited file or its folder

/// The turn ending at the last `Stop` in `events`: None if that turn edited no file.
pub fn verdict(events: &[Event]) -> Option<Verdict> {
    let stop = events.iter().rposition(|e| e.kind == Kind::Stop)?;
    let start = events[..stop].iter().rposition(|e| matches!(e.kind, Kind::Prompt { .. })).unwrap_or(0);
    let turn = &events[start..stop];
    let edited = turn.iter().rposition(|e| !e.edits.is_empty())?;
    let Some((run, test)) = turn[edited + 1..].iter().rev().find_map(|e| Some((e, e.test.as_ref()?))) else {
        return Some(Verdict::NotRun);
    };
    // without both hashes (offline) the order of events stands in for "same tree"
    let moved = matches!((&run.tree, &events[stop].tree), (Some(a), Some(b)) if a != b);
    if (TEST_MUST_TOUCH_EDITED && !test.touches_edited) || (TEST_SAME_TREE && moved) {
        return Some(Verdict::CannotTell);
    }
    Some(Verdict::Ran { passed: test.passed })
}

/// The working tree's content hash, from a copy of the real index, `git add -A` into it and `git write-tree`. The real
/// index is not touched, and the objects this writes go to a temporary folder that reads the repository's own, so none
/// land in the agent's `.git`.
pub fn tree_hash(cwd: &str) -> Option<String> {
    let line = |args: &[&str], env: &[(&str, &OsStr)]| {
        let out = git_env(cwd, args, env).ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let index = Path::new(cwd).join(line(&["rev-parse", "--git-path", "index"], &[])?);
    let objects = Path::new(cwd).join(line(&["rev-parse", "--git-path", "objects"], &[])?);
    let written_objects = tempfile::tempdir().ok()?;
    let copy = tempfile::NamedTempFile::new().ok()?;
    if index.exists() {
        std::fs::copy(&index, copy.path()).ok()?;
        // git trusts a file's cached entry by the index's own time, so the copy keeps it
        let written = std::fs::metadata(&index).and_then(|m| m.modified()).ok()?;
        std::fs::File::options().write(true).open(copy.path()).ok()?.set_modified(written).ok()?;
    }
    let env = [
        ("GIT_INDEX_FILE", copy.path().as_os_str()),
        ("GIT_OBJECT_DIRECTORY", written_objects.path().as_os_str()),
        ("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects.as_os_str()),
    ];
    line(&["add", "-A"], &env)?;
    line(&["write-tree"], &env)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::events::TestRun;

    fn event(kind: Kind) -> Event {
        Event::new(Timestamp::UNIX_EPOCH, kind)
    }
    fn prompt() -> Event {
        event(Kind::Prompt { person: true })
    }
    fn edit() -> Event {
        Event { edits: vec!["src/foo.rs".into()], ..event(Kind::Call) }
    }
    fn test(passed: bool, touches_edited: bool) -> Event {
        Event { test: Some(TestRun { passed, touches_edited }), ..event(Kind::Call) }
    }
    fn stop() -> Event {
        event(Kind::Stop)
    }
    fn on_tree(e: Event, tree: &str) -> Event {
        Event { tree: Some(tree.into()), ..e }
    }

    #[test]
    fn edit_then_passing_test_naming_it_ran() {
        assert_eq!(verdict(&[prompt(), edit(), test(true, true), stop()]), Some(Verdict::Ran { passed: true }));
        assert_eq!(verdict(&[prompt(), edit(), test(false, true), stop()]), Some(Verdict::Ran { passed: false }));
    }

    #[test]
    fn edit_after_the_test_is_not_run() {
        assert_eq!(verdict(&[prompt(), edit(), test(true, true), edit(), stop()]), Some(Verdict::NotRun));
        assert_eq!(verdict(&[prompt(), edit(), stop()]), Some(Verdict::NotRun));
    }

    #[test]
    fn test_not_touching_edits_cannot_tell() {
        assert_eq!(verdict(&[prompt(), edit(), test(true, false), stop()]), Some(Verdict::CannotTell));
    }

    #[test]
    fn different_tree_hashes_cannot_tell() {
        let turn = |at_test, at_stop| [edit(), on_tree(test(true, true), at_test), on_tree(stop(), at_stop)];
        assert_eq!(verdict(&turn("a", "b")), Some(Verdict::CannotTell));
        assert_eq!(verdict(&turn("a", "a")), Some(Verdict::Ran { passed: true }));
    }

    #[test]
    fn turn_without_edits_has_no_verdict() {
        assert_eq!(verdict(&[prompt(), edit(), stop(), prompt(), test(true, true), stop()]), None);
        assert_eq!(verdict(&[prompt(), edit()]), None); // no stop yet
    }

    fn git(dir: &str, args: &[&str]) {
        let out = git_env(dir, args, &[("GIT_CONFIG_GLOBAL", OsStr::new("/dev/null"))]).unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn tree_hash_changes_with_content_and_leaves_index_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_str().unwrap();
        git(dir, &["init", "-q"]);
        git(dir, &["config", "user.name", "Test"]);
        git(dir, &["config", "user.email", "test@example.test"]);
        std::fs::write(tmp.path().join("a.txt"), "one").unwrap();
        git(dir, &["add", "a.txt"]);
        git(dir, &["commit", "-qm", "a"]);
        let index = std::fs::read(tmp.path().join(".git/index")).unwrap();
        let h1 = tree_hash(dir).unwrap();
        // the same size, within the same second as the index: the hardest change to see
        std::fs::write(tmp.path().join("a.txt"), "two").unwrap();
        let h2 = tree_hash(dir).unwrap();
        std::fs::write(tmp.path().join("b.txt"), "new").unwrap();
        let h3 = tree_hash(dir).unwrap();
        assert_ne!(h1, h2);
        assert_ne!(h2, h3);
        assert_eq!(index, std::fs::read(tmp.path().join(".git/index")).unwrap());
    }

    #[test]
    fn tree_hash_writes_no_object_into_the_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_str().unwrap();
        git(dir, &["init", "-q"]);
        git(dir, &["config", "user.name", "Test"]);
        git(dir, &["config", "user.email", "test@example.test"]);
        std::fs::write(tmp.path().join("a.txt"), "one").unwrap();
        git(dir, &["add", "a.txt"]);
        git(dir, &["commit", "-qm", "a"]);
        let objects = || {
            let out = git_env(dir, &["count-objects", "-v"], &[]).unwrap();
            String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or_default().to_string()
        };
        let before = objects();
        std::fs::write(tmp.path().join("a.txt"), "changed").unwrap();
        std::fs::write(tmp.path().join("untracked.txt"), "new").unwrap();
        let hash = tree_hash(dir).unwrap();
        assert_eq!(before, objects());
        // the same tree a real `git add -A` gives
        git(dir, &["add", "-A"]);
        let out = git_env(dir, &["write-tree"], &[]).unwrap();
        assert_eq!(hash, String::from_utf8_lossy(&out.stdout).trim());
    }

    #[test]
    fn no_repo_cannot_tell() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(tree_hash(tmp.path().to_str().unwrap()), None);
        assert_eq!(tree_hash("/no/such/folder"), None);
    }

    #[test]
    fn a_repo_without_an_index_cannot_tell() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_str().unwrap();
        git(dir, &["init", "-q"]);
        assert_eq!(tree_hash(dir), None);
    }
}
