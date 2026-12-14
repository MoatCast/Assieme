//! A program Assieme started as Claude Code or Codex: it shows recorded prompts (`tests/data/prompts`) when told to,
//! and logs each byte it receives.

use super::framed::Viewer;
use super::{Session, get, script, wait_until};
use serde_json::json;
use std::path::PathBuf;
use std::time::Duration;

pub struct Agent {
    pub t: String,
    kind: &'static str,
    dir: PathBuf,
    shown: usize,
}

/// Started the way Assieme starts one: its label, and reports as `app=agent`, like its hook.
pub fn agent(s: &Session, kind: &'static str, screen: &str) -> Agent {
    let dir = s.root.join(format!("agent-{kind}"));
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.display();
    let body = format!(
        "stty raw -echo; r state=idle:app=agent; : > {d}/log; \
         (while :; do if [ -e {d}/show ]; then mv {d}/show {d}/now; cat {d}/now; fi; sleep 0.02; done) & \
         while :; do dd bs=1 count=1 2>/dev/null | od -An -tx1 >> {d}/log; done"
    );
    let label = format!("assieme.kind={kind}");
    let t = s.json(&["run", "--bg", "--label", &label, "sh", "-c", &script(s, &body)]);
    let mut agent = Agent { t: t["address"].as_str().unwrap().into(), kind, dir, shown: 0 };
    agent.show(s, screen);
    agent
}

impl Agent {
    /// A person's terminal window on it, as large as the recordings.
    pub fn person(&self, s: &Session) -> Viewer {
        Viewer::attach(s, &self.t, 100, 30, json!({}))
    }

    /// Draws a recorded screen; returns once the core has it. Its state stays the one it last reported.
    pub fn show(&mut self, s: &Session, screen: &str) {
        self.show_as(s, screen, "idle");
    }

    pub fn show_as(&mut self, s: &Session, screen: &str, state: &str) {
        let path = format!("{}/tests/data/prompts/{}/{screen}.vt", env!("CARGO_MANIFEST_DIR"), self.kind);
        self.draw(s, &without_reports(&std::fs::read(path).unwrap()), state);
    }

    /// Draws `screen`, the bytes a program would write.
    pub fn draw(&mut self, s: &Session, screen: &[u8], state: &str) {
        self.shown += 1;
        let title = format!("screen {}", self.shown);
        let mut paint = b"\x1bc".to_vec();
        paint.extend(screen);
        paint.extend(format!("\x1b]7501;state={state}:app=agent\x1b\\\x1b]2;{title}\x07").bytes());
        std::fs::write(self.dir.join("next"), paint).unwrap();
        std::fs::rename(self.dir.join("next"), self.dir.join("show")).unwrap();
        wait_until(&format!("{title} of {}", self.kind), || get(s, &self.t)["title"] == title.as_str());
    }

    /// What it received, as hex bytes: `61 0d`. The marks around a paste are left out.
    pub fn got(&self) -> String {
        let log = std::fs::read_to_string(self.dir.join("log")).unwrap_or_default();
        let bytes = log.split_whitespace().collect::<Vec<_>>().join(" ");
        bytes.replace("1b 5b 32 30 30 7e ", "").replace("1b 5b 32 30 31 7e ", "")
    }

    pub fn gets(&self, bytes: &str) {
        wait_until(&format!("{bytes} received"), || self.got().contains(bytes));
    }

    /// The person presses `keys`; returns once the program has them, and after `screen` is drawn.
    pub fn typed(&mut self, s: &Session, person: &mut Viewer, keys: &[u8], screen: &str) {
        let before = self.got().split_whitespace().count();
        person.typed(keys);
        wait_until("the keys received", || self.got().split_whitespace().count() >= before + keys.len());
        self.show(s, screen);
    }

    /// Draws `screen` this long after it got its `nth` Enter.
    pub fn show_after_enter(&mut self, s: &Session, nth: usize, wait: Duration, screen: &str) {
        wait_until("Enter", || self.got().split_whitespace().filter(|b| *b == "0d").count() >= nth);
        std::thread::sleep(wait);
        self.show(s, screen);
    }
}

/// A recording also holds the agent's own status reports: here only the fake reports, and as Assieme's hook.
fn without_reports(recording: &[u8]) -> Vec<u8> {
    let mut out = recording.to_vec();
    let at = |bytes: &[u8], what: &[u8]| bytes.windows(what.len()).position(|w| w == what);
    while let Some(start) = at(&out, b"\x1b]7501;") {
        let end = start + at(&out[start..], b"\x1b\\").expect("a whole report") + 2;
        out.drain(start..end);
    }
    out
}
