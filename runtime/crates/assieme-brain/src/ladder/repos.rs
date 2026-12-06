//! Repositories as the ladder names them: a salted id of the main working tree, so no path is kept, and each one's
//! normal tokens per step, for the repository token CUSUM and the difficulty rating.

use crate::model::parse_ts;
use crate::prelude::Timestamp;
use crate::worktree::git_env;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, HashMap};
use std::fs::Permissions;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

/// Steps before a repository's normal is used.
pub const REPO_WARMUP: u64 = 50;
/// Weight of a new step once past 1,000 steps.
pub const REPO_EWMA: f64 = 1.0 / 1000.0;

/// `cwd` without the worktree folder a Claude Code or Assieme worktree sits in: it is often deleted before its log is
/// replayed (and a container role's is a clone of its own), so live and offline both start from the project.
pub fn cut(cwd: &str) -> &str {
    let cut = ["/.claude/worktrees/", "/.assieme/worktrees/"].iter().filter_map(|m| cwd.find(m)).min();
    cut.map_or(cwd, |i| &cwd[..i])
}

/// The main working tree `git` finds for `cwd` (every worktree of a project gives the same one), if it finds one.
pub fn git_root(cwd: &str) -> Option<String> {
    let common = git_env(cut(cwd), &["rev-parse", "--path-format=absolute", "--git-common-dir"], &[])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    // shortcut: a bare repository has no working tree above it, so it keeps `cwd`
    common.as_deref().and_then(|c| c.strip_suffix("/.git")).map(str::to_string)
}

/// The main working tree of `cwd`, else `cwd` itself.
pub fn root(cwd: &str) -> String {
    git_root(cwd).unwrap_or_else(|| cut(cwd).to_string())
}

/// sha1(salt ++ root), first 16 hex characters.
pub fn repo_id(root: &str, salt: &[u8]) -> String {
    let digest = Sha1::new().chain_update(salt).chain_update(root.as_bytes()).finalize();
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Salts that could not be written, by folder: one per process, so agents do not split a repository's normal.
static UNWRITTEN: LazyLock<Mutex<HashMap<PathBuf, Vec<u8>>>> = LazyLock::new(Mutex::default);

/// The salt in `dir/repo-salt`, created once as a v4 UUID's 16 bytes, file mode 0600. A file of any other length is
/// damaged and is replaced. If it cannot be written the salt still serves this process.
pub fn salt(dir: &Path) -> Vec<u8> {
    let file = dir.join("repo-salt");
    if let Ok(bytes) = std::fs::read(&file)
        && bytes.len() == 16
    {
        return bytes;
    }
    let mut unwritten = UNWRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(kept) = unwritten.get(dir) {
        return kept.clone();
    }
    let fresh = uuid::Uuid::new_v4().as_bytes().to_vec();
    let _ = std::fs::create_dir_all(dir);
    let written = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&file).and_then(
        |mut f| {
            f.write_all(&fresh)?;
            // `mode` applies only on create: a damaged file keeps its old mode otherwise
            f.set_permissions(Permissions::from_mode(0o600))
        },
    );
    if written.is_err() {
        unwritten.insert(dir.to_path_buf(), fresh.clone());
    }
    fresh
}

/// A repository's running mean of tokens per step.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Normal {
    pub mean: f64,
    pub steps: u64,
    /// When the newest folded step closed: a step closed by then was folded already (a brain restart, or an agent
    /// seen again, reads its history again).
    pub last: Option<Timestamp>,
}

impl Normal {
    /// A plain mean at first, then an exponential one that weights a new step at least `REPO_EWMA`.
    pub fn fold(&mut self, tokens: i64) {
        self.steps += 1;
        let weight = (1.0 / self.steps as f64).max(REPO_EWMA);
        self.mean += (tokens as f64 - self.mean) * weight;
    }

    /// The mean once `REPO_WARMUP` steps have been seen.
    pub fn usable(&self) -> Option<f64> {
        (self.steps >= REPO_WARMUP).then_some(self.mean)
    }
}

/// Every known repository's normal, by repository id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Normals(pub BTreeMap<String, Normal>);

impl Normals {
    /// A missing or damaged file gives none.
    pub fn load(file: &Path) -> Normals {
        let data = crate::quiet::read_json(file, json!({}));
        let Some(map) = data.as_object() else { return Normals::default() };
        let entry = |v: &Value| {
            let last = v.get("last").and_then(parse_ts);
            Some(Normal { mean: v.get("mean")?.as_f64()?, steps: v.get("steps")?.as_u64()?, last })
        };
        Normals(map.iter().filter_map(|(id, v)| Some((id.clone(), entry(v)?))).collect())
    }

