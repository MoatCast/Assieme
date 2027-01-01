//! Team presets: a folder with team.toml and one Markdown brief per role (briefs use the core's template format).
use crate::launch::d2;
use crate::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const AGENTS: &[&str] = &["claude", "codex", "gemini", "opencode", "cursor", "antigravity"];

pub const SCRIPTS: [&str; 3] = ["setup", "run", "archive"];
const PRACTICES: &str = include_str!("../assets/practices.toml");
const CRITIC: &str = include_str!("../assets/presets/briefs/critic.md");
const STEWARD_BRIEF: &str = include_str!("../assets/presets/briefs/steward.md");

#[derive(Debug, Clone, PartialEq)]
pub struct PresetError(pub String);

impl From<PresetError> for BrainError {
    fn from(e: PresetError) -> BrainError {
        BrainError::new(e.0)
    }
}

fn branch() -> String {
    "branch".into()
}

fn yes() -> bool {
    true
}

/// What the person changed in the lines Assieme writes for an agent, and the lines of their own.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lines {
    /// By the id of the rule Assieme's line comes from; an empty text is a line they deleted.
    pub changed: BTreeMap<String, String>,
    pub added: Vec<String>,
}

const LINE_MAX: usize = 2000;

/// The heading of the lines Assieme writes, at the end of an agent's instructions.
pub const LINES_HEAD: &str = "## Team practices";

impl Lines {
    /// `v` as the person's lines; null is none. None: it is something else, or too much to give an agent.
    pub fn read(v: &Value) -> Option<Lines> {
        if v.is_null() {
            return Some(Lines::default());
        }
        let l: Lines = serde_json::from_value(v.clone()).ok()?;
        let fits = l.added.len() <= 50 && l.changed.len() <= 50;
        (fits && l.changed.values().chain(&l.added).all(|t| t.chars().count() <= LINE_MAX)).then_some(l)
    }

    /// As it is saved: null when it changes no line.
    pub fn saved(&self) -> Value {
        let added: Vec<&String> = self.added.iter().filter(|t| !t.trim().is_empty()).collect();
        if self.changed.is_empty() && added.is_empty() {
            return Value::Null;
        }
        json!({"changed": self.changed, "added": added})
    }

    /// These lines after the default of the role went from `old` to `new`: a line that was the default's follows it, one
    /// the person wrote for this agent stays.
    pub fn follow(&self, old: &Lines, new: &Lines) -> Lines {
        let mut out = self.clone();
        for id in old.changed.keys().chain(new.changed.keys()) {
            if self.changed.get(id) == old.changed.get(id) {
                match new.changed.get(id) {
                    Some(t) => out.changed.insert(id.clone(), t.clone()),
                    None => out.changed.remove(id),
                };
            }
        }
        // the default's own added lines, in its order, then the agent's
        out.added.retain(|t| !old.added.contains(t) && !new.added.contains(t));
        let kept = |t: &&String| !old.added.contains(t) || self.added.contains(t);
        out.added.splice(0..0, new.added.iter().filter(kept).cloned());
        out
    }
}

/// One role of a saved team. In team.toml `brief` names the brief's file.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Role {
    pub name: String,
    pub agent: String,
    #[serde(rename = "brief")]
    pub brief_path: String,
    #[serde(skip)]
    pub brief: String,
    pub model: Option<String>,
    /// "branch" by default.
    #[serde(default = "branch")]
    pub checkout: String,
    pub parent: Option<String>,
    pub job: String,
    pub effort: Option<String>,
    /// Where it sits on the map of a big team.
    pub group: Option<String>,
    /// planner, builder, reviewer, tester; None for a custom role.
    pub kind: Option<String>,
    /// Paths in the project only this agent edits.
    pub owns: Vec<String>,
    /// safe, read-only or trusted. `load` gives one to an agent saved without it.
    pub level: Option<String>,
    /// The person's own: {decision, program, words}.
    pub rules: Vec<Value>,
    pub container: bool,
    pub share_signin: bool,
    /// The person opened the folders with passwords and keys to it. It holds at Full control only.
    pub secrets: bool,
    pub worktree: Option<String>,
    pub branch: Option<String>,
    pub resume: Option<String>,
    pub tools_off: Vec<String>,
    /// True by default.
    #[serde(default = "yes")]
    pub tools_new: bool,
    pub tools_known: Vec<String>,
    /// Private files of the project the person ticked at setup: copied into every agent's copy, never into git. The
    /// same on each role of a team, which is what keeps them when the team is saved again.
    pub private_files: Vec<String>,
    pub musician: Option<String>,
    pub lines: Lines,
    /// Never saved: this start picks up the agent's last conversation (Restart with these).
    #[serde(skip)]
    pub cont: bool,
    /// Never saved: this start takes its copy as it is, unsaved changes and all.
    #[serde(skip)]
    pub keep_changes: bool,
    /// Never saved: its permission questions go to the person (the ladder's staged runs record those waits). Team
    /// agents start in the agent's auto mode instead.
    #[serde(skip)]
    pub ask: bool,
}

impl Role {
    /// A role with Assieme's defaults: its own branch, newly installed tools on.
    pub fn new(name: &str, agent: &str) -> Role {
        Role { name: name.into(), agent: agent.into(), checkout: branch(), tools_new: true, ..Role::default() }
    }
}

/// A saved team.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Team {
    pub name: String,
    /// Where its team.toml is, so a brief sent later reads the team as it is then.
    pub folder: PathBuf,
    pub project: String,
    pub practices: Map<String, Value>,
    pub roles: Vec<Role>,
    pub scripts: BTreeMap<String, String>,
}

impl Team {
    /// The branch its work goes into.
    pub fn base(&self) -> String {
        base_of(&self.name, &self.project, &self.roles)
    }

    /// The private files its agents' copies get.
    pub fn private_files(&self) -> Vec<String> {
        self.roles.iter().flat_map(|r| &r.private_files).cloned().collect::<BTreeSet<_>>().into_iter().collect()
    }
}

#[derive(Deserialize)]
struct File {
    name: String,
    project: Option<String>,
    #[serde(default)]
    practices: Map<String, Value>,
    #[serde(default)]
    scripts: BTreeMap<String, Value>,
    #[serde(default)]
    role: Vec<Role>,
}

pub const STEWARD: &str = "steward";
/// The rest of it is in the first message (`stuck`).
const STEWARD_LINE: &str =
    "Call report with stuck or need_decision only when steward tells you that it needs the person.";

