//! The logs of agents in containers, copied out through a `docker` that runs its command in a folder here.
use crate::testkit::Temp;
use std::os::unix::fs::PermissionsExt;

#[test]
fn the_logs_of_an_agent_in_a_container_are_read_and_no_other_file() {
    let tmp = Temp::new();
    tmp.set_env();
    let (bin, inside) = (tmp.0.join("bin"), tmp.0.join("inside"));
    let log = "projects/-w-builder/s1.jsonl";
    std::fs::create_dir_all(inside.join(".claude/projects/-w-builder")).unwrap();
    std::fs::write(inside.join(".claude").join(log), "{}\n").unwrap();
    std::fs::write(inside.join(".claude/.credentials.json"), "secret").unwrap();
    std::fs::create_dir_all(tmp.state().join("assieme/container")).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    let docker = "#!/bin/sh\nif [ \"$1\" = ps ]; then [ -e \"$HOME/gone\" ] && exit 0\n\
        printf 'assieme-t3\\t/w/builder,assieme-home-claude-0a1b2c3d4e5f\\nassieme-t4\\t/w/other,assieme-home-cursor-0a1b2c3d4e5f\\n'\n\
        else shift 2; HOME=\"$HOME/../inside\" exec \"$@\"; fi\n";
    std::fs::write(bin.join("docker"), docker).unwrap();
    std::fs::set_permissions(bin.join("docker"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: nextest runs each integration test in its own process
    unsafe { std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap())) };
    let copy = tmp.state().join("assieme/container-logs/assieme-home-claude-0a1b2c3d4e5f");
    assert_eq!(assieme_brain::container::logs(), [("claude".to_string(), copy.clone())]);
    assert_eq!(std::fs::read_to_string(copy.join(".claude").join(log)).unwrap(), "{}\n");
    assert!(!copy.join(".claude/.credentials.json").exists());
    // the agent ended and its container is gone: what it used today still counts
    std::fs::write(tmp.home().join("gone"), "").unwrap();
    assert_eq!(assieme_brain::container::logs().len(), 1);
    assert!(copy.join(".claude").join(log).exists());
}
