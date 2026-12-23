//! What a team's agents found: the problems they report, and their teammates' checks of them. Kept in one small file,
//! like the board. Every text and path here is an agent's word, so a path is kept only when it stays in the team's copies.
use crate::ladder::window::scrub_secrets;
use crate::prelude::*;
use crate::quiet;
use crate::util::{and_list, lock, text, words};
use serde_json::json;
use std::path::Component;

const PRIORITIES: [&str; 3] = ["high", "medium", "low"];
const RESULTS: [&str; 4] = ["confirmed", "not_reproduced", "fixed", "not_fixed"];
const MAX_TITLE: usize = 115; // "Fix: " and the title fit a card's title
const MAX_EXPLANATION: usize = 500;
const MAX_EVIDENCE: usize = 300;
const CODE_LINES: usize = 4;
const MAX_CODE_LINE: usize = 300; // a minified file has all its code on one line
const MAX_FILE: u64 = 5_000_000;
static WRITE: Mutex<()> = Mutex::new(()); // the brain serves each call on its own thread

fn file() -> PathBuf {
    quiet::path(&["findings.json"])
}

fn of(everything: &Value, team: &str) -> Value {
    match &everything[team] {
        t if t["findings"].is_array() && t["next"].is_i64() => t.clone(),
        _ => json!({"next": 1, "findings": []}),
    }
}

/// Change one team's findings. Nothing is written when the change fails.
fn edit<T>(team: &str, change: impl FnOnce(&mut Value) -> Result<T, BrainError>) -> Result<T, BrainError> {
    let _one = lock(&WRITE);
    let mut everything = crate::fixes::obj(quiet::read_json(&file(), json!({})));
    let mut t = of(&Value::Object(everything.clone()), team);
    let got = change(&mut t)?;
    everything.insert(team.into(), t);
    quiet::write_json(&file(), &Value::Object(everything)).map_err(|e| BrainError::new(e.to_string()))?;
    Ok(got)
}

/// A team's findings as they are stored, oldest first.
pub fn all(team: &str) -> Vec<Value> {
    of(&quiet::read_json(&file(), json!({})), team)["findings"].as_array().cloned().unwrap_or_default()
}

/// A new team has no findings yet, and counts them from 1.
pub fn fresh(team: &str) {
    let _ = edit(team, |t| {
        *t = json!({"next": 1, "findings": []});
        Ok(())
    });
}

fn needs(tool: &str, k: &str) -> BrainError {
    BrainError::new(format!("{tool} needs {k}. Send the call again with every field."))
}

fn said<'a>(tool: &str, p: &'a Value, k: &str) -> Result<&'a str, BrainError> {
    Some(text(p, k).trim()).filter(|t| !t.is_empty()).ok_or_else(|| needs(tool, k))
}

fn one_of<'a>(tool: &str, p: &'a Value, k: &str, known: &[&str]) -> Result<&'a str, BrainError> {
    said(tool, p, k).ok().filter(|v| known.contains(v)).ok_or_else(|| needs(tool, k))
}

fn number(tool: &str, p: &Value, k: &str) -> Result<i64, BrainError> {
    p[k].as_i64().filter(|n| *n > 0).ok_or_else(|| needs(tool, k))
}

fn fits(k: &str, text: &str, limit: usize) -> Result<(), BrainError> {
    match text.chars().count() {
        n if n > limit => Err(BrainError::new(format!(
            "{k} can have up to {limit} characters and this one has {n}. Send the call again with a shorter one."
        ))),
        _ => Ok(()),
    }
}