/// The role's name, never its job's wording; the app's agentCount matches it.
static RESEARCHER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(research|investigat)").expect("a fixed pattern"));

/// The brief without the template's `---` header.
fn body(text: &str) -> &str {
    if let Some(rest) = text.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---")
    {
        return rest[end + 4..].trim_start_matches('\n');
    }
    text
}

fn parents_first(roles: Vec<Role>) -> Result<Vec<Role>, PresetError> {
    fn visit(roles: &[Role], i: usize, path: &mut Vec<usize>, out: &mut Vec<usize>) -> Result<(), PresetError> {
        if out.contains(&i) {
            return Ok(());
        }
        if path.contains(&i) {
            let chain: Vec<&str> = path.iter().chain([&i]).map(|j| roles[*j].name.as_str()).collect();
            return Err(PresetError(format!("roles form a parent loop: {}", chain.join(" -> "))));
        }
        if let Some(p) = roles.iter().position(|r| Some(&r.name) == roles[i].parent.as_ref()) {
            path.push(i);
            visit(roles, p, path, out)?;
            path.pop();
        }
        out.push(i);
        Ok(())
    }
    let mut out = vec![];
    for i in 0..roles.len() {
        visit(&roles, i, &mut vec![], &mut out)?;
    }
    Ok(out.into_iter().map(|i| roles[i].clone()).collect())
}

fn parse_practices(text: &str) -> Value {
    let data: Value = toml::from_str(text).unwrap_or_default();
    let list = |k: &str| data[k].as_array().cloned().unwrap_or_default();
    let groups: Vec<Value> = list("group")
        .into_iter()
        .map(|mut g| {
            g["rules"] = g.as_object_mut().and_then(|m| m.remove("rule")).unwrap_or(json!([]));
            g
        })
        .collect();
    json!({"groups": groups, "bigger": list("bigger")})
}

static DEFAULT_PRACTICES: LazyLock<Value> = LazyLock::new(|| parse_practices(PRACTICES));

/// The version of the built-in `practices.toml`: an agent keeps the rules its conversation started with.
pub static PRACTICES_VERSION: LazyLock<u32> = LazyLock::new(|| {
    let data: Value = toml::from_str(PRACTICES).unwrap_or_default();
    data["version"].as_u64().and_then(|v| v.try_into().ok()).unwrap_or_default()
});

/// `practices.toml`, compiled into the binary, unless `path` names another.
pub fn practices(path: Option<&Path>) -> Value {
    path.map_or_else(|| DEFAULT_PRACTICES.clone(), |p| parse_practices(&std::fs::read_to_string(p).unwrap_or_default()))
}

fn arr<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v[key].as_array().into_iter().flatten()
}

fn id_of(v: &Value) -> &str {
    v["id"].as_str().unwrap_or("")
}

/// Every key a team's or Settings' choice may hold: the presets for bigger teams. An older file can hold others too:
/// they do nothing.
pub fn keys() -> BTreeSet<String> {
    arr(&DEFAULT_PRACTICES, "bigger").map(|x| id_of(x).to_string()).collect()
}

/// The rules an agent's lines come from.
fn rules() -> impl Iterator<Item = &'static Value> {
    arr(&DEFAULT_PRACTICES, "groups").flat_map(|g| arr(g, "rules"))
}

/// Whether the agent changes files.
fn edits(r: &Role) -> bool {
    r.checkout != "read-only" && r.level.as_deref() != Some("read-only")
}

fn reviews(r: &Role) -> bool {
    r.kind.as_deref().map_or_else(|| r.name.to_lowercase().contains("review"), |k| k == "reviewer")
}

/// Whether `r` is under `lead`, at any depth.
fn under(r: &Role, lead: &str, team: &[Role]) -> bool {
    let up = |name: &str| team.iter().find(|x| x.name == name)?.parent.as_deref();
    let above = std::iter::successors(r.parent.as_deref(), |name| up(name));
    above.take(team.len()).any(|name| name == lead) // a team whose agents report in a circle ends too
}

/// Whether the agent merges and pushes without asking: at Full control, with no agent above it and work to merge.
pub fn merges(r: &Role, team: &[Role]) -> bool {
    crate::permissions::full(r)
        && r.parent.is_none()
        && (edits(r) || team.iter().any(|x| edits(x) && under(x, &r.name, team)))
}

/// The agent whose work `by` may merge as `role`: its own, or that of an agent below it.
pub fn work_of<'a>(by: &Role, role: &str, team: &'a [Role]) -> Option<&'a Role> {
    team.iter().find(|x| x.name == role && edits(x) && (x.name == by.name || under(x, &by.name, team)))
}

/// The agent decides by itself what the others ask the person: at Full control, with no agent above it.
pub fn decides(r: &Role) -> bool {
    crate::permissions::full(r) && r.parent.is_none()
}

/// The agent above `r` that decides for the team.
fn decider<'a>(r: &Role, team: &'a [Role]) -> Option<&'a str> {
    team.iter().find(|x| decides(x) && under(r, &x.name, team)).map(|x| x.name.as_str())
}

/// The agent `r` asks instead of the person: its lead when that one or an agent above it decides, else the team's
/// steward.
pub fn asks<'a>(r: &'a Role, team: &'a [Role]) -> Option<&'a str> {
    let steward = || team.iter().map(|x| x.name.as_str()).find(|n| *n == STEWARD && r.name != STEWARD);
    r.parent.as_deref().filter(|_| decider(r, team).is_some()).or_else(steward)
}

/// What is true of an agent, in the words of a rule's `to`.
fn traits(r: &Role, team: &[Role]) -> BTreeSet<&'static str> {
    // the hook that holds a full test run until its turn: only these two have it, and not in a container
    let queued = ["claude", "codex"].contains(&r.agent.as_str()) && !r.container;
    let full = crate::permissions::full(r);
    [
        (edits(r), "edits"),
        (reviews(r), "reviews"),
        (edits(r) || reviews(r), "runs-tests"),
        (reviewers(r, team).next().is_some(), "gets-reviews"),
        // the three sides of work that goes to the reviewer without passing the lead
        (beside(r, team).is_some(), "sends-reviews"),
        (gets_commits(r, team), "takes-reviews"),
        (skips_lead(r, team), "skipped"),
        (r.parent.is_some(), "has-lead"),
        (team.iter().any(|x| edits(x) && under(x, &r.name, team)), "leads"),
        (r.agent == "codex", "codex"),
        (queued, "queued"),
        // Claude Code's own rules cover its file tools and commands; a container has none of these folders
        (r.agent != "claude" && !r.container && !(full && r.secrets), "open-secrets"),
        (full || r.level.as_deref() == Some("trusted"), "installs"),
        (full, "full"),
        (merges(r, team), "merges"),
    ]
    .into_iter()
    .filter_map(|(is, word)| is.then_some(word))
    .collect()
}

