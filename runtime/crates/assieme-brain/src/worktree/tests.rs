use super::*;

/// A repository with one commit, in a temporary folder.
fn repo() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let p = std::fs::canonicalize(dir.path()).unwrap().to_string_lossy().into_owned();
    for args in
        [vec!["init", "-q", "-b", "main"], vec!["config", "user.name", "T"], vec!["config", "user.email", "t@t"]]
    {
        assert!(run(&p, &args).ok);
    }
    std::fs::write(format!("{p}/a.txt"), "one\n").unwrap();
    assert!(run(&p, &["add", "."]).ok);
    assert!(run(&p, &["commit", "-q", "-m", "first"]).ok);
    (dir, p)
}

#[test]
fn the_main_checkout_is_the_folder_above_its_git_folder() {
    let cases = [
        ("/p/app/.git", Some("/p/app")),
        ("/.git", Some("/")),
        ("/p/app.git", None),              // a bare repository
        ("/p/app/.git/modules/lib", None), // a submodule
    ];
    for (common_dir, main) in cases {
        assert_eq!(checkout_of(common_dir).as_deref(), main, "{common_dir}");
    }
}

#[test]
fn git_within_stops_a_hanging_git() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, p) = repo();
    let hooks = tempfile::tempdir().unwrap();
    let hook = hooks.path().join("pre-commit");
    // a child that keeps the pipes open, as a stuck prompt or a slow hook would
    std::fs::write(&hook, "#!/bin/sh\nsleep 30 & sleep 30\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(run(&p, &["config", "core.hooksPath", &hooks.path().to_string_lossy()]).ok);
    let start = std::time::Instant::now();
    let e = git_within(&p, &["commit", "--allow-empty", "-m", "x"], std::time::Duration::from_secs(2)).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
    assert_eq!(e.to_string(), "git took longer than 2 seconds and was stopped.");
    assert!(start.elapsed() < std::time::Duration::from_secs(10), "{:?}", start.elapsed());
}

#[test]
fn git_within_in_a_container_copy_is_limited_too() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, p) = repo();
    let clone = ensure(&team(&p), &Role { container: true, ..role("builder") }).unwrap();
    // a `git` that hangs and keeps the pipes open, found first on the PATH of the copy's git only
    let stub = tempfile::tempdir().unwrap();
    let git = stub.path().join("git");
    std::fs::write(&git, "#!/bin/sh\nsleep 30 & sleep 30\n").unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", stub.path().display(), std::env::var("PATH").unwrap_or_default());
    let start = std::time::Instant::now();
    let e = within(&clone, &["status"], &[("PATH", path.as_ref())], std::time::Duration::from_secs(2)).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
    assert!(start.elapsed() < std::time::Duration::from_secs(10), "{:?}", start.elapsed());
    let ok = git_within(&clone, &["status"], std::time::Duration::from_secs(30)).unwrap();
    assert!(ok.status.success());
}

fn team(project: &str) -> Team {
    Team { name: "t".into(), project: project.into(), ..Team::default() }
}

fn role(name: &str) -> Role {
    Role { name: name.into(), agent: "claude".into(), checkout: "branch".into(), tools_new: true, ..Role::default() }
}

#[test]
fn a_folder_that_is_not_a_repository_is_refused_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().to_string_lossy().into_owned();
    let e = check_repo(&p).unwrap_err();
    assert!(e.message.ends_with("isn't set up to keep versions yet. Choose it in New team to set it up."), "{e}");
}

#[test]
fn a_repository_with_no_commit_is_refused_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().to_string_lossy().into_owned();
    assert!(run(&p, &["init", "-q"]).ok);
    let e = check_repo(&p).unwrap_err();
    assert!(e.message.ends_with("has no saved version yet. Choose it in New team to save a first version."), "{e}");
}

