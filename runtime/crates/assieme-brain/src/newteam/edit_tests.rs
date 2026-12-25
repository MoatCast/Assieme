use super::*;

#[test]
fn a_second_top_agent_reports_to_the_first() {
    let roles = vec![
        json!({"name": "builder", "parent": null}),
        json!({"name": "reviewer", "parent": null}),
        json!({"name": preset::STEWARD}),
        json!({"name": "tester", "parent": "builder"}),
    ];
    let got: Vec<Value> = one_lead(&roles).iter().map(|r| r["parent"].clone()).collect();
    assert_eq!(got, vec![Value::Null, json!("builder"), Value::Null, json!("builder")]);
}

#[test]
fn a_start_error_counts_as_a_failed_start_so_its_row_stays() {
    let rec = |state: &str| json!({"done": true, "error": null, "roles": [{"role": "builder", "state": state}]});
    assert!(failed(&rec("failed")));
    assert!(failed(&rec("exited")));
    assert!(!failed(&rec("running")));
}

/// Every built-in role names its kind, so New team shows its role and picks its tools and musician by it.
#[test]
fn every_preset_role_has_a_kind() {
    for (path, text) in EMBEDDED.iter().filter(|(p, _)| p.ends_with("team.toml")) {
        let team: toml::Value = toml::from_str(text).unwrap();
        for role in team["role"].as_array().unwrap() {
            let kind = role.get("kind").and_then(|k| k.as_str());
            assert!(kind.is_some_and(|k| kind_checkout(k).is_some()), "{path}: {} has no known kind", role["name"]);
        }
    }
}

/// New team's first screen learns of a running team in the chosen project (bug 5); a scheduled run's team and a
/// team in another project don't count.
#[test]
fn running_in_names_the_live_team_of_that_project_only() {
    use crate::testkit::{ENV, FakeCore, Temp};
    let _env = lock(&ENV);
    let tmp = Temp::new();
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
    let (project, other) = (tmp.git_repo("proj"), tmp.git_repo("other"));
    let teams = tmp.0.join("teams");
    let roles = [json!({"name": "b", "agent": "claude", "job": "builds"})];
    save(project.to_str().unwrap(), &roles, &Map::new(), "crew", &teams, None).unwrap();
    save(other.to_str().unwrap(), &roles, &Map::new(), "elsewhere", &teams, None).unwrap();
    let row = |addr: &str, team: &str| json!({"address": addr, "state": "live", "labels": {"assieme.team": team, "assieme.role": "b"}});
    let sock = tmp.0.join("core.sock");
    let _core = FakeCore::start(
        &sock,
        [("terminal.list", json!({"terminals": [row("t1", "elsewhere"), row("t2", "crew")]}))].into(),
    );
    let rt = Runtime::new("t", Some(sock));
    let starter = Starter::new(rt.clone(), teams.clone(), Box::new(BTreeSet::new));
    assert_eq!(starter.running_in(project.to_str().unwrap()).as_deref(), Some("crew"));
    let third = tmp.0.join("third").to_string_lossy().into_owned();
    assert_eq!(starter.running_in(&third), None);
    // a start still going has no terminal yet, and Start refuses a second one
    let starting = record("fresh", &third, &["b"]);
    lock(&starter.recs).0.push(starting.clone());
    assert_eq!(starter.running_in(&third).as_deref(), Some("fresh"));
    lock(&starting)["done"] = json!(true);
    assert_eq!(starter.running_in(&third), None);
    let scheduled = Starter::new(rt, teams, Box::new(|| BTreeSet::from(["crew".to_string()])));
    assert_eq!(scheduled.running_in(project.to_str().unwrap()), None);
}