/// The reviewers that report to `r`.
fn reviewers<'a>(r: &'a Role, team: &'a [Role]) -> impl Iterator<Item = &'a str> {
    team.iter().filter(|x| reviews(x) && x.parent.as_deref() == Some(&r.name)).map(|x| x.name.as_str())
}

/// The reviewer a builder sends its finished work to itself: the only one beside it, under the same lead. The lead hands
/// out the reviews, as it is told in one line for all of them, when it has more reviewers or a builder that can't do
/// this: one further down, one with its own reviewer, or one whose report the person wrote without the reviewer. Also
/// when the person wrote the reviewer's own report, which may name only the lead.
fn beside<'a>(r: &Role, team: &'a [Role]) -> Option<&'a str> {
    let lead = team.iter().find(|x| edits(r) && !reviews(r) && r.parent.as_deref() == Some(&x.name))?;
    let other_way = |x: &Role| {
        let named =
            |t: &String| t.contains("{reviewer}") || reviewers(lead, team).any(|n| t.contains(&format!("`{n}`")));
        let report = x.lines.changed.get("report-line");
        x.parent != r.parent || reviewers(x, team).next().is_some() || report.is_some_and(|t| !named(t))
    };
    let own_words =
        |x: &Role| reviews(x) && x.parent.as_deref() == Some(&lead.name) && x.lines.changed.contains_key("report-line");
    let mut builders = team.iter().filter(|x| edits(x) && !reviews(x) && under(x, &lead.name, team));
    if lead.lines.changed.contains_key("merge") || builders.any(other_way) || team.iter().any(own_words) {
        return None;
    }
    let mut all = reviewers(lead, team);
    all.next().filter(|_| all.next().is_none() && reviewers(r, team).next().is_none())
}

/// Whether the builders under `lead` send their finished work to its reviewer themselves.
pub fn skips_lead(lead: &Role, team: &[Role]) -> bool {
    team.iter().any(|x| x.parent.as_deref() == Some(&lead.name) && beside(x, team).is_some())
}

/// Whether the builders send this reviewer their finished work themselves.
pub fn gets_commits(r: &Role, team: &[Role]) -> bool {
    reviews(r) && team.iter().any(|x| beside(x, team) == Some(&r.name))
}

/// The sentences whose every `to` word is true; one with `!` before it has to be false.
fn applying<'a>(rule: &'a Value, traits: &'a BTreeSet<&str>) -> impl Iterator<Item = &'a Value> {
    let is = |t: &str| t.strip_prefix('!').map_or_else(|| traits.contains(t), |t| !traits.contains(t));
    arr(rule, "say").filter(move |s| arr(s, "to").all(|t| t.as_str().is_some_and(is)))
}

/// What the line of `rule` is called for an agent: a sentence it gets can rename it.
fn title_of<'a>(rule: &'a Value, traits: &'a BTreeSet<&str>) -> &'a str {
    applying(rule, traits).find_map(|s| s["title"].as_str()).or_else(|| rule["title"].as_str()).unwrap_or_default()
}

fn said(rule: &Value, traits: &BTreeSet<&str>, words: &[(&str, &str)]) -> Option<String> {
    let texts: Vec<String> = applying(rule, traits)
        .filter_map(|s| s["text"].as_str())
        .map(|t| words.iter().fold(t.to_string(), |t, (word, is)| t.replace(word, is)))
        .collect();
    (!texts.is_empty()).then(|| texts.join(" "))
}

const NO_REVIEWER: &str = "the reviewer";

/// What stands in a line for the names of this team, and what it is for `r`. The app turns the person's own text back
/// into these words when it becomes the default of a role. `base`: the branch the team's work goes into.
pub fn words(r: &Role, team: &[Role], base: &str) -> Vec<(&'static str, String)> {
    let ask = asks(r, team)
        .map_or_else(|| "ask the person with `report`".into(), |a| format!("ask `{a}` with message_agent"));
    let merger = decider(r, team).map_or_else(|| "the person".into(), |a| format!("`{a}`"));
    let names: Vec<String> = reviewers(r, team).chain(beside(r, team)).map(|n| format!("`{n}`")).collect();
    let reviewer = if names.is_empty() { NO_REVIEWER.into() } else { crate::util::and_list(&names, names.len()) };
    vec![
        ("{ask}", ask),
        ("{reviewer}", reviewer),
        ("`{lead}`", r.parent.as_deref().map_or_else(|| "the person".into(), |p| format!("`{p}`"))),
        ("`{base}`", if base.is_empty() { "`main`".into() } else { format!("`{base}`") }),
        ("{merger}", merger),
        ("{approves}", if names.len() < 2 { "approves" } else { "approve" }.into()),
    ]
}

/// The lines Assieme writes for `r`, each with the id of its rule. `base`: as for `words`.
pub fn own_lines(r: &Role, team: &[Role], base: &str) -> Vec<(String, String)> {
    let (traits, words) = (traits(r, team), words(r, team, base));
    let words: Vec<(&str, &str)> = words.iter().map(|(w, is)| (*w, is.as_str())).collect();
    rules().filter_map(|rule| Some((id_of(rule).to_string(), said(rule, &traits, &words)?))).collect()
}

/// `own` with the person's changes, then their added lines. A changed line that is not for this agent is left out: it
/// counts again once the agent's level gives it that line.
fn with_changes(own: Vec<(String, String)>, lines: &Lines, words: &[(&str, &str)]) -> Vec<(String, String)> {
    let fill = |t: &str| {
        let t = words.iter().fold(t.to_string(), |t, (word, is)| t.replace(word, is));
        t.split_whitespace().collect::<Vec<_>>().join(" ") // one line stays one line
    };
    let own = own.into_iter().map(|(id, text)| {
        // a default for builders can name the reviewer, and not every builder has one
        let fits = |t: &&String| !(t.contains("{reviewer}") && words.contains(&("{reviewer}", NO_REVIEWER)));
        let text = lines.changed.get(&id).filter(fits).map_or(text, |t| fill(t));
        (id, text)
    });
    own.chain(lines.added.iter().map(|t| (String::new(), fill(t)))).filter(|(_, t)| !t.is_empty()).collect()
}

