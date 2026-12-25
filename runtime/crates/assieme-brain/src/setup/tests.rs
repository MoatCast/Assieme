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

/// A project with one commit that holds `files`; then each is edited, and a private file and a built one are made.
fn saved_project(files: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("proj");
    put(&root, files);
    git(&root, &["init", "-q"]);
    git(&root, &["add", "-A"]);
    git(&root, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "first"]);
    for f in files {
        std::fs::write(root.join(f), "edited\n").unwrap();
    }
    put(&root, &[".env", "node_modules/x"]);
    (dir, root)
}

#[test]
fn unsaved_files_can_be_left_out_one_by_one_or_together() {
    let (_dir, root) = saved_project(&["a.txt", "b.txt"]);
    let p = root.to_str().unwrap();
    assert_eq!(folder_preview(p).unwrap()["private"], json!([".env"]));
    let changed = |r: &Path| git(r, &["diff", "--name-only", "HEAD", "assieme/start"]);
    folder_save(p).unwrap(); // also hides .env and node_modules from git, as today
    let status = git(&root, &["status", "--porcelain"]);
    assert_eq!(changed(&root), "a.txt\nb.txt");
    assert_eq!(crate::newteam::project_check(p)["uncommitted"], 2, "the second team is told too");
    folder_save_without(p, &["b.txt".into()]).unwrap();
    assert_eq!(changed(&root), "a.txt");
    folder_leave_out(p).unwrap();
    assert_eq!(crate::worktree::base(p), "HEAD");
    folder_leave_out(p).unwrap(); // there is no save to take away: the same answer
    folder_save(p).unwrap();
    folder_save_without(p, &["b.txt".into(), "a.txt".into()]).unwrap();
    assert_eq!(crate::worktree::base(p), "HEAD", "every file left out is no save at all");
    assert_eq!(git(&root, &["status", "--porcelain"]), status, "the person's branch, index and files stay");
}

/// Agents need a version to start from: a folder without one can leave files out, but not all of them.
#[test]
fn a_first_version_cannot_be_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("proj");
    put(&root, &["a.txt", "b.txt"]);
    let p = root.to_str().unwrap();
    assert!(folder_leave_out(p).is_err());
    assert!(folder_save_without(p, &["a.txt".into(), "b.txt".into()]).is_err());
    assert!(!root.join(".git").exists());
    let save = |params: Value| {
        let table = handlers(Runtime::new("assieme", None));
        let (_, run) = table.into_iter().find(|(n, _)| *n == "setup.folder_save").unwrap();
        run(params, &crate::server::Call { by: crate::server::By::You })
    };
    save(json!({"project": p, "without": ["b.txt"]})).unwrap();
    assert_eq!(git(&root, &["ls-tree", "-r", "--name-only", "assieme/start"]), "a.txt");
    assert!(save(json!({"project": p, "leave_out": true})).is_err());
    assert_eq!(crate::worktree::base(p), "assieme/start", "the only version stays");
}

/// What looks private is told apart from what was built or installed, by the name of the file or its folder.
#[test]
fn private_files_are_named_apart_from_built_ones() {
    let (_dir, root) = saved_project(&["a.txt"]);
    put(&root, &["keys/a.pem", "secrets/deep/s", "x/node_modules/c.key", ".env.local", ".venv/credentials.json"]);
    let preview = folder_preview(root.to_str().unwrap()).unwrap();
    assert_eq!(preview["private"], json!([".env", ".env.local", "keys/a.pem", "secrets"]));
    for name in [".ENV", "keys/A.PEM", "Secrets", "app/ID_RSA.old"] {
        assert!(looks_private(name), "{name}: a Mac's file names have no case of their own");
    }
    assert!(!looks_private("app/environment"));
}

/// A project whose only unsaved files look private says how many: the app offers them for the agents' copies. A
/// certificate in an installed package is not the person's.
#[test]
fn a_project_with_only_private_files_unsaved_says_how_many() {
    let (_dir, root) = saved_project(&["a.txt"]);
    git(&root, &["checkout", "-q", "--", "a.txt"]);
    put(&root, &["env/lib/site-packages/certifi/cacert.pem", "vendor/pkg/test.key"]);
    std::fs::write(root.join(".git/info/exclude"), "env/\nvendor/\n.env\n").unwrap();
    let p = root.to_str().unwrap();
    assert_eq!(folder_preview(p).unwrap()["private"], json!([".env"]));
    assert_eq!(crate::newteam::project_check(p), json!({"ok": true, "private": 1}));
    std::fs::remove_file(root.join(".env")).unwrap();
    assert_eq!(crate::newteam::project_check(p), json!({"ok": true}));
}

