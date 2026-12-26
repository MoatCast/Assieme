//! The shared team brief: one small file per team with the goal, the person's rules and the decisions they made.
//!
//! Every agent gets it in its first message and can read it again with the `team_brief` tool, so a question the person
//! has answered once isn't asked twice. Kept by team name, so it outlives a restart of the team and of the brain.
use crate::prelude::*;
use crate::util;
use serde_json::json;
use sha2::{Digest, Sha256};

pub const READ_FIRST: &str = "Before you ask the person anything, call team_brief: the answer may be there already.";
const KEEP: usize = 50; // decisions; the oldest go first
const SAME_ANSWER_MS: i64 = 300_000;

/// The brain serves each call on its own thread.
static WRITE: Mutex<()> = Mutex::new(());

fn safe(team: &str) -> String {
    team.chars().map(|c| if c.is_alphanumeric() || "_.-".contains(c) { c } else { '-' }).collect()
}

fn file(team: &str) -> PathBuf {
    crate::quiet::state_dir().join("briefs").join(format!("{}.json", safe(team)))
}

/// How many team rules the team in `folder` was started with; None without a readable team.toml.
fn rule_count(folder: &Path) -> Option<usize> {
    let file: toml::Table = toml::from_str(&std::fs::read_to_string(folder.join("team.toml")).ok()?).ok()?;
    let chosen =
        file.get("practices").map_or_else(|| Ok(Map::new()), |p| serde_json::from_value(serde_json::to_value(p)?));
    Some(crate::preset::rule_total(&chosen.ok()?))
}