/// What an agent started outside Assieme is told, which has no team tools and is not in the queue: the lines of a
/// builder, with the person's own changes to them.
pub fn lines_outside(lines: &Lines) -> Vec<(String, String)> {
    let is = ["edits", "runs-tests", "open-secrets"].into();
    let words = [
        ("{ask}", "ask the person"),
        ("{reviewer}", "the reviewer"),
        ("`{lead}`", "the person"),
        ("`{base}`", "`main`"),
    ];
    let own = rules().filter_map(|rule| Some((id_of(rule).to_string(), said(rule, &is, &words)?))).collect();
    with_changes(own, lines, &words)
}

/// The roles of a form or a saved team as they run: with the agents of the presets for bigger teams, and a level each.
fn as_they_run(roles: Vec<Role>, chosen: &Map<String, Value>) -> Vec<Role> {
    let mut roles = bigger(roles, chosen);
    for r in &mut roles {
        r.level.get_or_insert_with(|| default_level(&r.checkout).into());
    }
    roles
}

/// `rules.lines`: the lines Assieme writes for each agent of a team that is not saved like this yet, by its name:
/// `{lines: [{id, title, text}], words: [[placeholder, name]]}`.
pub fn lines_of(roles: Vec<Role>, chosen: &Map<String, Value>, name: &str, project: &str) -> Value {
    if roles.is_empty() {
        return json!({});
    }
    let team = as_they_run(roles, chosen);
    let base = base_of(name, project, &team);
    let one = |r: &Role| {
        let traits = traits(r, &team);
        let title = |id: &str| rules().find(|x| id_of(x) == id).map(|x| title_of(x, &traits));
        let lines: Vec<Value> = own_lines(r, &team, &base)
            .into_iter()
            .map(|(id, text)| json!({"id": id, "title": title(&id), "text": text}))
            .collect();
        (r.name.clone(), json!({"lines": lines, "words": words(r, &team, &base)}))
    };
    Value::Object(team.iter().map(one).collect())
}

/// The branch the work of this team goes into; empty while no agent of it merges, as only those are told.
fn base_of(name: &str, project: &str, roles: &[Role]) -> String {
    if !roles.iter().any(|r| merges(r, roles)) {
        return String::new();
    }
    let noted = |r: &Role| crate::worktree::started_from(project, &format!("assieme/{name}/{}", r.name));
    let noted = roles.iter().find_map(noted).filter(|b| b != crate::worktree::START);
    let open = || Some(crate::worktree::run(project, &["branch", "--show-current"]).out.trim().to_string());
    noted.or_else(open).filter(|b| !b.is_empty()).unwrap_or_else(|| "main".into())
}

/// Roles the presets for bigger teams add, and lines for the briefs of the rest. Parents come first.
fn bigger(mut roles: Vec<Role>, chosen: &Map<String, Value>) -> Vec<Role> {
    let chose = |k: &str| chosen.get(k) == Some(&Value::Bool(true));
    let has = |roles: &[Role], n: &str| roles.iter().any(|r| r.name == n);
    let mut added: Vec<Role> = vec![];
    if chose("research-pairs") {
        for i in 0..roles.len() {
            let (r, critic) = (&roles[i], format!("{}-critic", roles[i].name));
            if RESEARCHER.is_match(&r.name) && !r.name.ends_with("-critic") && !has(&roles, &critic) {
                added.push(Role {
                    brief: CRITIC.into(),
                    model: r.model.clone(),
                    checkout: "read-only".into(),
                    parent: Some(r.name.clone()),
                    job: format!("Checks every claim of {} at the source", r.name),
                    effort: r.effort.clone(),
                    group: r.group.clone(),
                    ..Role::new(&critic, &r.agent)
                });
                roles[i].brief = format!(
                    "{}\n\nBefore you report a finding, send it with its sources to {critic} and wait for its check. \
                     Report only what it confirmed, and say what it could not.\n",
                    r.brief.trim_end_matches('\n')
                );
            }
        }
    }
    if chose("steward") && !has(&roles, STEWARD) {
        let top = roles.iter().find(|r| r.parent.is_none()).unwrap_or(&roles[0]).clone();
        let team = roles.clone();
        for r in roles.iter_mut().chain(added.iter_mut()).filter(|r| !decides(r) && decider(r, &team).is_none()) {
            r.brief = format!("{}\n\n{STEWARD_LINE}\n", r.brief.trim_end_matches('\n'));
        }
        added.push(Role {
            brief: STEWARD_BRIEF.into(),
            model: top.model.clone(),
            checkout: "read-only".into(),
            parent: Some(top.name.clone()),
            job: "Settles routine stops, so only real decisions reach you".into(),
            effort: top.effort.clone(),
            ..Role::new(STEWARD, &top.agent)
        });
    }
    roles.extend(added);
    roles
}

/// A path made absolute, `.` and `..` folded away, no symlinks followed.
pub fn absolute(path: &Path) -> PathBuf {
    let full =
        if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let mut out = PathBuf::new();
    for part in full.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// The level of an agent that was given none, by its checkout. As in the app (`defaultLevel` in PermissionsEditor.tsx).
pub fn default_level(checkout: &str) -> &'static str {
    if checkout == "read-only" { "read-only" } else { "safe" }
}

fn check_role(r: &mut Role, folder: &Path) -> Result<(), String> {
    if r.name.is_empty() {
        return Err("every role needs a name".into());
    }
    let name = &r.name;
    if !AGENTS.contains(&r.agent.as_str()) {
        return Err(format!("role '{name}' has agent '{}'; use one of {}", r.agent, AGENTS.join(", ")));
    }
    if !["branch", "read-only"].contains(&r.checkout.as_str()) {
        return Err(format!("role '{name}' has checkout '{}'; use one of branch, read-only", r.checkout));
    }
    let file = if r.brief_path.is_empty() { format!("{name}.md") } else { r.brief_path.clone() };
    let path = folder.join(file);
    r.brief = std::fs::read_to_string(&path)
        .map(|t| body(&t).to_string())
        .map_err(|_| format!("role '{name}': brief file not found: {}", path.display()))?;
    r.brief_path = path.to_string_lossy().into_owned();
    let problem = crate::launch::check_model_effort(&r.agent, r.model.as_deref(), r.effort.as_deref()).or_else(|| {
        match &r.level {
            Some(l) if !d2::levels().contains(l) => Some(format!("unknown permission level '{l}'")),
            _ => d2::check_owns(&r.owns).or_else(|| d2::check_rules(&r.rules)),
        }
    });
    r.musician = r.musician.take().filter(|m| crate::musicians::INSTRUMENTS.contains(&m.as_str()));
    problem.map_or(Ok(()), |p| Err(format!("role '{name}': {p}")))
}