    /// False when it could not be written; never fatal.
    pub fn save(&self, file: &Path) -> bool {
        let entry = |n: &Normal| json!({"mean": n.mean, "steps": n.steps, "last": n.last.map(|t| t.to_string())});
        let map = self.0.iter().map(|(id, n)| (id.clone(), entry(n))).collect();
        crate::quiet::write_json(file, &Value::Object(map)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn git(dir: &str, args: &[&str]) {
        let out = git_env(dir, args, &[("GIT_CONFIG_GLOBAL", OsStr::new("/dev/null"))]).unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn every_worktree_of_a_repository_has_one_root() {
        let tmp = tempfile::tempdir().unwrap();
        let main = tmp.path().join("main");
        std::fs::create_dir(&main).unwrap();
        let (main, linked) = (main.to_str().unwrap(), tmp.path().join("linked"));
        git(main, &["init", "-q"]);
        git(main, &["config", "user.name", "Test"]);
        git(main, &["config", "user.email", "test@example.test"]);
        git(main, &["commit", "-q", "--allow-empty", "-m", "a"]);
        git(main, &["worktree", "add", "-q", linked.to_str().unwrap()]);
        let one = root(main);
        assert_eq!(one, root(linked.to_str().unwrap()));
        assert!(one.ends_with("/main"), "{one}");
    }

    #[test]
    fn a_folder_outside_git_is_its_own_repository() {
        assert_eq!(root("/no/such/folder"), "/no/such/folder");
    }

    #[test]
    fn a_deleted_worktree_is_its_project() {
        assert_eq!(root("/no/such/proj/.claude/worktrees/x/sub"), "/no/such/proj");
        assert_eq!(root("/no/such/proj/.claude/worktrees/x"), "/no/such/proj");
        assert_eq!(root("/no/such/proj/.assieme/worktrees/builder/src"), "/no/such/proj");
    }

    #[test]
    fn the_salt_is_made_once_and_kept_private() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (salt(tmp.path()), salt(tmp.path()));
        assert_eq!((a.len(), &a), (16, &b));
        let mode = std::fs::metadata(tmp.path().join("repo-salt")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_damaged_salt_is_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("repo-salt");
        std::fs::write(&file, b"short").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let fresh = salt(tmp.path());
        assert_eq!(fresh.len(), 16);
        assert_eq!(fresh, std::fs::read(&file).unwrap());
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_salt_that_cannot_be_written_holds_for_the_process() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("file"), b"").unwrap();
        let dir = tmp.path().join("file/state"); // under a file: never created
        assert_eq!(salt(&dir), salt(&dir));
    }

    #[test]
    fn ids_differ_by_salt() {
        let (a, b) = (repo_id("/x", b"one"), repo_id("/x", b"two"));
        assert_ne!(a, b);
        assert_eq!(a.len(), 16);
        assert_eq!(a, repo_id("/x", b"one"));
    }

    #[test]
    fn the_normal_is_a_mean_then_a_weighted_one() {
        let mut n = Normal::default();
        for _ in 0..10 {
            n.fold(100);
        }
        assert_eq!((n.mean, n.usable()), (100.0, None));
        for _ in 0..40 {
            n.fold(100);
        }
        assert_eq!(n.usable(), Some(100.0));
        n.steps = 1999; // the next step is the 2,000th: past 1,000 the weight stays 1/1000
        n.fold(2100);
        assert!((n.mean - 102.0).abs() < 1e-9, "{}", n.mean);
    }

    #[test]
    fn normals_survive_a_save_and_load() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sub/normals.json");
        let last = Some(Timestamp::from_second(1_000).unwrap());
        let normals = Normals(BTreeMap::from([
            ("abc".to_string(), Normal { mean: 12.5, steps: 7, last }),
            ("def".to_string(), Normal { mean: 3.0, steps: 1, last: None }),
        ]));
        assert!(normals.save(&file));
        assert_eq!(Normals::load(&file), normals);
        std::fs::write(&file, r#"{"abc": {"mean": 12.5, "steps": 7}}"#).unwrap(); // written before `last`
        assert_eq!(Normals::load(&file).0["abc"], Normal { mean: 12.5, steps: 7, last: None });
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(Normals::load(&file), Normals::default());
        assert_eq!(Normals::load(&tmp.path().join("missing")), Normals::default());
    }
}