/// The file's path in the copy that holds it, and the file itself when a copy has it. None for a path that leads out
/// of the team's copies, by `..` or through a link, or that is a folder.
fn place(file: &str, copies: &[&str]) -> Option<(String, Option<PathBuf>)> {
    let roots: Vec<PathBuf> =
        copies.iter().filter(|c| !c.is_empty()).map(|c| PathBuf::from(quiet::real(c))).filter(|r| r.is_dir()).collect();
    let file = quiet::expanduser(file);
    let mut absent = None;
    for root in &roots {
        let full = PathBuf::from(quiet::real(&root.join(&file).to_string_lossy()));
        // the deepest: a copy can be inside the project, which is another agent's copy
        let copy = roots.iter().filter(|r| full.starts_with(r)).max_by_key(|r| r.as_os_str().len())?;
        // what does not exist is not resolved: a `..` or a link left in it can lead out later
        if full.is_dir()
            || full.components().any(|c| c == Component::ParentDir)
            || full.ancestors().any(Path::is_symlink)
        {
            return None;
        }
        let inside = full.strip_prefix(copy).ok()?.to_string_lossy().into_owned();
        if full.is_file() {
            return Some((inside, Some(full)));
        }
        absent.get_or_insert((inside, None));
    }
    absent
}

/// The lines a finding is about, without their secrets; null when the file has no such line.
fn code(path: &Path, line: i64) -> Value {
    if !std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_FILE) {
        return Value::Null;
    }
    let Ok(bytes) = std::fs::read(path) else { return Value::Null };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let from = usize::try_from(line - 1).unwrap_or(usize::MAX);
    if from >= lines.len() {
        return Value::Null;
    }
    let to = lines.len().min(from + CODE_LINES);
    // a private key that starts higher up is only known by its first line
    let key = lines[..from].iter().rposition(|l| l.contains("PRIVATE KEY-----"));
    let start = key.filter(|i| lines[*i].contains("-----BEGIN ")).unwrap_or(from);
    let clean = scrub_secrets(&lines[start..to].join("\n"));
    let clean: Vec<&str> = clean.split('\n').collect();
    let shown: Vec<String> = if clean.len() == to - start {
        clean[from - start..].iter().map(|l| l.chars().take(MAX_CODE_LINE).collect()).collect()
    } else {
        vec!["<secret>".into()] // one secret over several lines: which line each other text was on is lost
    };
    json!({"from": line, "lines": shown})
}

/// An agent reports a problem. `copies`: the folders of the team's agents, the reporting agent's first.
pub fn report(team: &str, by: &str, copies: &[&str], p: &Value, now: Option<Timestamp>) -> Result<Value, BrainError> {
    const TOOL: &str = "report_finding";
    let title = words(said(TOOL, p, "title")?).join(" ");
    let priority = one_of(TOOL, p, "priority", &PRIORITIES)?;
    let file = said(TOOL, p, "file")?;
    let line = number(TOOL, p, "line")?;
    let explanation = said(TOOL, p, "explanation")?;
    fits("title", &title, MAX_TITLE)?;
    fits("explanation", explanation, MAX_EXPLANATION)?;
    let (inside, found) =
        place(file, copies).ok_or_else(|| BrainError::new(format!("{file} is not a file in this project.")))?;
    let code = found.map_or(Value::Null, |f| code(&f, line));
    let at = now.unwrap_or_else(Timestamp::now).as_millisecond();
    edit(team, |t| {
        let f = json!({"id": t["next"], "title": title, "priority": priority, "file": inside, "line": line,
                       "explanation": explanation, "code": code, "by": by, "at_ms": at, "checks": []});
        t["next"] = json!(t["next"].as_i64().unwrap_or(1) + 1);
        t["findings"].as_array_mut().into_iter().for_each(|all| all.push(f.clone()));
        Ok(f)
    })
}