/// Two projects in folders of the same name: the second one's team gets its own name, and the first one's saved team,
/// with its waiting work, stays.
#[test]
fn a_new_team_never_takes_over_the_saved_team_of_another_project() {
    use crate::testkit::{ENV, Temp};
    let _env = lock(&ENV);
    let tmp = Temp::new();
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
    let (one, two) = (tmp.git_repo("one/api"), tmp.git_repo("two/api"));
    let (one, two) = (one.to_str().unwrap(), two.to_str().unwrap());
    let teams = tmp.0.join("teams");
    let roles = [json!({"name": "b", "agent": "claude", "job": "builds"})];
    let rt = Runtime::new("t", Some(tmp.0.join("no-core.sock")));
    let named = |sched: &'static [&str], project: &str, name: Option<&str>| {
        let sched = Box::new(|| sched.iter().map(|s| s.to_string()).collect());
        Starter::new(rt.clone(), teams.clone(), sched).reserve(project, &BTreeSet::from(["b"]), name, false)
    };
    save(one, &roles, &Map::new(), "api", &teams, None).unwrap();
    assert_eq!(named(&[], one, None).unwrap(), "api", "its own team starts again under its name");
    assert_eq!(named(&[], two, None).unwrap(), "api-2");
    save(two, &roles, &Map::new(), "api-2", &teams, None).unwrap();
    assert_eq!(named(&[], two, None).unwrap(), "api-2", "and keeps that one");

    let e = named(&[], two, Some("api")).unwrap_err();
    assert_eq!(e.field, "name", "New team shows it at the name");
    assert_eq!(e.message, format!("api is the saved team of {one}. Choose another name."));
    assert_eq!(named(&[], one, Some("api")).unwrap(), "api");
    assert_eq!(named(&["api"], two, Some("api")).unwrap(), "api", "a schedule can move to another project");
}

/// Row 51: a team too big for New team says how to get the rest.
#[test]
fn too_many_agents_says_how_to_add_the_rest() {
    assert_eq!(
        draft::too_many(),
        "more than 8 agents. New team starts up to 8. Ask for 8 or fewer, then add the rest with Add agent once \
         the team has started."
    );
}

