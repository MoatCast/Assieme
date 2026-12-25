//! An agent in a container that sees only its own copy of the project, with Docker.
//!
//! Assieme never installs either. The copy and the agent's settings file are mounted at the same paths they have on
//! the Mac, so the agent's command line is the one `launch` builds. Its home folder is a volume per kind and project,
//! so it signs in once per project; with share_signin, that kind's sign-in files from the Mac are mounted read-only.
use crate::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct ContainerError(pub String);

impl From<ContainerError> for BrainError {
    fn from(e: ContainerError) -> BrainError {
        BrainError::new(e.0)
    }
}

// Apple's `container` isn't offered until it has been tried: its containers reach the Mac on an address the bridge
// doesn't listen on.
const HOST: &str = "host.docker.internal"; // how a container reaches this Mac
const HOME: &str = "/home/node";
const DOCKERFILE: &str = include_str!("../assets/container/Dockerfile");
// The sign-in files that can be shared, each read-only. Claude Code and Grok Build keep theirs in the Mac's Keychain:
// they sign in inside. Read-only: a sign-in that needs renewing asks again inside the container.
const SIGNIN: [(&str, &[&str]); 3] = [
    ("codex", &[".codex/auth.json"]),
    ("gemini", &[".gemini/oauth_creds.json", ".gemini/google_accounts.json"]),
    ("opencode", &[".local/share/opencode/auth.json"]),
];
/// Where each kind keeps the logs that hold its tokens, below its home folder. Grok Build writes no tokens.
const LOGS: [(&str, &str); 4] = [
    ("claude", ".claude/projects"),
    ("codex", ".codex/sessions"),
    ("gemini", ".gemini/projects.json .gemini/tmp"),
    ("opencode", ".local/share/opencode/opencode.db*"),
];
const NOT_RUNNING: &str = "Docker is on this Mac but not running.";
const NONE: &str = "Containers need Docker, and it isn't on this Mac.";

fn image(kind: &str) -> String {
    format!("assieme-agent-{kind}:1")
}

/// Whether the recipe installs this kind: one it has no line for could only fail to build.
pub fn supports(kind: &str) -> bool {
    DOCKERFILE.contains(&format!("\n      {kind}) "))
}

fn docker() -> Option<PathBuf> {
    crate::setup::agent_path("docker")
}

fn ok(docker: &Path, args: &[&str]) -> bool {
    let mut cmd = Command::new(docker);
    cmd.args(args);
    crate::setup::run(cmd, None, Duration::from_secs(5)).ok().flatten().is_some_and(|o| o.status.success())
}

/// `{tool, running, image_ready}`.
pub fn state(kind: &str) -> Value {
    let Some(d) = docker() else { return json!({"tool": null, "running": false, "image_ready": false}) };
    let running = ok(&d, &["info"]);
    json!({"tool": "docker", "running": running, "image_ready": running && ok(&d, &["image", "inspect", &image(kind)])})
}

/// Why an agent of this kind can't start in a container now, in Paper's words, or None.
pub fn problem(kind: &str) -> Option<String> {
    let s = state(kind);
    if s["tool"].is_null() {
        return Some(NONE.into());
    }
    if s["running"] != true {
        return Some(NOT_RUNNING.into());
    }
    (s["image_ready"] != true).then(|| {
        format!(
            "The container for {} is not built yet. Choose Download and build in Add agent.",
            crate::launch::name_of(kind)
        )
    })
}

/// The shell command that builds this kind's image (shown and run in a setup terminal).
pub fn build_command(kind: &str) -> Result<String, ContainerError> {
    let docker = docker().ok_or_else(|| ContainerError(NONE.into()))?;
    let recipe = crate::quiet::state_dir().join("container");
    // The Linux asm that the app carries beside the core, for the image's CPU (Docker here runs this Mac's own).
    let linux = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            Some(exe.parent()?.parent()?.join("Resources/linux").join(std::env::consts::ARCH).join("assieme-core"))
        })
        .filter(|p| p.is_file())
        .ok_or_else(|| ContainerError("Assieme's program for containers is missing; update Assieme.".into()))?;
    std::fs::create_dir_all(&recipe)
        .and_then(|()| std::fs::write(recipe.join("Dockerfile"), DOCKERFILE))
        .and_then(|()| std::fs::copy(&linux, recipe.join("asm")).map(drop))
        .map_err(|e| ContainerError(format!("Couldn't write the container recipe: {e}.")))?;
    let kind_arg = format!("KIND={kind}");
    let words = [
        docker.to_string_lossy().as_ref(),
        "build",
        "-t",
        &image(kind),
        "--build-arg",
        &kind_arg,
        &recipe.to_string_lossy(),
    ]
    .map(|w| shlex::try_quote(w).map_or_else(|_| w.to_string(), |q| q.into_owned()));
    Ok(words.join(" "))
}

/// The project an agent's copy belongs to (<project>/.assieme/worktrees/<role>), as a short name for its volume.
fn project_key(path: &str) -> String {
    let project = path.split("/.assieme/worktrees/").next().unwrap_or(path);
    let real = std::fs::canonicalize(project).unwrap_or_else(|_| project.into());
    format!("{:x}", Sha256::digest(real.to_string_lossy().as_bytes()))[..12].to_string()
}