fn clip(text: &str, max: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// `{goal, rules, decisions, rule_count}`; rule_count is the team rules it was started with, null without a team.toml.
pub fn load(team: &str) -> Value {
    let got = crate::quiet::read_json(&file(team), json!({}));
    let decisions: Vec<&Value> = got["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| !util::text(d, "q").is_empty() && !util::text(d, "a").is_empty())
        .collect();
    let rule_count =
        Some(safe(team)).filter(|n| !n.starts_with('.')).and_then(|n| rule_count(&crate::newteam::teams_dir().join(n)));
    json!({"goal": util::text(&got, "goal"), "rules": util::text(&got, "rules"), "decisions": decisions, "rule_count": rule_count})
}

/// Reads the brief, lets `edit` change it (false: it did not), and writes it back.
fn change(team: &str, edit: impl FnOnce(&mut Value) -> bool) -> Result<Option<Value>, BrainError> {
    let _one = util::lock(&WRITE);
    let mut b = load(team);
    if !edit(&mut b) {
        return Ok(None);
    }
    crate::quiet::write_json(&file(team), &b).map_err(|e| BrainError::new(e.to_string()))?;
    Ok(Some(b))
}

/// Set the goal, the rules or both; None leaves that part as it is.
pub fn save(team: &str, goal: Option<&str>, rules: Option<&str>) -> Result<Value, BrainError> {
    change(team, |b| {
        for (k, v, max) in [("goal", goal, 2000), ("rules", rules, 4000)] {
            if let Some(v) = v {
                b[k] = json!(v.trim().chars().take(max).collect::<String>());
            }
        }
        true
    })
    .map(|b| b.unwrap_or_default())
}

/// One decision. `by` is who wrote it down: "you" when the brain saw the person's answer, "agent" when the agent
/// reported it. The same question again replaces its earlier answer. None when an agent's record repeats an answer
/// the person gave a moment ago. `options`: the answers the question offered, for the brief's Dropdown.
pub fn add(
    team: &str,
    role: &str,
    question: &str,
    answer: &str,
    options: &[String],
    by: &str,
    now: Option<Timestamp>,
) -> Result<Option<Value>, BrainError> {
    let (q, a) = (clip(question, 300), clip(answer, 500));
    if q.is_empty() || a.is_empty() {
        return Err(BrainError::new("A decision needs the question and the answer."));
    }
    let ms = now.unwrap_or_else(Timestamp::now).as_millisecond();
    change(team, |b| {
        let mut decisions: Vec<Value> = b["decisions"].as_array().cloned().unwrap_or_default();
        // an agent that saves the answer it was just given: it is here already. In other words it is saved twice, which
        // costs a line; a decision of its own must never be lost.
        let words = |t: &str| {
            t.to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(String::from)
                .collect::<Vec<_>>()
        };
        let said = words(&a);
        if by == "agent"
            && decisions.iter().any(|d| {
                let soon = ms - d["ms"].as_i64().unwrap_or(0) < SAME_ANSWER_MS;
                d["role"] == role && d["by"] == "you" && soon && words(util::text(d, "a")) == said
            })
        {
            return false;
        }
        decisions.retain(|d| util::text(d, "q").to_lowercase() != q.to_lowercase());
        let id = crate::util::hex(&Sha256::digest(format!("{q}{ms}"))[..5]);
        let mut d = json!({"id": id, "q": q, "a": a, "role": role, "by": by, "ms": ms});
        if !options.is_empty() {
            d["options"] = json!(options.iter().map(|o| clip(o, 500)).collect::<Vec<_>>());
        }
        decisions.push(d);
        let drop = decisions.len().saturating_sub(KEEP);
        b["decisions"] = Value::Array(decisions.split_off(drop));
        true
    })
}

pub fn remove(team: &str, id: &str) -> Result<Value, BrainError> {
    change(team, |b| {
        b["decisions"] = b["decisions"].as_array().into_iter().flatten().filter(|d| d["id"] != id).cloned().collect();
        true
    })
    .map(|b| b.unwrap_or_default())
}

/// The person changes a decision's answer from its Dropdown: one of the answers the question offered, when it offered
/// any. The decision keeps its question, agent and time; agents read the new answer in the brief.
pub fn answer(team: &str, id: &str, answer: &str) -> Result<Value, BrainError> {
    let a = clip(answer, 500);
    if a.is_empty() {
        return Err(BrainError::new("Choose an answer."));
    }
    let mut why = None;
    let got = change(team, |b| {
        let Some(d) = b["decisions"].as_array_mut().into_iter().flatten().find(|d| d["id"] == id) else {
            why = Some("This decision was removed.");
            return false;
        };
        let offered = d["options"].as_array().filter(|o| !o.is_empty());
        if offered.is_some_and(|o| !o.iter().any(|x| x.as_str() == Some(a.as_str()))) {
            why = Some("Choose one of the answers the question offered.");
            return false;
        }
        d["a"] = json!(a);
        d["by"] = json!("you");
        true
    })?;
    got.ok_or_else(|| BrainError::new(why.unwrap_or("This decision was removed.")))
}

/// What agents read, or "" while the brief is empty. `goal` false for a first message (see `team::send_brief`).
pub fn text(team: &str, goal: bool) -> String {
    let b = load(team);
    let lines = |by_you: bool| -> String {
        let all = b["decisions"].as_array().into_iter().flatten().filter(|d| (d["by"] == "you") == by_you);
        all.map(|d| format!("- {} -> {}", util::text(d, "q"), util::text(d, "a"))).collect::<Vec<_>>().join("\n")
    };
    // an agent's own notes can be about another agent, or out of date: whoever reads the brief gets them, named as such
    let (yours, noted) = (lines(true), if goal { lines(false) } else { String::new() });
    let parts: Vec<String> = [
        (goal && !util::text(&b, "goal").is_empty()).then(|| format!("Goal: {}", util::text(&b, "goal"))),
        (!util::text(&b, "rules").is_empty()).then(|| format!("Rules from the person:\n{}", util::text(&b, "rules"))),
        (!yours.is_empty()).then(|| format!("Decisions the person already made:\n{yours}")),
        (!noted.is_empty()).then(|| format!("Decisions agents wrote down:\n{noted}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("Team brief, shared by every agent in this team:\n{}", parts.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_count_is_the_rules_the_team_has_on() {
        let dir = std::env::temp_dir().join(format!("brief-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let team = "name = \"shop\"\n\n[[role]]\nname = \"dev\"\nagent = \"claude\"\njob = \"builds\"\n";
        std::fs::write(dir.join("team.toml"), team).unwrap();
        let all = crate::preset::rule_total(&Map::new());
        assert!(all > crate::preset::rules_on(&Map::new()).len(), "the basics count too, as in New team");
        assert_eq!(rule_count(&dir), Some(all));
        std::fs::write(dir.join("team.toml"), format!("{team}\n[practices]\nreport-line = false\n")).unwrap();
        assert_eq!(rule_count(&dir), Some(all - 1));
        assert_eq!(rule_count(&dir.join("missing")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Only what the person decided is told as theirs, and a new agent's first message has nothing else.
    #[test]
    fn an_agents_own_note_is_not_the_persons_decision() {
        let _env = util::lock(&crate::testkit::ENV);
        let tmp = crate::testkit::Temp::new();
        tmp.set_env();
        add("shop", "planner", "Restart idler?", "No, it was stopped on purpose", &[], "agent", None).unwrap();
        assert_eq!(text("shop", false), "");
        add("shop", "builder", "Which port?", "8080", &[], "you", None).unwrap();
        let head = "Team brief, shared by every agent in this team:\nDecisions the person already made:\n- Which port? -> 8080";
        assert_eq!(text("shop", false), head);
        let noted = "Decisions agents wrote down:\n- Restart idler? -> No, it was stopped on purpose";
        assert_eq!(text("shop", true), format!("{head}\n{noted}"));
    }

    /// Its own decision is kept soon after an answer from the person; only that answer, saved again, is not.
    #[test]
    fn an_agents_own_decision_is_kept_after_the_persons_answer() {
        let _env = util::lock(&crate::testkit::ENV);
        let tmp = crate::testkit::Temp::new();
        tmp.set_env();
        add("shop", "builder", "Which port?", "8080", &[], "you", None).unwrap();
        assert!(add("shop", "builder", "Port to use", "8080.", &[], "agent", None).unwrap().is_none());
        assert!(
            add("shop", "builder", "Which date library?", "jiff, as the core has it", &[], "agent", None)
                .unwrap()
                .is_some()
        );
        assert!(text("shop", true).contains("- Which date library? -> jiff, as the core has it"));
    }

    /// A decision keeps the answers its question offered; the person picks another of them, and only one of them.
    #[test]
    fn a_decision_answer_changes_to_one_it_offered() {
        let _env = util::lock(&crate::testkit::ENV);
        let tmp = crate::testkit::Temp::new();
        tmp.set_env();
        let options = ["Behind a flag".to_string(), "To main".to_string()];
        let got =
            add("shop", "builder-1", "Where does it ship?", "Behind a flag", &options, "you", None).unwrap().unwrap();
        let id = got["decisions"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(got["decisions"][0]["options"], json!(options));
        let b = answer("shop", &id, "To main").unwrap();
        assert_eq!(
            (b["decisions"][0]["a"].as_str(), b["decisions"][0]["role"].as_str()),
            (Some("To main"), Some("builder-1"))
        );
        assert!(answer("shop", &id, "Somewhere else").unwrap_err().message.contains("offered"));
        assert!(answer("shop", "gone", "To main").unwrap_err().message.contains("removed"));
        let free = add("shop", "reviewer", "Name?", "cart", &[], "agent", None).unwrap().unwrap();
        let free_id = free["decisions"][1]["id"].as_str().unwrap().to_string();
        assert_eq!(answer("shop", &free_id, "basket").unwrap()["decisions"][1]["a"], "basket");
    }
}