/// Row 50: Same as last time names the folder it worked in and its task, so New team offers it only there, and
/// keeps its briefs only for that task.
#[test]
fn the_last_team_names_its_project_and_task() {
    let _env = lock(&crate::testkit::ENV);
    let root = std::env::temp_dir().join(format!("last-project-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", root.join("state")) };
    crate::brief::save("proj", Some("Fix login"), None).unwrap();
    let project = root.join("proj");
    let save_at = root.join("teams");
    std::fs::create_dir_all(&project).unwrap();
    let p = project.to_str().unwrap();
    save(p, &two_roles(), &Map::new(), "proj", &save_at, None).unwrap();
    let got = presets(Some(&save_at));
    assert_eq!(got["last"]["project"].as_str(), Some(preset::absolute(&project).to_str().unwrap()));
    assert_eq!(got["last"]["task"], "Fix login");
    assert!(got["last"]["at"].as_str().is_some_and(|a| a.ends_with('Z')), "{}", got["last"]);

    // projects.list: the folder a team used, with when, then the home folder's repositories two levels down
    let home = root.join("home");
    for repo in ["code/shop/.git", "notes/.git", "Library/x/.git", ".hidden/y/.git", "code/deep/a/.git"] {
        std::fs::create_dir_all(home.join(repo)).unwrap();
    }
    std::fs::create_dir_all(home.join("plain")).unwrap();
    let got = projects_list(Some(&save_at), &home);
    let rows: Vec<(String, bool)> = got["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["name"].as_str().unwrap().to_string(), p["last_used"].is_string()))
        .collect();
    assert_eq!(rows, [("proj".into(), true), ("shop".into(), false), ("notes".into(), false)]);
    let _ = std::fs::remove_dir_all(&root);
}

/// New team's recent projects leave out folders that no longer exist, and list more than the three newest teams.
#[test]
fn recent_projects_are_folders_that_exist_with_every_team_listed() {
    let root = std::env::temp_dir().join(format!("recent-projects-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let teams = root.join("teams");
    // a network or external disk is listed unchecked: asking about a stale mount can hang
    let mounted = "/Volumes/not-mounted/proj";
    std::fs::create_dir_all(teams.join("far")).unwrap();
    std::fs::write(teams.join("far/team.toml"), format!("project = {mounted:?}\n")).unwrap();
    let mut want = vec![mounted.to_string()];
    for (i, name) in ["gone", "a", "b", "c", "d"].iter().enumerate() {
        let project = root.join(name);
        if *name != "gone" {
            std::fs::create_dir_all(&project).unwrap();
            want.push(project.to_string_lossy().into_owned());
        }
        let team = teams.join(format!("t{i}"));
        std::fs::create_dir_all(&team).unwrap();
        std::fs::write(team.join("team.toml"), format!("project = {:?}\n", project.to_string_lossy())).unwrap();
    }
    let mut got: Vec<String> =
        presets(Some(&teams))["recent"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    got.sort();
    assert_eq!(got, want);
    let _ = std::fs::remove_dir_all(&root);
}

/// Start again rewrites the saved folder: its scripts and its label stay.
#[test]
fn start_again_keeps_the_saved_scripts_and_label() {
    let root = std::env::temp_dir().join(format!("start-again-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let project = root.join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git").args(args).current_dir(&project).status().unwrap().success())
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "first"]);
    let teams = root.join("teams");
    std::fs::create_dir_all(teams.join("shop")).unwrap();
    let toml = format!(
        "name = \"shop\"\nproject = {:?}\nlabel = \"Shop crew\"\n\n[scripts]\nrun = \"npm start\"\n\n[[role]]\nname = \"dev\"\nagent = \"claude\"\njob = \"builds\"\n",
        project.display()
    );
    std::fs::write(teams.join("shop/team.toml"), toml).unwrap();
    std::fs::write(teams.join("shop/dev.md"), "Build it.\n").unwrap();
    let rt = Runtime::new("t", Some(root.join("no-core.sock")));
    let starter = Starter::new(rt, teams.clone(), Box::new(BTreeSet::new));
    let _ = starter.start_again("shop", "Go"); // whether the agent starts here doesn't matter
    let saved = read_toml(&teams.join("shop/team.toml")).unwrap();
    assert!(saved["role"][0].get("musician").is_some(), "the folder was saved again: {saved}");
    assert_eq!(saved["label"].as_str(), Some("Shop crew"));
    assert_eq!(saved["scripts"]["run"].as_str(), Some("npm start"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_edited_team_keeps_each_surviving_agent_s_own_settings() {
    let models = json!({"claude": {"models": [{"id": "opus", "efforts": ["high"]}], "efforts": []}});
    let have = vec!["claude".to_string()];
    let keep = [json!({"name": "builder", "agent": "claude", "brief": "Mine.", "level": "trusted", "job": "old"})];
    let raw = [
        json!({"name": "builder", "kind": "builder", "agent": "claude", "job": "new", "model": "opus", "effort": "high"}),
        json!({"name": "reviewer", "kind": "reviewer", "agent": "claude", "job": "reads", "model": "gone"}),
    ];
    let wrong = |m: String| NewTeamError::new("suggest", m);
    let roles = answer_roles(&raw, &have, &models, &keep, &wrong).unwrap();
    // row 50: a rewritten job gets its kind's brief, so an old brief's first task never goes with the new job
    assert_eq!(
        (&roles[0]["brief"], &roles[0]["level"], &roles[0]["job"]),
        (&json!(kind_brief("builder")), &json!("trusted"), &json!("new"))
    );
    let same = [json!({"name": "builder", "kind": "builder", "agent": "claude", "job": "old"})];
    let kept = answer_roles(&same, &have, &models, &keep, &wrong).unwrap();
    assert_eq!(kept[0]["brief"], json!("Mine."), "an unchanged job keeps the person's brief");
    assert_eq!((&roles[0]["model"], &roles[0]["effort"]), (&json!("opus"), &json!("high")));
    assert_eq!(
        (&roles[1]["brief"], &roles[1]["model"]),
        (&json!(kind_brief("reviewer")), &Value::Null),
        "a model not here is Default"
    );
    let codex = [json!({"name": "x", "kind": "builder", "agent": "codex", "job": ""})];
    assert!(answer_roles(&codex, &have, &models, &[], &wrong).is_err(), "not installed");
}

#[test]
fn team_folder_refuses_paths() {
    let teams = Path::new("/tmp/teams");
    for bad in ["", ".", "..", "../x", "/tmp/x", "a/b", ".hidden", "a\0b", "a b"] {
        assert!(team_folder(teams, bad).is_err(), "{bad:?}");
    }
}

#[test]
fn team_folder_keeps_existing_names() {
    let teams = Path::new("/tmp/teams");
    for good in ["shop", "Shop.v2", "my-team_2"] {
        assert_eq!(team_folder(teams, good).unwrap(), teams.join(good));
    }
}

#[test]
fn save_refuses_a_path_as_team_name() {
    // a folder outside the teams folder, with a file in it, survives save(name = "../victim")
    let dir = std::env::temp_dir().join(format!("save-path-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (teams, victim) = (dir.join("teams"), dir.join("victim"));
    std::fs::create_dir_all(&teams).unwrap();
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("keep.txt"), "x").unwrap();
    let role = json!({"name": "dev", "kind": "builder", "agent": "claude", "job": "builds"});
    let err = save("/tmp/proj", &[role], &Map::new(), "../victim", &teams, None).unwrap_err();
    assert!(err.message.contains("not a team name"), "{}", err.message);
    assert!(victim.join("keep.txt").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

fn two_roles() -> Vec<Value> {
    ["a", "b"]
        .map(|n| json!({"name": n, "kind": "builder", "agent": "claude", "job": "builds", "brief": "Build."}))
        .to_vec()
}

#[test]
fn save_keeps_old_folder_when_write_fails() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("save-fails-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let teams = dir.join("teams");
    std::fs::create_dir_all(&teams).unwrap();
    let folder = save("/tmp/proj", &two_roles(), &Map::new(), "t", &teams, None).unwrap();
    std::fs::write(folder.join("notes.md"), "keep").unwrap();
    let before = std::fs::read_to_string(folder.join("team.toml")).unwrap();
    std::fs::set_permissions(&teams, std::fs::Permissions::from_mode(0o555)).unwrap();
    let again = save("/tmp/other", &two_roles(), &Map::new(), "t", &teams, None);
    std::fs::set_permissions(&teams, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(again.is_err());
    assert_eq!(std::fs::read_to_string(folder.join("team.toml")).unwrap(), before);
    assert_eq!(std::fs::read_to_string(folder.join("notes.md")).unwrap(), "keep");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parallel_role_rewrites_both_land() {
    let dir = std::env::temp_dir().join(format!("save-parallel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let teams = dir.join("teams");
    std::fs::create_dir_all(&teams).unwrap();
    let folder = save("/tmp/proj", &two_roles(), &Map::new(), "t", &teams, None).unwrap();
    let run = |role: &'static str, job: &'static str| {
        let folder = folder.clone();
        std::thread::spawn(move || {
            for i in 0..50 {
                let v = format!("{job}{}", i % 2);
                rewrite_role(&folder, role, &change("job", json!(v))).unwrap();
            }
        })
    };
    let (a, b) = (run("a", "x"), run("b", "y"));
    a.join().unwrap();
    b.join().unwrap();
    let (_, roles) = saved(&folder).unwrap();
    let job = |n: &str| roles.iter().find(|r| r["name"] == n).unwrap()["job"].clone();
    assert_eq!((job("a"), job("b")), (json!("x1"), json!("y1")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_recovers_a_folder_left_in_old() {
    let dir = std::env::temp_dir().join(format!("save-recover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let teams = dir.join("teams");
    std::fs::create_dir_all(&teams).unwrap();
    let folder = save("/tmp/proj", &two_roles(), &Map::new(), "t", &teams, None).unwrap();
    std::fs::write(folder.join("notes.md"), "keep").unwrap();
    let old = teams.join(".t.old");
    std::fs::rename(&folder, &old).unwrap(); // the process died between the two renames
    std::fs::write(teams.join(".t.new"), "").unwrap(); // the save fails before the swap
    assert!(save("/tmp/proj", &two_roles(), &Map::new(), "t", &teams, None).is_err());
    assert!(!old.exists());
    assert_eq!(saved(&folder).unwrap().1.len(), 2);
    assert_eq!(std::fs::read_to_string(folder.join("notes.md")).unwrap(), "keep");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn swap_puts_the_old_folder_back_when_the_second_rename_fails() {
    let dir = std::env::temp_dir().join(format!("swap-back-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (folder, new, old) = (dir.join("t"), dir.join("t.new"), dir.join("t.old"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("team.toml"), "old").unwrap();
    // `new` does not exist, so the second rename fails
    assert!(swap(&folder, &new, &old).is_err());
    assert_eq!(std::fs::read_to_string(folder.join("team.toml")).unwrap(), "old");
    assert!(!old.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_container_role_gets_no_setup_script() {
    let role =
        |name: &str, container| Role { name: name.into(), checkout: "branch".into(), container, ..Role::default() };
    let tm = Team {
        name: "t".into(),
        project: "/nonexistent/proj".into(),
        roles: vec![role("dev", false), role("box", true)],
        ..Team::default()
    };
    assert_eq!(fresh_copies(&tm).into_keys().collect::<Vec<_>>(), vec!["dev".to_string()]);
    assert_eq!(copies_title(&tm.project, 2), "Gave 2 agents their own copy of proj");
    // Start again uses the copies that are there: only a new one is counted
    let dir = tempfile::tempdir().unwrap();
    let tm = Team { project: dir.path().to_string_lossy().into_owned(), ..tm };
    std::fs::create_dir_all(crate::worktree::folder(&tm, &tm.roles[0])).unwrap();
    assert_eq!(tm.roles.iter().map(|r| no_copy_yet(&tm, r)).collect::<Vec<_>>(), [false, true]);
}

/// 21 Dec: a team whose project folder went says so with the steps taken; "Choose the folder…" saves the new place and
/// starts it there.
#[test]
fn a_missing_project_folder_is_a_cause_and_choosing_it_starts_the_team() {
    let root = std::env::temp_dir().join(format!("moved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let project = root.join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git").args(args).current_dir(&project).status().unwrap().success())
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "first"]);
    let teams = root.join("teams");
    std::fs::create_dir_all(teams.join("shop")).unwrap();
    let gone = root.join("gone");
    let toml = format!(
        "name = \"shop\"\nproject = {:?}\n\n[[role]]\nname = \"dev\"\nagent = \"claude\"\njob = \"builds\"\n",
        gone.display()
    );
    std::fs::write(teams.join("shop/team.toml"), toml).unwrap();
    std::fs::write(teams.join("shop/dev.md"), "Build it.\n").unwrap();
    let starter =
        Starter::new(Runtime::new("t", Some(root.join("no-core.sock"))), teams.clone(), Box::new(BTreeSet::new));

    assert_eq!(starter.start_again("shop", "").unwrap(), json!({"team": "shop", "started": false}));
    let rec = starter.records().pop().unwrap();
    assert_eq!(
        (&rec["error"], &rec["cause"]["kind"]),
        (&json!("The project folder isn't there."), &json!("project_missing"))
    );
    let steps: Vec<(&str, &str)> = rec["cause"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["state"].as_str().unwrap(), s["text"].as_str().unwrap()))
        .collect();
    let looked = format!("Looked for {}: not found", gone.display());
    assert_eq!(
        steps[steps.len() - 2..],
        [
            ("failed", looked.as_str()),
            ("pending", "Did not make the agents' copies; the team starts when the folder is found")
        ]
    );
    assert_eq!(rec["roles"][0]["detail"], "Waiting for the project folder");
    assert!(rec["done_at"].as_f64().is_some_and(|t| (now() - t).abs() < 60.0), "a failed start keeps its time: {rec}");
    assert!(failed(&rec), "the row stays until the folder is chosen");

    let _ = starter.set_project("shop", project.to_str().unwrap()); // whether the agent starts here doesn't matter
    let saved = read_toml(&teams.join("shop/team.toml")).unwrap();
    assert_eq!(saved["project"].as_str(), project.to_str());
    assert!(starter.records().iter().all(|r| r["cause"].is_null()), "the failed start went");
    let _ = std::fs::remove_dir_all(&root);
}

/// The container recipe installs five of the six kinds. Antigravity's build could only fail, so it is refused up front.
#[test]
fn only_kinds_the_container_recipe_installs_can_run_in_one() {
    for &agent in preset::AGENTS.iter() {
        let roles = [json!({"name": "builder", "agent": agent, "brief": "Build it.", "container": true})];
        match validate(&roles) {
            Ok(()) => assert_ne!(agent, "antigravity"),
            Err(e) => {
                assert_eq!(agent, "antigravity", "{}", e.message);
                assert_eq!(
                    e.message,
                    "Antigravity can't run in a container. Turn off the container, or choose another coding agent."
                );
            }
        }
    }
    assert!(
        validate(&[json!({"name": "builder", "agent": "antigravity", "brief": "Build it.", "container": false})])
            .is_ok()
    );
}

/// Docker may be missing, stopped or without the container: one line that is true for all three.
#[test]
fn an_agent_waiting_for_docker_waits_for_its_container() {
    let (row, started) = waits_for(&json!({"kind": "docker"}));
    assert_eq!(row, "Starts once Docker is running and its container is built");
    assert_eq!(started, "Its container is ready now.");
}

/// An agent that asked first, was answered and worked is no failed start once the person stops its team.
#[test]
fn a_stopped_team_drops_its_finished_starts() {
    let tmp = crate::testkit::Temp::new();
    let rt = Runtime::new("t", Some(tmp.0.join("no-core.sock")));
    let starter = Starter::new(rt, tmp.0.join("teams"), Box::new(BTreeSet::new));
    let recs = [record("shop", "/p", &["a"]), record("shop", "/p", &["b"]), record("web", "/w", &["a"])];
    for r in [&recs[0], &recs[2]] {
        fill(r, &[team::Started { role: "a".into(), address: None, state: "needs-you".into(), note: String::new() }]);
        finish(r, Ok(Ok(())));
    }
    lock(&starter.recs).0.extend(recs);
    starter.stopped("shop");
    let left = starter.records();
    let left: Vec<_> = left.iter().map(|r| (r["team"].as_str().unwrap(), r["done"] == true)).collect();
    assert_eq!(left, [("shop", false), ("web", true)], "one still under way and another team's stay");
}