#[test]
fn a_role_gets_its_own_branch_worktree_and_keeps_it_out_of_commits() {
    let (_d, p) = repo();
    let (tm, r) = (team(&p), role("builder"));
    let path = ensure(&tm, &r).unwrap();
    assert_eq!(path, format!("{p}/.assieme/worktrees/builder"));
    assert_eq!(run(&path, &["branch", "--show-current"]).out, "assieme/t/builder");
    assert!(Path::new(&path).join("a.txt").is_file());
    assert!(run(&p, &["status", "--porcelain"]).out.is_empty(), "the .assieme folder is excluded");
    assert_eq!(ensure(&tm, &r).unwrap(), path, "a clean copy is reused");
}

#[test]
fn a_new_copy_fills_its_submodules_from_the_projects_own_without_a_download() {
    let (_d, p) = repo();
    let (_s, sub) = repo();
    let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q", &sub, "vendor/sub"];
    assert!(run(&p, &add).ok);
    // the recorded address goes nowhere and the original is gone: only the project's own copy can fill it
    assert!(run(&p, &["config", "-f", ".gitmodules", "submodule.vendor/sub.url", "https://invalid.invalid/sub"]).ok);
    assert!(run(&p, &["commit", "-q", "-am", "sub"]).ok);
    drop(_s);
    let path = ensure(&team(&p), &role("builder")).unwrap();
    assert!(Path::new(&path).join("vendor/sub/a.txt").is_file(), "the submodule is checked out");
    let url = run(&p, &["config", "--get", "submodule.vendor/sub.url"]).out;
    assert!(url != format!("{p}/vendor/sub"), "the project's own settings are untouched: {url}");
}

#[test]
fn another_teams_copy_of_the_same_role_is_never_reused() {
    let (_d, p) = repo();
    let path = ensure(&team(&p), &role("builder")).unwrap();
    let other = Team { name: "t2".into(), ..team(&p) };
    let own = ensure(&other, &role("builder")).unwrap();
    assert_ne!(own, path, "a copy of its own");
    assert_eq!(run(&own, &["branch", "--show-current"]).out, "assieme/t2/builder");
    assert_eq!(run(&path, &["branch", "--show-current"]).out, "assieme/t/builder", "left as it was");
    assert_eq!(ensure(&team(&p), &role("builder")).unwrap(), path);
    assert!(run(&p, &["worktree", "remove", "--force", &path]).ok);
    assert_eq!(ensure(&other, &role("builder")).unwrap(), own, "still its own once the other copy has gone");
}

#[test]
fn exclude_writes_the_line_once() {
    let (_d, p) = repo();
    exclude(&p, ".assieme/");
    exclude(&p, ".assieme/");
    let text = std::fs::read_to_string(format!("{p}/.git/info/exclude")).unwrap();
    assert_eq!(text.lines().filter(|l| *l == ".assieme/").count(), 1);
}

#[test]
fn a_read_only_role_is_detached_and_has_no_branch() {
    let (_d, p) = repo();
    let r = Role { checkout: "read-only".into(), ..role("reviewer") };
    let path = ensure(&team(&p), &r).unwrap();
    assert_eq!(run(&path, &["branch", "--show-current"]).out, "");
    assert!(!run(&p, &["rev-parse", "--verify", "--quiet", "refs/heads/assieme/t/reviewer"]).ok);
}

/// F161: a reviewer that starts again reads the project as it is now, not as it was at its first start.
#[test]
fn a_clean_read_only_copy_moves_to_the_current_version() {
    let (_d, p) = repo();
    let tm = team(&p);
    let reviewer = Role { checkout: "read-only".into(), ..role("reviewer") };
    let returning = Role { keep_changes: true, ..reviewer.clone() };
    let path = ensure(&tm, &reviewer).unwrap();
    let head = |of: &str| run(of, &["rev-parse", "HEAD"]).out;
    let commit = |text: &str| {
        std::fs::write(format!("{p}/a.txt"), text).unwrap();
        assert!(run(&p, &["commit", "-qam", text]).ok);
    };
    commit("two");
    ensure(&tm, &reviewer).unwrap();
    assert_eq!((head(&path), std::fs::read_to_string(format!("{path}/a.txt")).unwrap()), (head(&p), "two".into()));
    // back in its conversation: forward to the current version, but never off other work it was reading
    commit("three");
    ensure(&tm, &returning).unwrap();
    assert_eq!(head(&path), head(&p));
    assert!(run(&path, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "b"]).ok);
    let other = head(&path);
    ensure(&tm, &returning).unwrap();
    assert_eq!(head(&path), other);
    // another team's agent still runs in it
    let mut agent = std::process::Command::new("bash");
    let mut agent = agent.args(["-c", "exec -a claude sleep 30"]).current_dir(&path).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let got = ensure(&tm, &reviewer);
    let _ = agent.kill().and_then(|()| agent.wait());
    assert_eq!((got.unwrap(), head(&path)), (path.clone(), other));
    ensure(&tm, &reviewer).unwrap();
    assert_eq!(head(&path), head(&p), "once it has stopped");
}