/// An agent says what it saw when it tried a finding, or its fix, itself.
pub fn check(team: &str, by: &str, p: &Value, now: Option<Timestamp>) -> Result<Value, BrainError> {
    const TOOL: &str = "check_finding";
    let id = number(TOOL, p, "finding")?;
    let result = one_of(TOOL, p, "result", &RESULTS)?;
    let evidence = said(TOOL, p, "evidence")?;
    fits("evidence", evidence, MAX_EVIDENCE)?;
    let at = now.unwrap_or_else(Timestamp::now).as_millisecond();
    edit(team, |t| {
        let ids: Vec<String> = t["findings"].as_array().into_iter().flatten().map(|f| f["id"].to_string()).collect();
        let Some(f) = t["findings"].as_array_mut().into_iter().flatten().find(|f| f["id"] == id) else {
            let has = if ids.is_empty() { "none".into() } else { and_list(&ids, usize::MAX) };
            return Err(BrainError::new(format!("No finding {id} in this team. Its findings: {has}.")));
        };
        if f["by"] == by && ["confirmed", "not_reproduced"].contains(&result) {
            return Err(BrainError::new("You found it. Ask a teammate to check it."));
        }
        let c = json!({"by": by, "result": result, "evidence": evidence, "at_ms": at});
        f["checks"].as_array_mut().into_iter().for_each(|all| all.push(c.clone()));
        Ok(f.clone())
    })
}

/// "fixed" when the last agent that tried the fix said so.
fn state(f: &Value) -> &'static str {
    let tried = |c: &&Value| c["result"] == "fixed" || c["result"] == "not_fixed";
    let last = f["checks"].as_array().into_iter().flatten().rfind(tried);
    if last.is_some_and(|c| c["result"] == "fixed") { "fixed" } else { "open" }
}