pub fn load(folder: &Path, practices: bool) -> Result<Team, PresetError> {
    let shown = folder.join("team.toml").display().to_string();
    let err = |m: String| PresetError(format!("{shown}: {m}"));
    let source = std::fs::read_to_string(&shown).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => PresetError(format!("no team.toml in {}", folder.display())),
        _ => err(e.to_string()),
    })?;
    let mut f: File = toml::from_str(&source).map_err(|e| err(e.message().to_string()))?;
    if f.name.is_empty() {
        return Err(err("the team needs a name".into()));
    }
    if f.role.is_empty() {
        return Err(err("the team has no roles ([[role]] tables)".into()));
    }
    let home = crate::rules::home();
    let project = f.project.as_deref().unwrap_or(".");
    let project = absolute(
        &folder.join(project.strip_prefix("~/").map_or_else(|| PathBuf::from(project), |r| Path::new(&home).join(r))),
    );
    for i in 0..f.role.len() {
        check_role(&mut f.role[i], folder).map_err(err)?;
        if f.role[..i].iter().any(|r| r.name == f.role[i].name) {
            return Err(err(format!("duplicate role name '{}'", f.role[i].name)));
        }
    }
    for r in &f.role {
        if let Some(p) = r.parent.as_deref().filter(|p| !f.role.iter().any(|x| x.name == *p)) {
            return Err(PresetError(format!("role '{}': parent '{p}' is not a role in this team", r.name)));
        }
    }
    let none = Map::new();
    let mut roles = as_they_run(f.role, if practices { &f.practices } else { &none });
    if practices {
        let team = roles.clone();
        let base = base_of(&f.name, &project.display().to_string(), &team);
        for r in &mut roles {
            if skips_lead(r, &team) {
                r.brief = r.brief.replace(", and send finished work to the reviewer", ""); // in a brief saved before the builders did this
            }
            let words = words(r, &team, &base);
            let words: Vec<(&str, &str)> = words.iter().map(|(w, is)| (*w, is.as_str())).collect();
            let all = with_changes(own_lines(r, &team, &base), &r.lines, &words);
            let lines: Vec<String> = all.into_iter().map(|(_, t)| format!("- {t}")).collect();
            if !lines.is_empty() {
                r.brief = format!("{}\n\n{LINES_HEAD}\n\n{}\n", r.brief.trim_end_matches('\n'), lines.join("\n"));
            }
        }
    }
    let scripts = f
        .scripts
        .into_iter()
        .filter(|(k, _)| SCRIPTS.contains(&k.as_str()))
        .filter_map(|(k, v)| v.as_str().filter(|s| !s.trim().is_empty()).map(|s| (k, s.to_string())))
        .collect();
    Ok(Team {
        name: f.name,
        folder: folder.to_path_buf(),
        project: project.to_string_lossy().into_owned(),
        practices: f.practices,
        roles: parents_first(roles)?,
        scripts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An assistant's draft can leave the level out: the agent still starts with permission rules.
    #[test]
    fn an_agent_saved_without_a_level_loads_with_the_level_of_its_checkout() {
        let d = tempfile::tempdir().unwrap();
        let role = |name: &str, more: &str| {
            std::fs::write(d.path().join(format!("{name}.md")), "Work.").unwrap();
            format!("[[role]]\nname = \"{name}\"\nagent = \"claude\"\n{more}\n")
        };
        let roles =
            [role("builder", ""), role("reviewer", "checkout = \"read-only\""), role("dev", "level = \"trusted\"")];
        let text = format!("name = \"shop\"\n{}[practices]\nsteward = true\n", roles.concat());
        std::fs::write(d.path().join("team.toml"), text).unwrap();
        let team = load(d.path(), true).unwrap();
        let levels: Vec<_> = team.roles.iter().map(|r| (r.name.as_str(), r.level.as_deref())).collect();
        assert_eq!(
            levels,
            [
                ("builder", Some("safe")),
                ("reviewer", Some("read-only")),
                ("dev", Some("trusted")),
                (STEWARD, Some("read-only"))
            ]
        );
        assert!(!crate::permissions::claude(&team.roles[0], "/p", None).1.is_empty(), "it gets deny rules");
    }

    /// The rules in each agent's brief, by agent name, for a team of `(name, agent, more toml)`.
    fn rules_of(roles: &[(&str, &str, &str)], practices: &str) -> BTreeMap<String, Vec<String>> {
        let d = tempfile::tempdir().unwrap();
        let mut toml = "name = \"shop\"\n".to_string();
        for (name, agent, more) in roles {
            std::fs::write(d.path().join(format!("{name}.md")), "Work.").unwrap();
            toml += &format!("[[role]]\nname = \"{name}\"\nagent = \"{agent}\"\n{more}\n");
        }
        std::fs::write(d.path().join("team.toml"), format!("{toml}[practices]\n{practices}\n")).unwrap();
        let rules = |b: &str| -> Vec<String> {
            let part = b.split_once("## Team practices").map_or("", |x| x.1);
            part.lines().filter_map(|l| l.strip_prefix("- ")).map(String::from).collect()
        };
        load(d.path(), true).unwrap().roles.into_iter().map(|r| (r.name.clone(), rules(&r.brief))).collect()
    }

    const FULL: [(&str, &str, &str); 4] = [
        ("planner", "claude", "kind = \"planner\"\ncheckout = \"read-only\""),
        ("builder", "claude", "kind = \"builder\"\nparent = \"planner\""),
        ("coder", "codex", "level = \"trusted\"\nparent = \"planner\""),
        ("reviewer", "codex", "kind = \"reviewer\"\ncheckout = \"read-only\"\nparent = \"planner\""),
    ];
    const CORES: &str = "If a test or build command would use every CPU core and lets you limit its parallel jobs, \
                         leave 2 cores free. Otherwise, run it as it is.";
    const REFUSED: &str = "If permission for an action is refused, do not get the same result another way, unless the \
                           refusal names one. Finish the rest, then say what was refused.";

    const SKIPPED: &str = "The builders send their finished work to `reviewer` themselves, and `reviewer` tells you when \
                           it is approved. Do not ask for these reviews, and do not pass their results on.";

    /// docs/reports/2026-12-26-rule-wording.md, approved on 26 December 2026: word for word.
    #[test]
    fn each_agent_gets_the_rules_for_its_role_and_level() {
        let got = rules_of(&FULL, "");
        let tests = "Never weaken a test or another check to make it pass. If a test looks wrong, the same failure \
                     remains after five fixes, or the task cannot be done as asked, stop that part, finish the rest, \
                     then ask the person with `report`.";
        let relevant = "While you work, run only the tests for what changed. Before you call work done, commit it, then \
                        run the full tests once on that commit, unless the project's instructions say otherwise.";
        let told = "When a commit is done, send it to `reviewer` in one message with message_agent: what you were \
                    asked to do, the commit, the tests you ran with their results, and what you did not check. Do not \
                    tell `planner` as well, `reviewer` does that after the review. Then call `report` with `done` and \
                    one line on the result. If `reviewer` asks for changes, make them and send the new commit. If your \
                    work has no commit, `reviewer` cannot be reached, or you are blocked or need a decision, tell \
                    `planner` instead, in one short message.";
        let third = "If the third review of the same change still says \"changes needed\", stop work on it, finish the \
                     rest, then ask the person with `report`.";
        let secrets = "Never read the Mac's keychain, or keys and sign-ins saved outside the project, such as in \
                       `~/.ssh`, `~/.aws` and `~/.netrc`.";
        let silent =
            "A build or full test run can stay silent for several minutes before it starts. Wait until it ends.";
        let lockfile = "When you install packages, keep the versions in the project's lockfile unless the task needs a \
                        new or changed package.";
        let reviewed = "The builders send you their finished work themselves. When a review is done, also send the \
                        verdict, each problem and what you did not check in one message with message_agent: to the \
                        agent that sent you the work if changes are needed, or to `planner` if you approve, with that \
                        agent's name and the commit. From the third \"changes needed\" for the same change, tell \
                        `planner` instead of that agent. If you are blocked, send `planner` what you need.";
        let codex_cores = format!("{CORES} {silent}");
        assert_eq!(got["planner"], [third, SKIPPED, REFUSED]);
        assert_eq!(got["builder"], [tests, relevant, told, REFUSED, CORES]);
        assert_eq!(got["coder"], [tests, relevant, told, secrets, codex_cores.as_str(), lockfile]);
        assert_eq!(got["reviewer"], [reviewed, secrets, codex_cores.as_str()]);
    }

    #[test]
    fn an_agent_alone_reports_and_one_the_queue_cannot_hold_runs_one_job_at_a_time() {
        let got = rules_of(&[("dev", "opencode", ""), ("boxed", "claude", "container = true")], "");
        let done = "When your work is done, report what you changed, the commit, the tests you ran with their results, \
                    and what you did not check.";
        let one = "Run one build or full test run at a time. If its command would use every CPU core and lets you limit \
                   its parallel jobs, leave 2 cores free. Otherwise, run it as it is.";
        for name in ["dev", "boxed"] {
            assert!([done, one].iter().all(|t| got[name].iter().any(|g| g == t)), "{:?}", got[name]);
        }
    }

    #[test]
    fn with_a_steward_agents_ask_it_and_not_the_person() {
        let got = rules_of(&FULL, "steward = true");
        for name in ["planner", "builder", "coder"] {
            assert!(got[name][0].ends_with("then ask `steward` with message_agent."), "{:?}", got[name]);
        }
        assert_eq!(got[STEWARD], [REFUSED]);
        assert!(!got.values().flatten().any(|t| t.contains("ask the person")), "{got:?}");
    }

    const LEAD: &str = "kind = \"planner\"\ncheckout = \"read-only\"\nlevel = \"full\"";
    const UNDER: &str = "kind = \"builder\"\nparent = \"planner\"";
    const SUB: &str = "kind = \"planner\"\ncheckout = \"read-only\"\nparent = \"planner\"";
    const BELOW: &str = "kind = \"builder\"\nparent = \"sub\"";
    const OWN: &str = "kind = \"reviewer\"\ncheckout = \"read-only\"\nparent = \"sub\"";
    const REVIEWS: &str = "kind = \"reviewer\"\ncheckout = \"read-only\"\nparent = \"planner\"";
    const PUSH: &str = "When the task is finished, push `main` with push_work, without asking, unless the project's \
                        instructions say otherwise. Publish a release only when the task calls for one.";
    const DECIDE: &str = "Decide open questions yourself, including your team's, without waiting for the person. Save \
                          each decision that changes the result, with your reason, using record_decision.";
    const LIMITS: &str = "Unless the task asks for it, do not force-push, spend money, close programs you did not \
                          start, or delete branches, uncommitted changes or data you did not create.";

    /// The same report, "Full control", with push_work named and the branch of the project filled in.
    #[test]
    fn a_lead_with_full_control_merges_after_the_review_and_its_agents_ask_it() {
        let full = format!("{UNDER}\nlevel = \"full\"");
        let got = rules_of(
            &[
                ("planner", "claude", LEAD),
                ("builder", "claude", UNDER),
                ("coder", "claude", &full),
                ("reviewer", "codex", REVIEWS),
            ],
            "",
        );
        let merge = "Once `reviewer` approves a builder's commit, merge it into `main` with merge_work, which runs the \
                     full tests first. If the merge fails, send the work back to the builder.";
        let third = "If the third review of the same change still says \"changes needed\", have it done another way. If \
                     that is not approved either, leave it out and record why with record_decision.";
        let weaken = "Never let a test or another check be weakened to make it pass. If a test was already wrong, have it \
                      corrected in its own commit that says why.";
        assert_eq!(got["planner"], [weaken, third, SKIPPED, REFUSED, DECIDE, merge, PUSH, LIMITS]);
        assert!(got["builder"][0].ends_with("finish the rest, then ask `planner` with message_agent."), "{got:?}");
        assert!(!got["builder"].iter().any(|t| t.contains("push")), "{got:?}");
        assert!(got["coder"][0].ends_with("If that fails too, finish the rest, then ask `planner`."), "{got:?}");
        let own = "Decide questions about your own part yourself and save each one that changes the result, with your \
                   reason, using record_decision. Ask `planner` about the rest, and leave merging and pushing to `planner`.";
        assert_eq!(got["coder"][got["coder"].len() - 2..], [own, LIMITS]);
        assert!(!got.values().flatten().any(|t| t.contains("the person with")), "{got:?}");
    }

    /// With two reviewers, or a builder that can't send its work to the one there is, the lead hands out all the reviews.
    #[test]
    fn finished_work_goes_through_the_lead_when_no_one_reviewer_is_clear() {
        let mine = format!("{UNDER}\n[role.lines.changed]\nreport-line = \"Tell `planner` when done.\"");
        let teams = [
            vec![("builder", "claude", UNDER), ("a", "claude", REVIEWS), ("b", "claude", REVIEWS)],
            vec![("builder", "claude", UNDER), ("coder", "claude", &mine), ("a", "claude", REVIEWS)],
            vec![
                ("builder", "claude", UNDER),
                ("sub", "claude", SUB),
                ("b1", "claude", BELOW),
                ("a", "claude", REVIEWS),
            ],
            vec![
                ("builder", "claude", UNDER),
                ("sub", "claude", UNDER),
                ("r", "claude", OWN),
                ("a", "claude", REVIEWS),
            ],
        ];
        for mut team in teams {
            team.insert(0, ("planner", "claude", LEAD));
            let got = rules_of(&team, "");
            assert!(got["builder"].iter().any(|t| t.contains("or needs a decision, tell `planner` which")), "{got:?}");
            assert!(got["planner"].iter().any(|t| t.starts_with("When a builder is done, ask `a`")), "{got:?}");
            assert!(got["a"].iter().any(|t| t.contains("also send `planner` the verdict")), "{got:?}");
            assert!(!got.values().flatten().any(|t| t.contains("themselves")), "{got:?}");
        }
        let verdict = format!("{REVIEWS}\n[role.lines.changed]\nreport-line = \"Send `{{lead}}` the verdict.\"");
        let got = rules_of(&[("planner", "claude", LEAD), ("b", "claude", UNDER), ("a", "claude", &verdict)], "");
        assert!(!got.values().flatten().any(|t| t.contains("themselves")), "{got:?}");
        let own_merge = format!("{LEAD}\n[role.lines.changed]\nmerge = \"Ask {{reviewer}}, then merge.\"");
        let got = rules_of(&[("planner", "claude", &own_merge), ("b", "claude", UNDER), ("a", "claude", REVIEWS)], "");
        assert!(!got.values().flatten().any(|t| t.contains("themselves")), "{got:?}");
        // a lead that does not merge is told as well
        let safe = "kind = \"planner\"\ncheckout = \"read-only\"";
        let two =
            [("planner", "claude", safe), ("b", "claude", UNDER), ("r1", "claude", REVIEWS), ("r2", "claude", REVIEWS)];
        let got = rules_of(&two, "");
        assert!(
            got["planner"].iter().any(|t| t == "When a builder is done, ask `r1` and `r2` to review its commit."),
            "{got:?}"
        );
    }

    /// A default for all builders names the reviewer; one without a reviewer keeps Assieme's line.
    #[test]
    fn a_changed_report_that_names_the_reviewer_is_for_builders_that_have_one() {
        let mine = format!("{UNDER}\n[role.lines.changed]\nreport-line = \"Send the commit to {{reviewer}} at once.\"");
        let planner = ("planner", "claude", LEAD);
        let got = rules_of(&[planner, ("b", "claude", &mine), ("a", "claude", REVIEWS)], "");
        assert!(got["b"].contains(&"Send the commit to `a` at once.".to_string()), "{got:?}");
        assert!(got["a"].iter().any(|t| t.contains("themselves")), "{got:?}");
        let typed = mine.replace("{reviewer}", "`a`");
        let got = rules_of(&[planner, ("b", "claude", &typed), ("a", "claude", REVIEWS)], "");
        assert!(got["a"].iter().any(|t| t.contains("themselves")), "its name counts as well: {got:?}");
        let got = rules_of(&[planner, ("b", "claude", &mine)], "");
        assert!(got["b"].iter().any(|t| t.contains("or needs a decision, tell `planner` which")), "{got:?}");
    }

    /// The planner's own text said this until its builders did it themselves; teams were saved with it.
    #[test]
    fn a_planner_saved_with_the_old_text_is_not_told_to_hand_out_the_reviews() {
        let d = tempfile::tempdir().unwrap();
        let old =
            "Give each piece to a builder with a short, self-contained brief, and send finished work to the reviewer.";
        let brief = |roles: &[(&str, &str, &str)]| {
            let mut toml = "name = \"shop\"\n".to_string();
            for (name, agent, more) in roles {
                std::fs::write(d.path().join(format!("{name}.md")), old).unwrap();
                toml += &format!("[[role]]\nname = \"{name}\"\nagent = \"{agent}\"\n{more}\n");
            }
            std::fs::write(d.path().join("team.toml"), toml).unwrap();
            load(d.path(), true).unwrap().roles[0].brief.clone()
        };
        let two = [("planner", "claude", LEAD), ("builder", "claude", UNDER), ("a", "claude", REVIEWS)];
        assert!(brief(&two).starts_with("Give each piece to a builder with a short, self-contained brief.\n"));
        let more = [two[0], two[1], two[2], ("b", "claude", REVIEWS)];
        assert!(brief(&more).starts_with(old));
    }

    #[test]
    fn an_agent_alone_with_full_control_merges_its_own_work() {
        let got = rules_of(&[("dev", "codex", "level = \"full\"\nsecrets = true")], "");
        let merge = "When your work is done, merge it into `main` with merge_work, which runs the full tests first. If \
                     the merge fails, correct the work and repeat.";
        assert_eq!(got["dev"][got["dev"].len() - 4..], [DECIDE, merge, PUSH, LIMITS]);
        assert_eq!(got["dev"][1], "While you work, run only the tests for what changed.");
        assert!(got["dev"][0].ends_with("leave that part out and record why with record_decision."), "{got:?}");
        assert!(!got["dev"].iter().any(|t| t.contains("keychain")), "the person opened those folders to it: {got:?}");
        let two = "kind = \"reviewer\"\ncheckout = \"read-only\"\nparent = \"dev\"";
        let got = rules_of(&[("dev", "claude", "level = \"full\""), ("a", "claude", two), ("b", "claude", two)], "");
        let ask = "When your work is done, ask `a` and `b` to review the commit. Once `a` and `b` approve, merge it";
        assert!(got["dev"].iter().any(|t| t.starts_with(ask)), "{got:?}");
    }

    /// Under a lead that has not Full control, the person still merges.
    #[test]
    fn full_control_below_another_lead_merges_nothing() {
        let lead = LEAD.replace("full", "trusted");
        let full = format!("{UNDER}\nlevel = \"full\"");
        let got = rules_of(&[("planner", "claude", &lead), ("builder", "claude", &full)], "steward = true");
        assert!(got["builder"].iter().any(|t| t.ends_with("leave merging and pushing to the person.")), "{got:?}");
        assert!(!got.values().flatten().any(|t| t.contains("merge_work") || t.contains("push_work")), "{got:?}");
    }

    #[test]
    fn every_word_that_chooses_a_sentence_is_a_known_one() {
        let known = [
            "edits",
            "reviews",
            "runs-tests",
            "gets-reviews",
            "sends-reviews",
            "takes-reviews",
            "skipped",
            "has-lead",
            "leads",
            "codex",
            "queued",
            "open-secrets",
            "installs",
            "full",
            "merges",
        ];
        for rule in rules() {
            for word in arr(rule, "say").flat_map(|s| arr(s, "to")).filter_map(Value::as_str) {
                assert!(known.contains(&word.trim_start_matches('!')), "{word} in {}", id_of(rule));
            }
        }
    }

    /// Settings and saved teams still name the rules that had a switch: the team loads, with every line.
    #[test]
    fn a_critic_gets_no_critic_of_its_own() {
        let on = Map::from_iter([("research-pairs".to_string(), json!(true))]);
        let team = |names: &[&str]| -> Vec<String> {
            bigger(names.iter().map(|n| Role::new(n, "claude")).collect(), &on).into_iter().map(|r| r.name).collect()
        };
        assert_eq!(team(&["researcher"]).len(), 2);
        assert_eq!(team(&["researcher", "researcher-critic"]).len(), 2);
    }

    #[test]
    fn a_switch_from_before_the_lines_could_be_edited_does_nothing() {
        let old = "no-push = true\ntwo-repairs = false\nmachine = false\nrefusal = false";
        assert_eq!(rules_of(&FULL, old), rules_of(&FULL, ""));
    }

    #[test]
    fn the_persons_lines_take_the_place_of_assiemes() {
        let mut team = FULL;
        let lines = "[role.lines]\nadded = [\"Write commit messages\\n in English.\", \" \"]\n[role.lines.changed]\n\
                     relevant-tests = \"Run the tests in `tests/login`, then {ask}. `{lead}` merges into `{base}`.\"\n\
                     refusal = \"\"\npush = \"Push at noon.\"";
        let builder = format!("{}\n{lines}", team[1].2);
        team[1].2 = &builder;
        let (was, got) = (rules_of(&FULL, ""), rules_of(&team, ""));
        let tests = "Run the tests in `tests/login`, then ask the person with `report`. `planner` merges into `main`.";
        let mine = "Write commit messages in English.";
        // the push line is for a lead at Full control only, so its change waits
        let b = &was["builder"];
        assert_eq!(got["builder"], [b[0].as_str(), tests, &b[2], &b[4], mine]);
        assert_eq!((&got["planner"], &got["reviewer"]), (&was["planner"], &was["reviewer"]));
    }

    #[test]
    fn a_form_reads_the_lines_its_agents_would_get() {
        let role = |name: &str, more: &str| -> Role {
            toml::from_str(&format!("name = \"{name}\"\nagent = \"claude\"\n{more}")).unwrap()
        };
        let roles = || vec![role("planner", LEAD), role("builder", UNDER), role("reviewer", REVIEWS)];
        let got = lines_of(roles(), &Map::new(), "", "/nowhere");
        let ids = |r: &str| arr(&got[r], "lines").map(|l| id_of(l).to_string()).collect::<Vec<_>>();
        assert_eq!(
            ids("planner"),
            ["no-weakening", "third-review", "report-line", "refusal", "decide", "merge", "push", "limits"]
        );
        assert!(got["planner"]["lines"][5]["text"].as_str().unwrap().contains("Once `reviewer` approves"), "{got}");
        let title = |r: &str, id: &str| arr(&got[r], "lines").find(|l| id_of(l) == id).unwrap()["title"].clone();
        assert_eq!(title("builder", "no-weakening"), "Tests are never weakened");
        assert_eq!(title("planner", "report-line"), "Finished work goes to the reviewer");
        assert_eq!(title("builder", "report-line"), "A report when work is done or blocked");
        let words = got["builder"]["words"].as_array().unwrap();
        assert!(words.contains(&json!(["`{lead}`", "`planner`"])), "{got}");
        assert!(words.contains(&json!(["{ask}", "ask `planner` with message_agent"])), "{got}");
        let steward = Map::from_iter([("steward".to_string(), json!(true))]);
        assert!(lines_of(roles(), &steward, "", "/nowhere").get(STEWARD).is_some());
    }

    #[test]
    fn an_agent_follows_its_roles_default_and_keeps_its_own_lines() {
        let lines = |changed: &[(&str, &str)], added: &[&str]| Lines {
            changed: changed.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            added: added.iter().map(|t| t.to_string()).collect(),
        };
        let old = lines(&[("cores", "A"), ("refusal", "B")], &["one", "two"]);
        let new = lines(&[("cores", "C"), ("lockfile", "D")], &["three", "two"]);
        assert_eq!(old.follow(&old, &new), new);
        assert_eq!(new.follow(&new, &old), old, "and back");
        let own = lines(&[("cores", "mine"), ("refusal", "B"), ("lockfile", "")], &["one", "own"]);
        let want = lines(&[("cores", "mine"), ("lockfile", "")], &["three", "own"]);
        assert_eq!(own.follow(&old, &new), want, "it had deleted \"two\"");
        assert_eq!(Lines::default().follow(&Lines::default(), &new), new);
    }

    #[test]
    fn lines_that_are_not_lines_are_refused() {
        assert_eq!(Lines::read(&json!(null)), Some(Lines::default()));
        assert_eq!(Lines::read(&json!({"added": ["x"]})).unwrap().saved(), json!({"changed": {}, "added": ["x"]}));
        assert_eq!(Lines::read(&json!({"added": [" "]})).unwrap().saved(), Value::Null);
        for bad in [json!("x"), json!({"added": [1]}), json!({"other": []}), json!({"added": ["x".repeat(2001)]})] {
            assert_eq!(Lines::read(&bad), None, "{bad}");
        }
    }
}