/// `docker run` around the agent's own command line. `inner` and `env` are what `launch` built for it.
pub fn run_argv(
    role: &Role,
    inner: &[String],
    env: &BTreeMap<String, String>,
    path: &str,
    terminal: &str,
    bridge: Option<&str>,
) -> Vec<String> {
    let docker = docker().map_or_else(|| "docker".into(), |d| d.to_string_lossy().into_owned());
    let mut a: Vec<String> = [&docker[..], "run", "--rm", "-it", "--init", "--name"].map(String::from).into();
    let mode = if crate::permissions::read_only(role) { ":ro" } else { "" };
    a.extend([format!("assieme-{terminal}"), "-v".into(), format!("{path}:{path}{mode}"), "-w".into(), path.into()]);
    // one per project: no agent reads another's
    a.extend(["-v".into(), format!("assieme-home-{}-{}:{HOME}", role.agent, project_key(path))]);
    if role.share_signin {
        for rel in SIGNIN.iter().filter(|(k, _)| *k == role.agent).flat_map(|(_, files)| *files) {
            let mine = Path::new(&crate::rules::home()).join(rel);
            if mine.is_file() {
                a.extend(["-v".into(), format!("{}:{HOME}/{rel}:ro", mine.display())]);
            }
        }
    }
    let mut env = env.clone();
    if let Some(b) = bridge {
        env.insert("ASSIEME_BRIDGE".into(), format!("{HOST}:{b}")); // 'port/ticket'
    }
    a.extend(env.iter().flat_map(|(k, v)| ["-e".to_string(), format!("{k}={v}")]));
    a.push(image(&role.agent));
    a.extend(inner.iter().cloned());
    a
}

/// The home volume in `docker ps`'s mounts, and the kind of agent it is for.
fn home_volume(mounts: &str) -> Option<(&str, &str)> {
    let volume = mounts.split(',').find(|m| m.starts_with("assieme-home-"))?;
    let (kind, key) = volume.strip_prefix("assieme-home-")?.split_once('-')?;
    (LOGS.iter().any(|(k, _)| *k == kind) && key.bytes().all(|b| b.is_ascii_hexdigit())).then_some((volume, kind))
}

/// The last day's logs of the agents in containers: (kind, a copy of the home folder with only its logs). The copies
/// stay for a day, as a container is gone once its agent ends.
// shortcut: copies the day's logs whole at each call, upgrade to only their new lines when a day's logs get large
pub fn logs() -> Vec<(String, PathBuf)> {
    static ONE: Mutex<()> = Mutex::new(());
    let state = crate::quiet::state_dir();
    let copies = state.join("container-logs");
    // no image was ever built on this Mac, or another call copies now
    if let (true, Some(docker), Ok(_one)) = (state.join("container").is_dir(), docker(), ONE.try_lock()) {
        let mut cmd = Command::new(&docker);
        cmd.args(["ps", "--no-trunc", "--filter", "name=^assieme-", "--format", "{{.Names}}\t{{.Mounts}}"]);
        let out = crate::setup::run(cmd, None, Duration::from_secs(5)).ok().flatten();
        let out = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        // agents of one kind and project share a volume
        let volumes: BTreeMap<&str, (&str, &str)> = out
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .filter_map(|(name, mounts)| home_volume(mounts).map(|(volume, kind)| (volume, (name, kind))))
            .collect();
        for (volume, (name, kind)) in volumes {
            let to = copies.join(volume);
            let from = LOGS.iter().find(|(k, _)| *k == kind).map_or("", |(_, from)| from);
            if std::fs::create_dir_all(&to).is_err() {
                continue;
            }
            let mut cmd = Command::new("sh");
            cmd.args(["-c", "\"$1\" exec \"$2\" sh -c \"$3\" | tar -xf - -C \"$4\"", "sh"]).arg(&docker).arg(name);
            cmd.arg(format!("cd && find {from} -type f -mtime -1 -print0 2>/dev/null | tar --null -cf - -T -"))
                .arg(&to);
            let _ = crate::setup::run(cmd, None, Duration::from_secs(15)); // the last copy is read when this one fails
        }
        if copies.is_dir() {
            let mut cmd = Command::new("find");
            cmd.arg(&copies).args(["-type", "f", "-mtime", "+1", "-delete"]);
            let _ = crate::setup::run(cmd, None, Duration::from_secs(5));
        }
    }
    let Ok(all) = std::fs::read_dir(&copies) else { return vec![] };
    all.flatten().filter_map(|e| Some((home_volume(e.file_name().to_str()?)?.1.to_string(), e.path()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_only_agent_cannot_write_to_its_copy() {
        let mount = |level: &str| {
            let role = Role { level: Some(level.into()), ..Role::new("r", "claude") };
            run_argv(&role, &[], &BTreeMap::new(), "/w/r", "t", None)[8].clone()
        };
        assert_eq!(mount("read-only"), "/w/r:/w/r:ro");
        assert_eq!(mount("safe"), "/w/r:/w/r");
    }

    #[test]
    fn dockerfile_has_asm_and_no_python() {
        let recipe = super::DOCKERFILE.to_lowercase();
        assert!(recipe.contains("copy asm /usr/local/bin/asm"));
        assert!(!recipe.contains("pip") && !recipe.contains("python"));
    }
}