/// A save commits the listed files only, leaves secrets out, and a merge in progress changes nothing. Since 21 Dec it
/// saves on `assieme/start`: the person's branch, index and files stay as they are, and copies start from it.
#[test]
fn saving_a_folder_as_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let unsaved = |p: &str| crate::newteam::project_check(p)["uncommitted"].as_u64().unwrap_or(0);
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
    assert_eq!(unsaved(&p), 2, "each start includes them again");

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
    assert_eq!(unsaved(&p), 3);
    // edited, new and removed since the save: each one counts
    std::fs::write(root.join("a.txt"), "again\n").unwrap();
    put(&root, &["later.txt"]);
    std::fs::remove_file(root.join("new.txt")).unwrap();
    assert_eq!(unsaved(&p), 3);
    folder_save(&p).unwrap();
    assert_eq!(unsaved(&p), 3);
    // every edit thrown away: new copies start from the current version, not from the older save
    git(&root, &["stash", "-q", "-u"]); // a.txt, later.txt and sub/b.txt
    assert_eq!((crate::worktree::base(&p), unsaved(&p)), ("HEAD", 0));
    put(&root, &["unrelated.txt"]);
    assert_eq!((crate::worktree::base(&p), unsaved(&p)), ("HEAD", 1), "a new edit doesn't bring them back");
    std::fs::remove_file(root.join("unrelated.txt")).unwrap();
    git(&root, &["stash", "pop", "-q", "--index"]);
    assert_eq!(crate::worktree::base(&p), "assieme/start", "the edits are back in the folder");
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

/// A program left running in the background holds the output open: what was written comes back, and soon.
#[test]
fn output_is_kept_when_a_background_child_holds_the_pipe() {
    let started = Instant::now();
    let mut sh = Command::new("sh");
    sh.args(["-c", "sleep 30 & echo out; echo err >&2; exit 3"]);
    let got = run(sh, None, Duration::from_secs(20)).unwrap().unwrap();
    assert_eq!((got.status.code(), &got.stdout[..], &got.stderr[..]), (Some(3), &b"out\n"[..], &b"err\n"[..]));

    let dir = tempfile::tempdir().unwrap();
    let shell = dir.path().join("shell");
    std::fs::write(&shell, "#!/bin/sh\nsleep 30 &\nPATH=/opt/tools:/usr/bin\neval \"$2\"\n").unwrap();
    std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // SAFETY: nextest runs each test in its own process
    unsafe { std::env::set_var("SHELL", &shell) };
    assert_eq!(login_path(), "/opt/tools:/usr/bin");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_finished_sign_in_says_what_went_wrong_only_in_the_tool_s_words() {
    assert_eq!(signin_words("Opening browser…\nLogin cancelled by user\n").0, "cancelled");
    assert_eq!(signin_words("Error: your plan does not include Claude Code. Upgrade at claude.ai\n").0, "no_plan");
    let (state, last) = signin_words("something broke\nexit status 2\n\n");
    assert_eq!((state, last.as_str()), ("failed", "exit status 2"));
}

/// "Downloading Claude Code 38 of 61 MB": the amounts an installer's last lines show, the latest one.
#[test]
fn install_progress_reads_the_installer_amounts() {
    assert_eq!(progress_words("Downloading Claude Code 38 of 61 MB"), Some((38e6, 61e6)));
    assert_eq!(progress_words("12.5MB/61MB\n40.0MiB / 61.0MiB"), Some((40e6, 61e6)));
    assert_eq!(progress_words("512 kB of 2 MB"), Some((512e3, 2e6)));
    assert_eq!(progress_words("##########  40%"), Some((40.0, 100.0)));
    assert_eq!(progress_words("1 of 2 MB\n... 75%"), Some((75.0, 100.0)), "the one written last");
    assert_eq!(progress_words("added 312 packages in 4s"), None);
}