#[test]
fn a_moved_read_only_copy_has_the_current_submodule() {
    let (_d, p) = repo();
    let (_s, lib) = repo();
    let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q", &lib, "lib"];
    assert!(run(&p, &add).ok && run(&p, &["commit", "-qm", "lib"]).ok);
    let reviewer = Role { checkout: "read-only".into(), ..role("reviewer") };
    let path = ensure(&team(&p), &reviewer).unwrap();
    let own = format!("{p}/lib");
    std::fs::write(format!("{own}/a.txt"), "newer").unwrap();
    assert!(run(&own, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qam", "newer"]).ok);
    assert!(run(&p, &["commit", "-qam", "newer lib"]).ok);
    for _ in 0..2 {
        ensure(&team(&p), &reviewer).unwrap(); // left clean, so the next start isn't refused
        assert_eq!(std::fs::read_to_string(format!("{path}/lib/a.txt")).unwrap(), "newer");
    }
}

#[test]
fn every_kind_of_copy_starts_from_the_saved_first_version() {
    let (_d, p) = repo();
    assert!(run(&p, &["branch", START]).ok);
    assert!(run(&p, &["update-ref", "-d", "HEAD"]).ok); // only the saved version is left, as after a first save
    for (name, checkout, container) in [
        ("builder", "worktree", false),
        ("reviewer", "read-only", false),
        ("boxed", "worktree", true),
        ("boxed-reviewer", "read-only", true),
    ] {
        let r = Role { checkout: checkout.into(), container, ..role(name) };
        let path = ensure(&team(&p), &r).unwrap_or_else(|e| panic!("{name}: {e}: {}", e.detail));
        assert_eq!(std::fs::read_to_string(format!("{path}/a.txt")).unwrap(), "one\n", "{name}");
        let on = run(&path, &["branch", "--show-current"]).out;
        assert_eq!(on.is_empty(), checkout == "read-only", "{name} is on {on:?}");
    }
}

#[test]
fn a_copy_with_unsaved_changes_is_never_reset() {
    let (_d, p) = repo();
    let (tm, r) = (team(&p), role("builder"));
    let path = ensure(&tm, &r).unwrap();
    std::fs::write(format!("{path}/new.txt"), "x").unwrap();
    let e = ensure(&tm, &r).unwrap_err();
    assert!(e.message.contains("has changes that aren't saved yet"), "{e}");
    assert_eq!(e.detail, path);
    assert!(Path::new(&path).join("new.txt").exists());
}

#[test]
fn a_plain_folder_in_the_way_is_refused() {
    let (_d, p) = repo();
    std::fs::create_dir_all(format!("{p}/.assieme/worktrees/builder")).unwrap();
    let e = ensure(&team(&p), &role("builder")).unwrap_err();
    assert!(e.message.contains("A folder is in the way of builder's copy"), "{e}");
}

#[test]
fn a_branch_left_over_from_an_earlier_team_is_refused_with_the_fix() {
    let (_d, p) = repo();
    assert!(run(&p, &["branch", "assieme/t/builder"]).ok);
    let e = ensure(&team(&p), &role("builder")).unwrap_err();
    assert!(e.message.contains("is left over from an earlier team"), "{e}");
    assert_eq!(e.detail, "git branch -D assieme/t/builder");
    assert_eq!(BrainError::from(e).detail.as_deref(), Some("git branch -D assieme/t/builder"));
}

#[test]
fn a_brought_over_folder_is_used_as_it_is_while_its_branch_matches() {
    let (_d, p) = repo();
    let other = format!("{p}-other");
    assert!(run(&p, &["worktree", "add", "-q", "-b", "feature", &other]).ok);
    std::fs::write(format!("{other}/wip.txt"), "uncommitted").unwrap();
    let r = Role { worktree: Some(other.clone()), branch: Some("feature".into()), ..role("builder") };
    assert_eq!(ensure(&team(&p), &r).unwrap(), other);
    assert_eq!(branch_of(&team(&p), &r), "feature");
    assert!(run(&other, &["checkout", "-q", "-b", "elsewhere"]).ok);
    let e = ensure(&team(&p), &r).unwrap_err();
    assert!(e.message.contains("is on elsewhere now, not feature"), "{e}");
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn a_brought_over_folder_from_another_project_is_refused() {
    let (_d, p) = repo();
    let (_d2, q) = repo();
    let r = Role { worktree: Some(q), ..role("builder") };
    let e = ensure(&team(&p), &r).unwrap_err();
    assert!(e.message.contains("isn't a copy of this project"), "{e}");
}

#[test]
fn a_gone_brought_over_folder_gives_a_new_copy_starting_from_its_branch() {
    let (_d, p) = repo();
    for args in [
        &["checkout", "-q", "-b", "feature"][..],
        &["commit", "-q", "--allow-empty", "-m", "f"],
        &["checkout", "-q", "-"],
    ] {
        assert!(run(&p, args).ok, "{args:?}");
    }
    let r = Role { worktree: Some(format!("{p}-gone")), branch: Some("feature".into()), ..role("builder") };
    let tm = team(&p);
    assert_eq!(branch_of(&tm, &r), "assieme/t/builder");
    let path = ensure(&tm, &r).unwrap();
    assert_eq!(run(&path, &["branch", "--show-current"]).out, "assieme/t/builder");
    assert_eq!(run(&path, &["rev-parse", "HEAD"]).out, run(&p, &["rev-parse", "feature"]).out, "starts from feature");
}

#[test]
fn a_container_role_gets_a_separate_clone_that_sync_brings_back() {
    let (_d, p) = repo();
    let (tm, r) = (team(&p), Role { container: true, ..role("builder") });
    let path = ensure(&tm, &r).unwrap();
    assert!(is_clone(&path));
    assert!(Path::new(&path).join(".git").is_dir(), "its own repository, not a pointer into the project's");
    assert_eq!(inside(&path, &["config", "user.name"]), "T");
    assert_eq!(run(&path, &["branch", "--show-current"]).out, "assieme/t/builder");
    std::fs::write(format!("{path}/b.txt"), "from the container").unwrap();
    inside(&path, &["add", "."]);
    inside(&path, &["commit", "-q", "-m", "work"]);
    let before = run(&p, &["rev-parse", "assieme/t/builder"]).out;
    sync(&Team { roles: vec![r], ..tm });
    let after = run(&p, &["rev-parse", "assieme/t/builder"]).out;
    assert_ne!(before, after);
    assert_eq!(after, run(&path, &["rev-parse", "HEAD"]).out);
}

#[test]
fn sync_moves_only_this_teams_branch() {
    let (_d, p) = repo();
    let r = Role { container: true, ..role("dev") };
    run(&p, &["branch", "assieme/t2/dev"]);
    let tm = Team { name: "t1".into(), roles: vec![r.clone()], ..team(&p) };
    let path = ensure(&tm, &r).unwrap();
    std::fs::write(format!("{path}/b.txt"), "x").unwrap();
    inside(&path, &["add", "."]);
    inside(&path, &["commit", "-q", "-m", "work"]);
    let tip = inside(&path, &["rev-parse", "HEAD"]);
    inside(&path, &["update-ref", "refs/heads/assieme/t2/dev", &tip]);
    let t2_before = run(&p, &["rev-parse", "assieme/t2/dev"]).out;
    sync(&tm);
    assert_eq!(run(&p, &["rev-parse", "assieme/t1/dev"]).out, tip);
    assert_eq!(run(&p, &["rev-parse", "assieme/t2/dev"]).out, t2_before);
}

#[test]
fn sync_skips_a_branch_the_project_lacks() {
    let (_d, p) = repo();
    let r = Role { container: true, ..role("dev") };
    let tm = Team { name: "t1".into(), roles: vec![r.clone()], ..team(&p) };
    let path = ensure(&tm, &r).unwrap();
    assert!(run(&p, &["branch", "-D", "assieme/t1/dev"]).ok);
    std::fs::write(format!("{path}/b.txt"), "x").unwrap();
    inside(&path, &["add", "."]);
    inside(&path, &["commit", "-q", "-m", "work"]);
    sync(&tm);
    assert!(!run(&p, &["rev-parse", "--verify", "--quiet", "refs/heads/assieme/t1/dev"]).ok);
}

/// git as the container runs it in its own copy: its own settings, nothing from the person's.
fn inside(path: &str, args: &[&str]) -> String {
    let o = std::process::Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@t", "-C", path])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A project with one commit, a container agent's copy of it, and where a planted command would leave a file.
fn container() -> (tempfile::TempDir, String, String, PathBuf) {
    let (d, p) = repo();
    let clone = ensure(&team(&p), &Role { container: true, ..role("builder") }).unwrap();
    let marker = d.path().join("PLANTED");
    (d, p, clone, marker)
}

#[test]
fn git_in_a_clone_runs_no_hook_the_container_planted() {
    let (_d, _p, path, marker) = container();
    for hook in ["pre-commit", "post-checkout", "post-index-change"] {
        let hook = format!("{path}/.git/hooks/{hook}");
        std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
        std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    std::fs::write(format!("{path}/a.txt"), "changed\n").unwrap();
    assert!(run(&path, &["update-index", "--skip-worktree", "a.txt"]).ok);
    assert!(run(&path, &["update-index", "--no-skip-worktree", "a.txt"]).ok);
    let r = run(&path, &["checkout", "--", "a.txt"]);
    assert!(r.ok, "{}", r.err);
    assert_eq!(std::fs::read_to_string(format!("{path}/a.txt")).unwrap(), "one\n");
    assert!(!marker.exists());
}

#[test]
fn gitfile_in_clone_is_refused() {
    let (_d, _p, clone, marker) = container();
    std::fs::remove_dir_all(format!("{clone}/.git")).unwrap();
    std::fs::write(format!("{clone}/.git"), "gitdir: ./x\n").unwrap();
    inside(&clone, &["init", "-q", "--bare", "x"]);
    let x = format!("{clone}/x");
    inside(&x, &["config", "core.bare", "false"]);
    inside(&x, &["config", "core.fsmonitor", &format!("touch {}", marker.display())]);
    assert!(is_clone(&clone));
    let r = run(&clone, &["status", "--porcelain"]);
    assert!(!r.ok);
    assert_eq!(r.err, "This agent's copy isn't one Assieme made, so Assieme won't run git in it.");
    assert!(!marker.exists());
}

#[test]
fn clone_config_filters_and_textconv_do_not_run() {
    let (_d, _p, clone, marker) = container();
    let cmd = format!("touch {}; cat", marker.display());
    for key in ["filter.x.clean", "filter.x.smudge", "diff.x.textconv"] {
        inside(&clone, &["config", key, &cmd]);
    }
    std::fs::write(format!("{clone}/.gitattributes"), "* filter=x diff=x\n").unwrap();
    std::fs::write(format!("{clone}/a.txt"), "two\n").unwrap();
    let st = run(&clone, &["status", "--porcelain"]);
    assert!(st.ok && st.out.contains("M a.txt"), "{}", st.err);
    assert!(run(&clone, &["diff", "HEAD"]).ok);
    assert!(!marker.exists());
}

#[test]
fn planted_submodule_is_not_entered() {
    let (_d, _p, clone, marker) = container();
    let sub = format!("{clone}/sub");
    std::fs::create_dir(&sub).unwrap();
    inside(&sub, &["init", "-q"]);
    std::fs::write(format!("{sub}/f"), "one\n").unwrap();
    inside(&sub, &["add", "f"]);
    inside(&sub, &["commit", "-q", "-m", "f"]);
    inside(&sub, &["config", "filter.x.clean", &format!("touch {}; cat", marker.display())]);
    std::fs::write(format!("{sub}/.git/info/attributes"), "f filter=x\n").unwrap();
    std::fs::write(format!("{sub}/f"), "two\n").unwrap();
    let id = inside(&sub, &["rev-parse", "HEAD"]);
    inside(&clone, &["update-index", "--add", "--cacheinfo", &format!("160000,{id},sub")]);
    std::fs::write(
        format!("{clone}/.gitmodules"),
        "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = none\n",
    )
    .unwrap();
    inside(&clone, &["add", ".gitmodules"]);
    inside(&clone, &["commit", "-q", "-m", "sub"]);
    assert!(run(&clone, &["status", "--porcelain"]).ok);
    assert!(run(&clone, &["diff", "HEAD"]).ok);
    assert!(!marker.exists());
}

#[test]
fn unlisted_git_command_is_refused_in_clone() {
    let (_d, _p, clone, _) = container();
    let r = run(&clone, &["stash"]);
    assert!(!r.ok);
    assert_eq!(r.err, "Assieme doesn't run git stash in a container agent's copy.");
    assert!(!run(&clone, &["checkout", "main"]).ok);
}

#[test]
fn status_in_clone_honours_its_own_exclude() {
    let (_d, _p, clone, _) = container();
    exclude(&clone, "/s.json");
    exclude(&clone, "/s.json");
    std::fs::write(format!("{clone}/s.json"), "{}").unwrap();
    assert_eq!(run(&clone, &["status", "--porcelain"]).out, "");
    let text = std::fs::read_to_string(format!("{clone}/.git/info/exclude")).unwrap();
    assert_eq!(text.lines().filter(|l| *l == "/s.json").count(), 1);
}

#[test]
fn exclude_in_clone_does_not_follow_a_link() {
    let (_d, _p, clone, _) = container();
    let other = tempfile::tempdir().unwrap();
    std::fs::remove_dir_all(format!("{clone}/.git/info")).unwrap();
    std::os::unix::fs::symlink(other.path(), format!("{clone}/.git/info")).unwrap();
    exclude(&clone, "/x");
    assert!(std::fs::read_dir(other.path()).unwrap().next().is_none());
}

#[test]
fn a_clone_reads_packed_refs_and_refuses_an_odd_head_or_linked_objects() {
    let (_d, _p, clone, _) = container();
    std::fs::write(format!("{clone}/b.txt"), "b").unwrap();
    inside(&clone, &["add", "."]);
    inside(&clone, &["commit", "-q", "-m", "b"]);
    inside(&clone, &["pack-refs", "--all"]);
    assert!(!Path::new(&format!("{clone}/.git/refs/heads/assieme/t/builder")).exists());
    assert_eq!(run(&clone, &["rev-parse", "HEAD"]).out, inside(&clone, &["rev-parse", "HEAD"]));
    assert_eq!(run(&clone, &["status", "--porcelain"]).out, "");
    let head = format!("{clone}/.git/HEAD");
    std::fs::write(&head, "ref: refs/heads/../../x\n").unwrap();
    assert!(!run(&clone, &["status"]).ok);
    std::fs::remove_file(&head).unwrap();
    assert!(!run(&clone, &["status"]).ok);
    std::fs::write(&head, "ref: refs/heads/new\n").unwrap();
    assert!(run(&clone, &["status"]).ok, "a branch with no commits yet");
    let objects = format!("{clone}/.git/objects");
    std::fs::rename(&objects, format!("{clone}/o")).unwrap();
    std::os::unix::fs::symlink(format!("{clone}/o"), &objects).unwrap();
    assert!(!run(&clone, &["status"]).ok);
}

#[test]
fn a_linked_index_in_a_clone_is_refused() {
    let (d, _p, clone, _) = container();
    let index = format!("{clone}/.git/index");
    let elsewhere = d.path().join("index");
    std::fs::rename(&index, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &index).unwrap();
    let r = run(&clone, &["status", "--porcelain"]);
    assert!(!r.ok);
    assert_eq!(r.err, NOT_OURS);
}

#[test]
fn a_worktree_is_not_a_clone() {
    let (_d, p) = repo();
    let path = ensure(&team(&p), &role("builder")).unwrap();
    assert!(!is_clone(&path));
    assert!(!is_clone(&p));
    sync(&team(&p)); // nothing to fetch, nothing breaks
}

#[test]
fn names_the_tool_a_folder_came_from() {
    assert_eq!(tool_name("/Users/x/conductor/workspaces/a"), Some("Conductor"));
    assert_eq!(tool_name("/Users/x/.claude-squad/worktrees/a"), Some("Claude Squad"));
    assert_eq!(tool_name("/Users/x/.vibe-kanban-workspaces"), Some("Vibe Kanban"));
    assert_eq!(tool_name("/Users/x/project"), None);
}

/// A private file the person ticked is in every new copy, and `git add` there never takes it.
#[test]
fn private_files_reach_the_copy_and_never_git() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, p) = repo();
    std::fs::create_dir_all(format!("{p}/secrets/deep")).unwrap();
    std::fs::write(format!("{p}/.env"), b"KEY=\xff1\n").unwrap();
    std::fs::set_permissions(format!("{p}/.env"), std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(format!("{p}/secrets/deep/key"), "s").unwrap();
    crate::setup::folder_save(&p).unwrap();
    let files = [".env", "secrets", "gone.pem"].map(String::from).to_vec();
    for (name, checkout, container) in
        [("builder", "branch", false), ("reviewer", "read-only", false), ("boxed", "branch", true)]
    {
        let r = Role { checkout: checkout.into(), container, private_files: files.clone(), ..role(name) };
        let tm = Team { roles: vec![r.clone()], ..team(&p) };
        let path = ensure(&tm, &r).unwrap_or_else(|e| panic!("{name}: {e}: {}", e.detail));
        assert_eq!(std::fs::read(format!("{path}/.env")).unwrap(), b"KEY=\xff1\n", "{name}");
        assert_eq!(std::fs::metadata(format!("{path}/.env")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(format!("{path}/secrets/deep/key")).unwrap(), "s", "{name}");
        inside(&path, &["add", "-A"]);
        assert_eq!(inside(&path, &["status", "--porcelain"]), "", "{name}");
    }
    assert!(!run(&p, &["ls-tree", "-r", "--name-only", START]).out.contains("env"));

    // an agent's own version stays, also when it starts again
    let r = Role { private_files: files, ..role("builder") };
    let tm = Team { roles: vec![r.clone()], ..team(&p) };
    let path = ensure(&tm, &r).unwrap();
    std::fs::write(format!("{path}/.env"), "mine").unwrap();
    ensure(&tm, &r).unwrap();
    assert_eq!(std::fs::read_to_string(format!("{path}/.env")).unwrap(), "mine");
}

/// A copy that is there already, from an earlier team, gets the files ticked for this start too.
#[test]
fn private_files_ticked_later_reach_a_copy_that_is_reused() {
    let (_d, p) = repo();
    std::fs::write(format!("{p}/.env"), "KEY=1").unwrap();
    let path = ensure(&team(&p), &role("builder")).unwrap();
    assert!(!Path::new(&path).join(".env").exists());
    let r = Role { private_files: vec![".env".into()], ..role("builder") };
    assert_eq!(ensure(&Team { roles: vec![r.clone()], ..team(&p) }, &r).unwrap(), path);
    assert_eq!(std::fs::read_to_string(format!("{path}/.env")).unwrap(), "KEY=1");
}

/// Refused, with no copy left behind: a path or link out of the project, a pipe, and a file git would take.
#[test]
fn a_private_file_that_cannot_stay_private_stops_the_start() {
    let (d, p) = repo();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("key"), "s").unwrap();
    std::fs::write(d.path().join("open.txt"), "s").unwrap(); // no pattern hides it
    std::os::unix::fs::symlink(outside.path().join("key"), d.path().join(".env")).unwrap();
    std::os::unix::fs::symlink(outside.path(), d.path().join("secrets")).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(d.path().join(".env.pipe")).status().unwrap().success());
    for file in ["../outside", "/etc/hosts", ".env", "secrets/key", ".env.pipe", "open.txt"] {
        for container in [false, true] {
            let r = Role { private_files: vec![file.into()], container, ..role("builder") };
            let e = ensure(&Team { roles: vec![r.clone()], ..team(&p) }, &r).unwrap_err();
            assert!(e.message.contains(file), "{file}: {e}");
            assert!(!Path::new(&folder(&team(&p), &r)).exists(), "{file}: no copy without it");
            assert!(!run(&p, &["rev-parse", "--verify", "--quiet", "refs/heads/assieme/t/builder"]).ok, "{file}");
        }
    }
}

/// A copy Assieme prepared for an agent's first task is no one's unsaved work, until that task was handed out or
/// anyone changed a file in it.
#[test]
fn a_prepared_copy_is_used_again_only_as_it_was_left() {
    let (_d, p) = repo();
    std::fs::write(format!("{p}/f"), "one\n").unwrap();
    inside(&p, &["add", "f"]);
    inside(&p, &["commit", "-q", "-m", "f"]);
    let told = role("builder");
    let waits = Role { brief: format!("Build.\n\n{}Go on.", crate::team::FIRST_TASK), ..told.clone() };
    let tm = Team { roles: vec![waits.clone()], ..team(&p) };
    ensure_prepared(&tm, &waits, &|copy| {
        std::fs::write(format!("{copy}/f"), "two\n").unwrap();
        inside(copy, &["add", "f"]);
        std::fs::write(format!("{copy}/new"), "half\n").unwrap();
        Ok(())
    })
    .unwrap();
    let copy = folder(&tm, &waits);
    let refused = |r: &Role| ensure(&tm, r).err().is_some_and(|e| e.message.contains("aren't saved yet"));
    assert_eq!(ensure(&tm, &waits).unwrap(), copy);
    assert!(refused(&told), "its task was handed out: the changes may be its own");
    for (file, text) in [("f", "three\n"), ("new", "whole\n"), ("more", "x\n")] {
        let was = std::fs::read(format!("{copy}/{file}")).ok();
        std::fs::write(format!("{copy}/{file}"), text).unwrap();
        assert!(refused(&waits), "{file}");
        match was {
            Some(was) => std::fs::write(format!("{copy}/{file}"), was).unwrap(),
            None => std::fs::remove_file(format!("{copy}/{file}")).unwrap(),
        }
        assert!(!refused(&waits), "{file} is as it was");
    }
    inside(&copy, &["add", "new"]);
    assert!(refused(&waits), "staged");
    inside(&copy, &["reset", "-q", "--", "new"]);
    assert!(!refused(&waits));
    inside(&copy, &["commit", "-q", "-m", "work"]);
    assert!(refused(&waits), "committed, with `new` left");
}

/// A ticked folder is copied file by file: a link in it that leads out of the project stops the start.
#[test]
fn a_link_out_of_the_project_in_a_ticked_folder_is_refused() {
    let (d, p) = repo();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("id"), "s").unwrap();
    std::fs::create_dir(d.path().join("secrets")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("id"), d.path().join("secrets/id")).unwrap();
    let r = Role { private_files: vec!["secrets".into()], ..role("builder") };
    let e = ensure(&Team { roles: vec![r.clone()], ..team(&p) }, &r).unwrap_err();
    assert!(e.message.starts_with("secrets/id leads out of this project"), "{e}");
    assert!(!Path::new(&folder(&team(&p), &r)).exists());
}
