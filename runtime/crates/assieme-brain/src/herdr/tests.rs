use super::*;

fn fixtures() -> Value {
    let path = format!("{}/tests/data/herdr.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// New team's side, fixed for the recorded answers: a list of models, jobs and refusals.
fn env() -> Env {
    let ids = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
    Env {
        known: BTreeMap::from([
            ("claude".into(), ids(&["fable", "opus", "sonnet", "haiku"])),
            ("codex".into(), ids(&["gpt-5.5", "gpt-5.4"])),
        ]),
        jobs: [("planner", "Plans."), ("builder", "Builds."), ("reviewer", "Reviews."), ("tester", "Tests.")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        kind_brief: Box::new(|k| format!("standard {k} brief")),
        validate: Box::new(|r| {
            if r["name"].as_str().unwrap_or("").contains("refuse") { Err("No refusing here.".into()) } else { Ok(()) }
        }),
        effort_problem: Box::new(|_, e| {
            if ["low", "medium", "high", "xhigh"].contains(&e) { None } else { Some("bad effort".into()) }
        }),
        checkout: Box::new(|cwd| match cwd.split_once("/wt/") {
            Some((main, _)) => (main.to_string(), Some(format!("branch-{}", base_name(cwd)))),
            None => (cwd.to_string(), None),
        }),
    }
}

fn words_of(v: &Value) -> Vec<Word> {
    v.as_array().unwrap().iter().map(|w| w.as_str().map(String::from)).collect()
}

fn vars_of(v: &Value) -> Vars {
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().map(String::from))).collect()
}

/// The recorded answers for each command line, shell word, script and saved workspace.
#[test]
fn matches_the_recorded_answers() {
    let (data, env) = (fixtures(), env());
    for c in data["agent_roles"].as_array().unwrap() {
        let names: Vec<String> = c["env"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().into()).collect();
        let (role, notes) = agent_role(
            &env,
            c["name"].as_str().unwrap(),
            c["kind"].as_str().unwrap(),
            &words_of(&c["args"]),
            &names,
            c["holds"].as_bool().unwrap(),
            c["base"].as_str().unwrap_or(""),
        );
        assert_eq!(Value::Object(role), c["role"], "role: {c}");
        assert_eq!(json!(notes.iter().map(|(k, a, d)| json!([k, a, d])).collect::<Vec<_>>()), c["notes"], "notes: {c}");
    }
    for c in data["splits"].as_array().unwrap() {
        let (prog, args, env) = split(&words_of(&c["argv"]));
        let got = json!([prog, args, env]);
        assert_eq!(got, c["out"], "{c}");
    }
    for c in data["words"].as_array().unwrap() {
        // The fixture writes the home folder as {home}, so it holds on any Mac.
        let want: Value = serde_json::from_str(&c["out"].to_string().replace("{home}", &crate::rules::home())).unwrap();
        assert_eq!(json!(words(c["text"].as_str().unwrap(), &vars_of(&c["env"]))), want, "{c}");
    }
    for c in data["scripts"].as_array().unwrap() {
        let got =
            from_script(&env, c["text"].as_str().unwrap(), &format!("/scripts/{}.sh", c["name"].as_str().unwrap()));
        assert_eq!(got, c["draft"], "script {}", c["name"]);
    }
    for c in data["workspaces"].as_array().unwrap() {
        assert_eq!(agent_panes(&c["workspace"]).len() as u64, c["panes"].as_u64().unwrap());
        assert_eq!(from_workspace(&env, &c["workspace"]), c["draft"], "{c}");
    }
}

#[test]
fn a_container_agents_copy_belongs_to_its_project() {
    let dir = tempfile::tempdir().unwrap();
    let p = crate::quiet::real(&dir.path().to_string_lossy());
    let git = |args: &[&str]| assert!(crate::worktree::run(&p, args).ok, "{args:?}");
    git(&["init", "-q", "-b", "main"]);
    git(&["-c", "user.name=T", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "first"]);
    let tm = Team { name: "t".into(), project: p.clone(), ..Team::default() };
    let r = Role { name: "builder".into(), checkout: "branch".into(), container: true, ..Role::default() };
    let clone = crate::worktree::ensure(&tm, &r).unwrap();
    assert_eq!(checkout(&clone), (p, Some("assieme/t/builder".to_string())));
}

/// "Still running in herdr" is said of agents whose terminal herdr holds, not of one started elsewhere in that folder.
#[test]
fn only_agents_under_herdr_count_as_running_there() {
    let ps = "  1     0 /sbin/launchd\n 40     1 /Users/me/.local/bin/herdr-core\n 41    40 -zsh\n 42    41 claude\n\
              50     1 /Applications/My Terminal.app/Contents/MacOS/Terminal\n 51    50 claude\n";
    let agent = |pid, cwd: &str| crate::bringover::Proc { kind: "claude".into(), cwd: cwd.into(), pid };
    let found = under_herdr(&[agent(42, "/p/shop"), agent(51, "/p/docs")], ps);
    assert_eq!(found, BTreeSet::from(["/p/shop".to_string()]));

    let cfg = tempfile::tempdir().unwrap();
    let pane = |cwd: &str| json!({"managed_agent_kind": "claude", "agent_name": "builder", "cwd": cwd});
    let ws = |id: u32, name: &str, cwd: &str| json!({"id": id, "custom_name": name, "identity_cwd": cwd, "tabs": [{"panes": {"1": pane(cwd)}}]});
    let saved = json!({"workspaces": [ws(1, "shop", "/p/shop"), ws(2, "docs", "/p/docs")]});
    std::fs::write(cfg.path().join("session.json"), saved.to_string()).unwrap();
    let teams = find_in(cfg.path(), &found)["teams"].clone();
    let running: Vec<(&str, bool)> =
        teams.as_array().unwrap().iter().map(|t| (t["label"].as_str().unwrap(), t["running"] == true)).collect();
    assert_eq!(running, [("shop", true), ("docs", false)]);
    let draft = |id: &str| draft_with(&env(), &format!("saved:default:{id}"), cfg.path(), &found).unwrap();
    assert_eq!((&draft("1")["running"], &draft("1")["label"]), (&json!("shop"), &json!("shop")));
    assert_eq!(draft("2")["running"], Value::Null);
}
