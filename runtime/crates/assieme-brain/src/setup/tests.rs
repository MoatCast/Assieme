use super::*;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn put(root: &Path, files: &[&str]) {
    for f in files {
        std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
        std::fs::write(root.join(f), format!("{f}\n")).unwrap();
    }
}

/// A save commits the listed files only, leaves secrets out, and a merge in progress changes nothing. Since 21 Dec it
/// saves on `assieme/start`: the person's branch, index and files stay as they are, and copies start from it.
#[test]
fn saving_a_folder_as_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let (root, p) = (dir.path().join("proj"), dir.path().join("proj").to_string_lossy().into_owned());
    put(&root, &["a.txt", "sub/b.txt", ".env", "node_modules/x.js", ".assieme/team.toml"]);
    let preview = folder_preview(&p).unwrap();
    assert_eq!(
        (&preview["files"], &preview["first"], &preview["left_out"]),
        (&json!(2), &json!(true), &json!([".env", "node_modules"]))
    );
    assert!(!root.join(".git").exists(), "a preview must not create a repository");
    let saved = |root: &Path| {
        (
            git(root, &["ls-tree", "-r", "--name-only", "assieme/start"]),
            git(root, &["log", "-1", "--format=%s", "assieme/start"]),
        )
    };
    // no saved version yet: the first one is only on assieme/start, and copies start from it
    assert_eq!(folder_save(&p).unwrap(), json!({"ok": true, "branch": "assieme/start"}));
    assert_eq!(saved(&root), ("a.txt\nsub/b.txt".into(), "First version, saved by Assieme".into()));
    assert!(git(&root, &["ls-files"]).is_empty(), "nothing staged on the person's branch");
    assert_eq!(crate::worktree::base(&p), "assieme/start");
    assert!(crate::worktree::check_repo(&p).is_ok());

    // a saved version and unsaved edits: assieme/start is that version plus the edits; main, the index and the files stay
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "mine"]);
    let head = git(&root, &["rev-parse", "HEAD"]);
    put(&root, &["new.txt"]);
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    git(&root, &["add", "a.txt"]); // the person's own staging stays
    let status = git(&root, &["status", "--porcelain"]);
    assert_eq!(folder_save(&p).unwrap(), json!({"ok": true, "branch": "assieme/start"}));
    assert_eq!(saved(&root), ("a.txt\nnew.txt\nsub/b.txt".into(), "Saved by Assieme before starting a team".into()));
    assert_eq!(git(&root, &["rev-parse", "assieme/start^"]), head);
    assert_eq!((git(&root, &["rev-parse", "HEAD"]), git(&root, &["status", "--porcelain"])), (head, status));
    assert_eq!(git(&root, &["show", "assieme/start:a.txt"]), "changed");
    assert_eq!(crate::worktree::base(&p), "assieme/start");
    // the person commits on: the older save no longer holds the current version
    git(&root, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "more"]);
    assert_eq!(crate::worktree::base(&p), "HEAD");

    std::fs::write(root.join(".git/MERGE_HEAD"), "0\n").unwrap();
    assert!(matches!(folder_save(&p), Err(SetupError::Unfinished(_))));
    assert!(matches!(folder_save("/"), Err(SetupError::TooLarge(_))));
}

/// A command that hangs is killed with its children at its timeout.
#[test]
fn a_hanging_command_is_killed() {
    let started = Instant::now();
    let mut sh = Command::new("sh");
    sh.args(["-c", "sleep 30 & wait"]);
    assert!(run(sh, None, Duration::from_millis(150)).unwrap().is_none());
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_finished_sign_in_says_what_went_wrong_only_in_the_tool_s_words() {
    assert_eq!(signin_words("Opening browser…\nLogin cancelled by user\n").0, "cancelled");
    assert_eq!(signin_words("Error: your plan does not include Claude Code. Upgrade at claude.ai\n").0, "no_plan");
    let (state, last) = signin_words("something broke\nexit status 2\n\n");
    assert_eq!((state, last.as_str()), ("failed", "exit status 2"));
}