/// What `list_findings` shows an agent.
pub fn listed(team: &str) -> Vec<Value> {
    let keys = ["id", "title", "priority", "file", "line", "explanation", "by", "checks"];
    let short = |f: &Value| {
        let mut out: Map<String, Value> = keys.iter().map(|k| (k.to_string(), f[*k].clone())).collect();
        out.insert("state".into(), state(f).into());
        Value::Object(out)
    };
    all(team).iter().map(short).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{Scratch, scratch};

    /// The copies of reviewer and builder; `auth/login.py` (45 lines) is in both.
    fn copies(s: &Scratch) -> [String; 2] {
        ["reviewer", "builder"].map(|name| {
            let dir = s.dir.join(name);
            std::fs::create_dir_all(dir.join("auth")).unwrap();
            let text: String = (1..=45).map(|n| format!("line {n}\n")).collect();
            std::fs::write(dir.join("auth/login.py"), text).unwrap();
            dir.to_string_lossy().into_owned()
        })
    }

    fn found(file: &str, line: i64) -> Value {
        json!({"title": "The password is logged", "priority": "high", "file": file, "line": line, "explanation": "Anyone who reads the log has it."})
    }

    fn send(copies: &[String; 2], p: &Value) -> Result<Value, BrainError> {
        report("crew", "reviewer", &[&copies[0], &copies[1]], p, None)
    }

    #[test]
    fn a_missing_field_is_named() {
        let s = scratch("findings-fields");
        let c = copies(&s);
        let without = |p: &Value, k: &str, v: Value| {
            let mut p = p.clone();
            p[k] = v;
            p
        };
        let good = found("auth/login.py", 42);
        let mut bad: Vec<(&str, Value)> =
            vec![("priority", json!("urgent")), ("line", json!(0)), ("title", json!("  "))];
        bad.extend(["title", "priority", "file", "line", "explanation"].map(|k| (k, Value::Null)));
        for (k, v) in bad {
            let e = send(&c, &without(&good, k, v)).unwrap_err().message;
            assert_eq!(e, format!("report_finding needs {k}. Send the call again with every field."));
        }
        send(&c, &good).unwrap();
        let good = json!({"finding": 1, "result": "confirmed", "evidence": "The log shows it."});
        let mut bad: Vec<(&str, Value)> = vec![("result", json!("maybe"))];
        bad.extend(["finding", "result", "evidence"].map(|k| (k, Value::Null)));
        for (k, v) in bad {
            let e = check("crew", "builder", &without(&good, k, v), None).unwrap_err().message;
            assert_eq!(e, format!("check_finding needs {k}. Send the call again with every field."));
        }
        assert_eq!(all("crew").len(), 1);
        assert_eq!(all("crew")[0]["checks"], json!([]));
    }

    #[test]
    fn a_long_text_is_refused_with_its_limit() {
        let s = scratch("findings-limits");
        let c = copies(&s);
        let mut p = found("auth/login.py", 42);
        (p["title"], p["explanation"]) = (json!("é".repeat(115)), json!("x".repeat(500)));
        send(&c, &p).unwrap();
        for (k, limit) in [("title", 115), ("explanation", 500)] {
            let mut p = p.clone();
            p[k] = json!("x".repeat(limit + 1));
            let e = send(&c, &p).unwrap_err().message;
            assert!(e.contains(k) && e.contains(&format!("{limit} characters")), "{e}");
        }
        let check = |n: usize| {
            check("crew", "builder", &json!({"finding": 1, "result": "confirmed", "evidence": "x".repeat(n)}), None)
        };
        check(300).unwrap();
        assert!(check(301).unwrap_err().message.contains("300 characters"));
    }

    #[test]
    fn a_finding_keeps_its_place_and_code() {
        let s = scratch("findings-code");
        let c = copies(&s);
        let f = send(&c, &found("auth/login.py", 42)).unwrap();
        assert_eq!((&f["file"], &f["line"], &f["by"]), (&json!("auth/login.py"), &json!(42), &json!("reviewer")));
        assert_eq!(f["code"], json!({"from": 42, "lines": ["line 42", "line 43", "line 44", "line 45"]}));
        assert_eq!(send(&c, &found("auth/login.py", 46)).unwrap()["code"], Value::Null);
        let f = send(&c, &found(&format!("{}/auth/login.py", c[0]), 45)).unwrap();
        assert_eq!((&f["file"], &f["code"]["lines"]), (&json!("auth/login.py"), &json!(["line 45"])));
        assert_eq!(all("crew").last(), Some(&f));
        assert!(all("other").is_empty());
    }

    #[test]
    fn a_findings_code_holds_no_secret() {
        let s = scratch("findings-secret");
        let c = copies(&s);
        let key = "-----BEGIN PRIVATE KEY-----\nMIIabc\nMIIdef\nMIIghi\nMIIjkl\n-----END PRIVATE KEY-----\n";
        std::fs::write(s.dir.join("reviewer/env"), format!("PORT=80\nAPI_KEY=hunter2hunter2\n{key}DEBUG=1\n")).unwrap();
        for line in 1..=8 {
            let code = send(&c, &found("env", line)).unwrap()["code"].to_string();
            assert!(!code.contains("hunter2") && !code.contains("MII"), "line {line}: {code}");
        }
        assert_eq!(send(&c, &found("env", 9)).unwrap()["code"]["lines"], json!(["DEBUG=1"]));
    }

    #[test]
    fn a_path_outside_the_team_is_refused() {
        let s = scratch("findings-outside");
        let c = copies(&s);
        std::fs::write(s.dir.join("private"), "secret\n").unwrap();
        let link = |to: &str, name: &str| std::os::unix::fs::symlink(s.dir.join(to), s.dir.join("reviewer").join(name));
        link("private", "notes.txt").unwrap();
        link("not-there-yet", "later.txt").unwrap();
        link("", "up").unwrap();
        let elsewhere = s.dir.join("private").to_string_lossy().into_owned();
        for file in [
            "../../.ssh/config",
            "../private",
            "no-such-folder/../../private",
            "~/.ssh/config",
            &elsewhere,
            "notes.txt",
            "later.txt",
            "up/private",
            "auth",
        ] {
            let e = send(&c, &found(file, 1)).unwrap_err().message;
            assert_eq!(e, format!("{file} is not a file in this project."));
        }
        assert!(all("crew").is_empty());
    }

    #[test]
    fn a_file_only_a_teammate_has_is_kept() {
        let s = scratch("findings-teammate");
        let c = copies(&s);
        std::fs::create_dir_all(s.dir.join("builder/src")).unwrap();
        std::fs::write(s.dir.join("builder/src/new.py"), "one\ntwo\n").unwrap();
        for file in ["src/new.py", &format!("{}/src/new.py", c[1])] {
            let f = send(&c, &found(file, 2)).unwrap();
            assert_eq!((&f["file"], &f["code"]["lines"]), (&json!("src/new.py"), &json!(["two"])));
        }
        let f = send(&c, &found("src/gone.py", 2)).unwrap();
        assert_eq!((&f["file"], &f["code"]), (&json!("src/gone.py"), &Value::Null));
    }

    /// An agent that works in the project's own folder: its teammates' copies are inside that folder.
    #[test]
    fn a_copy_inside_the_project_is_the_teammates() {
        let s = scratch("findings-nested");
        let copy = s.dir.join("proj/.assieme/worktrees/builder");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(copy.join("new.py"), "one\n").unwrap();
        let (project, copy) = (s.dir.join("proj").to_string_lossy().into_owned(), copy.to_string_lossy().into_owned());
        for file in [".assieme/worktrees/builder/new.py", &format!("{copy}/new.py"), "new.py"] {
            let f = report("crew", "reviewer", &[&project, &copy], &found(file, 1), None).unwrap();
            assert_eq!((&f["file"], &f["code"]["lines"]), (&json!("new.py"), &json!(["one"])));
        }
    }

    #[test]
    fn another_agent_confirms() {
        let s = scratch("findings-check");
        let c = copies(&s);
        report("crew", "builder", &[&c[1]], &found("auth/login.py", 42), None).unwrap();
        let say = |by: &str, id: i64, result: &str| {
            check("crew", by, &json!({"finding": id, "result": result, "evidence": "I ran it."}), None)
        };
        for result in ["confirmed", "not_reproduced"] {
            let e = say("builder", 1, result).unwrap_err().message;
            assert_eq!(e, "You found it. Ask a teammate to check it.");
        }
        say("reviewer", 1, "confirmed").unwrap();
        assert_eq!(listed("crew")[0]["state"], "open");
        let f = say("reviewer", 1, "fixed").unwrap();
        let checks: Vec<_> = f["checks"].as_array().unwrap().iter().map(|c| (&c["by"], &c["result"])).collect();
        assert_eq!(checks, [(&json!("reviewer"), &json!("confirmed")), (&json!("reviewer"), &json!("fixed"))]);
        assert_eq!((&f["checks"][0]["evidence"], f["checks"][0]["at_ms"].is_i64()), (&json!("I ran it."), true));
        assert_eq!(listed("crew")[0]["state"], "fixed");
        say("reviewer", 1, "not_fixed").unwrap();
        assert_eq!(listed("crew")[0]["state"], "open");
        report("crew", "builder", &[&c[1]], &found("auth/login.py", 1), None).unwrap();
        let e = say("reviewer", 9, "confirmed").unwrap_err().message;
        assert!(e.contains('9') && e.contains("1 and 2"), "{e}");
    }

    #[test]
    fn a_new_team_has_no_old_findings() {
        let s = scratch("findings-fresh");
        let c = copies(&s);
        let p = found("auth/login.py", 42);
        send(&c, &p).unwrap();
        report("other", "reviewer", &[&c[0]], &p, None).unwrap();
        fresh("crew");
        assert!(all("crew").is_empty());
        assert_eq!(all("other").len(), 1);
        assert_eq!(send(&c, &p).unwrap()["id"], 1);
    }

    #[test]
    fn two_agents_report_at_once() {
        let s = scratch("findings-race");
        let c = copies(&s);
        std::thread::scope(|t| {
            for _ in 0..2 {
                t.spawn(|| (0..10).for_each(|_| drop(send(&c, &found("auth/login.py", 1)).unwrap())));
            }
        });
        let ids: Vec<i64> = all("crew").iter().filter_map(|f| f["id"].as_i64()).collect();
        assert_eq!(ids, (1..=20).collect::<Vec<_>>());
    }
}
