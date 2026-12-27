//! The team map and view: `build` and the helpers that turn panes, sessions and records into what the window shows.
use super::*;
use crate::util::lock;
use std::rc::Rc;

pub(super) fn word(n: usize) -> String {
    WORDS.get(n).map_or(n.to_string(), |w| w.to_string())
}

pub(super) fn local(t: Timestamp) -> jiff::ZonedDateTime {
    t.to_zoned_datetime(TimeZone::system())
}

/// "14:40" today, "14:40 on 28 Nov" another day: when a team stopped or a limit resets. Empty when it is unknown.
pub(crate) fn stopped_at(ms: i64, now: Timestamp) -> String {
    let Some(t) = Some(ms).filter(|ms| *ms > 0).and_then(|ms| Timestamp::from_millisecond(ms).ok()).map(local) else {
        return String::new();
    };
    t.strftime(if t.date() == local(now).date() { "%H:%M" } else { "%H:%M on %-d %b" }).to_string()
}

/// Today's sessions, refreshed by the brain's tick at most once per `REFRESH_S`.
pub struct Today {
    claude_dir: PathBuf,
    codex_dir: PathBuf,
    /// (sessions, when last read, whether any read finished)
    pub(super) got: Mutex<(Arc<Vec<Session>>, Option<Timestamp>, bool)>,
    claude_reuse: adapters::ClaudeReuse,
    codex_reuse: adapters::CodexReuse,
}

impl Today {
    pub(super) fn new(claude_dir: &Path, codex_dir: &Path) -> Today {
        Today {
            claude_dir: claude_dir.into(),
            codex_dir: codex_dir.into(),
            got: Mutex::default(),
            claude_reuse: Default::default(),
            codex_reuse: Default::default(),
        }
    }

    /// Reads outside the lock: readers keep the last sessions meanwhile, and the time set first stops a second refresh.
    pub(super) fn refresh(&self, now: Timestamp) {
        self.refresh_after(now, REFRESH_S);
    }

    /// `refresh`, when the last read is `age_s` old.
    pub(super) fn refresh_after(&self, now: Timestamp, age_s: f64) {
        {
            let mut got = lock(&self.got);
            if got.1.is_some_and(|at| (now - at).as_secs_f64() < age_s) {
                return;
            }
            got.1 = Some(now);
        }
        let since = midnight(now);
        let (gemini, opencode) =
            (adapters::home().join(".gemini"), adapters::home().join(".local/share/opencode/opencode.db"));
        let mut all = vec![];
        if self.claude_dir.is_dir() {
            let reuse = Some(&self.claude_reuse);
            all.extend(adapters::claude_code(&self.claude_dir, since, false, None, None, &[], reuse));
        }
        if self.codex_dir.is_dir() {
            all.extend(adapters::codex(&self.codex_dir, since, false, Some(&self.codex_reuse)));
        }
        if gemini.join("tmp").is_dir() {
            all.extend(adapters::gemini(&gemini, since, false));
        }
        all.extend(adapters::antigravity(&gemini.join("antigravity-cli"), since, false));
        all.extend(adapters::grok(&adapters::grok_sessions(), since));
        if opencode.is_file() {
            all.extend(adapters::opencode(&opencode, since, false));
        }
        for (kind, home) in crate::container::logs() {
            all.extend(match kind.as_str() {
                "claude" => adapters::claude_code(&home.join(".claude/projects"), since, false, None, None, &[], None),
                "codex" => adapters::codex(&home.join(".codex/sessions"), since, false, None),
                "gemini" => adapters::gemini(&home.join(".gemini"), since, false),
                _ => adapters::opencode(&home.join(".local/share/opencode/opencode.db"), since, false),
            });
        }
        *lock(&self.got) = (Arc::new(all), Some(now), true);
    }

    pub(super) fn sessions(&self) -> Arc<Vec<Session>> {
        lock(&self.got).0.clone()
    }

    /// The sessions, when their read began, and whether one has finished, all of the same read.
    pub(super) fn last(&self) -> (Arc<Vec<Session>>, Option<Timestamp>, bool) {
        lock(&self.got).clone()
    }

    pub fn ready(&self) -> bool {
        lock(&self.got).2
    }
}

/// Every name a sender is tagged with: its terminal's address, its terminal's name, its role.
pub(super) fn aliases(rows: &[Value]) -> BTreeMap<String, String> {
    let role = |r: &Value| {
        r["labels"][team::ROLE].as_str().filter(|s| !s.is_empty()).unwrap_or(text(r, "address")).to_string()
    };
    rows.iter()
        .flat_map(|r| {
            ["address", "name"].map(|k| (text(r, k).to_string(), role(r))).into_iter().chain([(role(r), role(r))])
        })
        .filter(|(k, _)| !k.is_empty())
        .collect()
}

/// `report::aggregate` on this team's sessions, with agents and senders named by role. A folder belongs to one role.
pub fn team_report(rows: &[Value], today: &[Session], now: Timestamp) -> Value {
    let mine = sessions_of(rows, today);
    let hours = ((now - midnight(now)).as_secs_f64() / 3600.0).max(1.0);
    report::aggregate(&mine, Some(now), Some(hours))
}

/// Today's sessions of a team's agents, each named by its role.
pub(super) fn sessions_of(rows: &[Value], today: &[Session]) -> Vec<Session> {
    let alias = aliases(rows);
    let at: BTreeMap<&str, &str> =
        rows.iter().map(|r| (text(r, "address"), r["labels"][team::ROLE].as_str().unwrap_or(""))).collect();
    let mut by_cwd: BTreeMap<String, &String> = BTreeMap::new();
    for r in rows {
        if let (Some(c), Some(role)) = (real(r["cwd"].as_str()), alias.get(text(r, "address"))) {
            by_cwd.entry(c).or_insert(role);
        }
    }
    today
        .iter()
        .filter_map(|x| {
            let role = by_cwd.get(&real(x.cwd.as_deref())?)?;
            let mut x = x.clone();
            x.agent = role.to_string();
            for t in &mut x.turns {
                t.sender = alias.get(&t.sender).unwrap_or(&t.sender).clone();
                t.from = at.get(t.from.as_str()).copied().unwrap_or("").to_string(); // two teams can each have a "builder"
            }
            Some(x)
        })
        .collect()
}

/// The messages between a team's agents (`sessions_of` its rows) that led to work, as (from, to, when the receiver
/// began), oldest first.
pub(super) fn handovers(sessions: &[Session], roles: &BTreeSet<String>) -> Vec<(String, String, Timestamp)> {
    let mut out: Vec<(String, String, Timestamp)> = sessions
        .iter()
        .filter(|x| roles.contains(&x.agent))
        .flat_map(|x| x.turns.iter().map(move |t| (x, t)))
        .filter(|(x, t)| t.calls > report::EMPTY_CALLS && t.from != x.agent && roles.contains(&t.from))
        .filter_map(|(x, t)| Some((t.from.clone(), x.agent.clone(), t.ts?)))
        .collect();
    out.sort_by_key(|h| h.2);
    out
}

/// Each agent's place in the order work moved: 1 plus the highest step that handed work to it. The first handover of
/// each pair counts, unless it would close a circle.
pub(super) fn steps(handovers: &[(String, String, Timestamp)], roles: &[String]) -> BTreeMap<String, usize> {
    let mut before: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new(); // who hands work to each, directly or not
    let mut kept: BTreeSet<(&str, &str)> = BTreeSet::new();
    for (from, to, _) in handovers {
        let mut earlier = before.get(from.as_str()).cloned().unwrap_or_default();
        earlier.insert(from);
        if earlier.contains(to.as_str()) {
            continue;
        }
        kept.insert((from, to));
        before.entry(to).or_default();
        for (role, its) in &mut before {
            if *role == to || its.contains(to.as_str()) {
                its.extend(&earlier);
            }
        }
    }
    let mut out: BTreeMap<String, usize> = roles.iter().map(|r| (r.clone(), 1)).collect();
    for _ in roles {
        for (from, to) in &kept {
            let step = out.get(*from).map_or(1, |s| s + 1);
            out.entry(to.to_string()).and_modify(|s| *s = step.max(*s));
        }
    }
    out
}

/// Busy spans of one agent today: each turn from its start to its last call before the next turn, joined when
/// close. Times as epoch ms.
pub(super) fn busy_spans(sessions: &[&Session], since: Timestamp) -> Vec<(i64, i64)> {
    let mut starts: Vec<i64> =
        sessions.iter().flat_map(|x| x.turns.iter().filter_map(|t| t.ts)).map(|t| t.as_millisecond()).collect();
    let mut calls: Vec<i64> = sessions.iter().flat_map(|x| x.samples.iter().map(|(t, _)| t.as_millisecond())).collect();
    starts.sort_unstable();
    calls.sort_unstable();
    let mut out: Vec<(i64, i64)> = vec![];
    for (i, &start) in starts.iter().enumerate() {
        let next = starts.get(i + 1).copied().unwrap_or(i64::MAX);
        let end = calls.iter().copied().filter(|&c| c >= start && c < next).max().unwrap_or(start);
        let (start, end) = (start.max(since.as_millisecond()), end.max(start));
        if end < since.as_millisecond() {
            continue;
        }
        match out.last_mut() {
            Some(last) if start - last.1 <= SPAN_GAP_S * 1000 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

/// The bar of an agent at work when the last read of the logs (every `REFRESH_S`) shows no work since its turn began: it
/// had done nothing by then, so it has worked since that read, or since the turn began if that was later. A pause short
/// enough to join two bars gives no new one.
pub(super) fn unread_span(
    busy: &[(i64, i64)],
    began_ms: Option<f64>,
    read_at: Option<Timestamp>,
    now: Timestamp,
) -> Option<(i64, i64)> {
    let began = began_ms? as i64;
    if busy.last().is_some_and(|b| b.1 >= began - SPAN_GAP_S * 1000) {
        return None;
    }
    let now = now.as_millisecond();
    Some((began.max(read_at.map_or(0, |t| t.as_millisecond())).min(now), now))
}

/// When an agent's turn began: when it last changed state, or its start while it has reported none.
pub(super) fn turn_began(row: &Value) -> Option<f64> {
    let at = |k: &str| row[k].as_f64();
    at("status_ms").into_iter().chain(at("created_ms")).reduce(f64::max)
}

/// Whether an agent has worked and finished since the last read of the logs: its bars miss that work.
pub(super) fn unread_work(p: &Value, read_at: Option<Timestamp>, now: Timestamp) -> bool {
    let (Some(read), Some(since)) = (read_at, p["since_s"].as_i64()) else { return false };
    p["state"] != panes::WORKING && now.as_millisecond() - since * 1000 > read.as_millisecond()
}

pub(super) fn edges_of(rep: &Value, roles: &BTreeSet<String>) -> Vec<Value> {
    let num = |e: &Value, k: &str| e[k].as_i64().unwrap_or(0);
    objects(rep, "edges")
        .iter()
        .filter(|e| roles.contains(text(e, "from")) && roles.contains(text(e, "to")) && e["from"] != e["to"])
        .map(|e| {
            let noisy = num(e, "last_hour") >= report::NOISY_LAST_HOUR && num(e, "empty") * 2 > num(e, "wakes");
            json!({"from": e["from"], "to": e["to"], "wakes": e["wakes"], "empty": e["empty"],
                   "noisy": noisy.then(|| json!({"per_hour": e["last_hour"]}))})
        })
        .collect()
}

/// Groups for a big team, or None. A role's own `group` wins, then a lead and those reporting to it, then the first
/// word of the name.
pub fn groups(nodes: &[Value], edges: &[Value]) -> Option<Vec<Value>> {
    if nodes.len() <= GROUPS_ABOVE {
        return None;
    }
    let parent: BTreeMap<&str, &str> = nodes.iter().map(|n| (text(n, "role"), text(n, "parent"))).collect();
    let has_children: BTreeSet<&str> = parent.values().copied().filter(|p| !p.is_empty()).collect();
    let mut leads: BTreeSet<&str> = parent
        .iter()
        .filter(|(_, p)| p.is_empty() || !parent.contains_key(*p))
        .map(|(r, _)| *r)
        .filter(|r| has_children.contains(r))
        .collect();
    if let (1, Some(&boss)) = (leads.len(), leads.iter().next()) {
        // one coordinator over several leads: each of them is a group, and it stands alone
        let under: BTreeSet<&str> =
            parent.iter().filter(|(r, p)| **p == boss && has_children.contains(*r)).map(|(r, _)| *r).collect();
        if !under.is_empty() {
            leads = under.into_iter().chain([boss]).collect();
        }
    }
    let key = |n: &Value| -> String {
        if !text(n, "group").is_empty() {
            return text(n, "group").into();
        }
        let (mut r, mut seen) = (text(n, "role"), BTreeSet::new());
        while !r.is_empty() && seen.insert(r) {
            if leads.contains(r) {
                return r.into();
            }
            r = parent.get(r).copied().unwrap_or("");
        }
        text(n, "role").split('-').next().unwrap_or("").into()
    };
    let (mut out, mut where_): (Vec<(String, Value)>, BTreeMap<&str, String>) = (vec![], BTreeMap::new());
    for n in nodes {
        let k = key(n);
        where_.insert(text(n, "role"), k.clone());
        let at = out.iter().position(|g| g.0 == k).unwrap_or_else(|| {
            out.push((k.clone(), json!({"name": k, "roles": [], "states": {}, "need_you": 0, "edges": []})));
            out.len() - 1
        });
        let g = &mut out[at].1;
        g["roles"].as_array_mut()?.push(n["role"].clone());
        g["states"][text(n, "role")] = n["state"].clone();
        g["need_you"] = json!(g["need_you"].as_i64()? + NEEDS_YOU.iter().any(|x| n["state"] == *x) as i64);
    }
    let mut summed: Vec<((String, String), Value)> = vec![];
    for e in edges {
        let (Some(a), Some(b)) = (where_.get(text(e, "from")), where_.get(text(e, "to"))) else { continue };
        if a == b {
            continue;
        }
        let at = summed.iter().position(|x| x.0 == (a.clone(), b.clone())).unwrap_or_else(|| {
            summed.push(((a.clone(), b.clone()), json!({"to": b, "wakes": 0, "noisy": null})));
            summed.len() - 1
        });
        let t = &mut summed[at].1;
        t["wakes"] = json!(t["wakes"].as_i64()? + e["wakes"].as_i64().unwrap_or(0));
        if !e["noisy"].is_null()
            && (t["noisy"].is_null() || e["noisy"]["per_hour"].as_i64() > t["noisy"]["per_hour"].as_i64())
        {
            t["noisy"] = e["noisy"].clone();
        }
    }
    for ((a, _), t) in summed {
        out.iter_mut().find(|g| g.0 == a)?.1["edges"].as_array_mut()?.push(t);
    }
    Some(out.into_iter().map(|g| g.1).collect())
}

pub(super) fn subtitle(pane_list: &[Value], groups: &Option<Vec<Value>>, need: usize) -> String {
    let (total, mut rest) = (pane_list.len(), pane_list.len() - need);
    if need == 0 {
        let working = pane_list.iter().filter(|p| p["state"] == panes::WORKING).count();
        rest = total - working;
        let head = match (working, rest) {
            (w, r) if w > 0 && r > 0 => format!("{} working, {} idle or done.", word(w), word(r).to_lowercase()),
            (w, _) if w > 0 => format!("{} working.", word(w)),
            (_, r) if r > 0 => format!("{} idle or done.", word(r)),
            _ => String::new(),
        };
        return format!("{head} You'll get a notification if one needs you.").trim().into();
    }
    match (groups, rest) {
        (Some(g), _) => format!("{total} agents in {} groups. The other {rest} are working or done.", g.len()),
        (_, 0) => String::new(),
        (_, 1) => "The other one is working or done.".into(),
        _ => format!("The other {} are working or done.", word(rest).to_lowercase()),
    }
}

/// Minutes since the first live agent started.
pub(super) fn running_min(rows: &[Value], now: Timestamp) -> Value {
    started_ms(rows).map_or(Value::Null, |f| json!((now.as_millisecond() - f).max(0) / 60_000))
}

/// The team's latest Activity row. While it runs, only one from this run: a new team named like an old one would
/// otherwise read "Last on 8 Nov" until it does something. Rows carry minutes, so the start's own minute counts.
/// A running team with no start Assieme knows (one it only watches) shows only a row from today (`today_ms`).
pub(super) fn last_row<'a>(every: &'a [Value], rows: &[Value], stopped: bool, today_ms: i64) -> Option<&'a Value> {
    let first = every.first()?;
    match (stopped, started_ms(rows), row_ms(first)) {
        (false, Some(start), Some(at)) if at < start - 60_000 => None,
        (false, None, Some(at)) if at < today_ms => None,
        _ => Some(first),
    }
}

/// A stopped team's last run: from its first agent's start to its last agent's stop, with the fixes and the board
/// cards finished inside it (not every card the board ever finished, nor today's fixes before it).
pub(super) fn run_of(rows: &[Value], done: &[Value], team_name: &str) -> Value {
    let run = panes::current_run(rows);
    let starts: Vec<i64> = run.iter().filter_map(|r| r["created_ms"].as_i64()).filter(|m| *m != 0).collect();
    let ends: Vec<i64> = run
        .iter()
        .filter_map(|r| r["status_ms"].as_i64().filter(|m| *m != 0).or(r["created_ms"].as_i64().filter(|m| *m != 0)))
        .collect();
    let (Some(&start), Some(&end)) = (starts.iter().min(), ends.iter().max()) else { return Value::Null };
    let inside = |ms: Option<i64>| ms.is_some_and(|ms| start - 60_000 < ms && ms <= end); // rows are to the minute
    let fixed = done
        .iter()
        .filter(|r| r["by"] == "auto" && (r["outcome"] == "fixed" || r["action"] == "quiet") && inside(row_ms(r)))
        .count();
    let finished = objects(&tasks::board(team_name), "cards")
        .iter()
        .filter(|c| c["status"] == "done" && inside(c["moved_ms"].as_i64()))
        .count();
    let stopped_at = Timestamp::from_millisecond(end).map_or(String::new(), |t| local(t).strftime("%H:%M").to_string());
    json!({"minutes": ((end - start) / 60_000).max(0), "fixed": fixed, "tasks_done": finished, "stopped_at": stopped_at})
}

/// A role taken out of the saved team (Remove, or an added agent's Undo) leaves its finished terminal in the core's
/// list: it isn't the team's to start again, so it isn't shown. A team with no saved folder keeps every row.
pub(super) fn forget_removed(panes: &mut Vec<Value>, roster: &BTreeMap<String, Value>) {
    if !roster.is_empty() {
        panes.retain(|p| p["state"] != panes::EXITED || roster.contains_key(text(p, "role")));
    }
}

/// The map's node for each pane, in the panes' order; each pane also gets what depends on its terminal (`reachable`,
/// `session`, `briefed`).
fn nodes_of(
    pane_list: &mut [Value],
    rows: &[Value],
    alias: &BTreeMap<String, String>,
    found: bool,
    roster: &BTreeMap<String, Value>,
) -> Vec<Value> {
    let by_address: BTreeMap<&str, &Value> = rows.iter().map(|r| (text(r, "address"), r)).collect();
    let mut nodes: Vec<Value> = vec![];
    for p in pane_list {
        let r = by_address.get(text(p, "address")).copied().unwrap_or(&Value::Null);
        p["reachable"] = json!(!text(p, "address").starts_with("log:"));
        p["session"] = json!(if found { "default" } else { "assieme" });
        // Assieme never briefs an agent started outside it
        if r.is_object() && !found {
            p["briefed"] = json!(r["labels"][team::BRIEFED] == "1"); // a start can end before the brief (row 44)
        }
        if p["reachable"] == false && !p["fix"].is_null() {
            p["fix"]["buttons"] = json!([]);
        }
        let group = roster.get(text(p, "role")).map(|x| x["group"].clone()).unwrap_or(Value::Null);
        nodes.push(json!({"role": p["role"], "state": p["state"], "since_s": p["since_s"], "agent": p["agent"],
                          "parent": r["parent"].as_str().and_then(|x| alias.get(x)), "group": group}));
    }
    nodes
}

/// Pairs of agents whose notes could be held: those the report says could send less, not held already.
fn tips_of(rep: &Value, rows: &[Value], alias: &BTreeMap<String, String>, roles: &BTreeSet<String>) -> Vec<Value> {
    let cwd: BTreeMap<&str, &str> =
        rows.iter().filter_map(|r| Some((alias.get(text(r, "address"))?.as_str(), r["cwd"].as_str()?))).collect();
    let mut tips = vec![];
    for x in objects(rep, "send_less") {
        let (a, b) = (text(&x, "from"), text(&x, "to"));
        if let (true, true, Some(ca), Some(cb)) = (roles.contains(a), roles.contains(b), cwd.get(a), cwd.get(b))
            && !quiet::is_quiet(ca, cb)
        {
            tips.push(json!({"id": format!("{a}>{b}"), "from": a, "to": b, "share": x["share"], "from_cwd": ca, "to_cwd": cb}));
        }
    }
    tips
}

/// First pass: an agent stopped at today's limit shows the budget's question, and the question its first agent's card.
fn budget_pauses(pane_list: &mut [Value], nodes: &mut [Value], bud: &mut Value) {
    for ai in 0..objects(bud, "asks").len() {
        let ask = bud["asks"][ai].clone();
        for (p, n) in pane_list.iter_mut().zip(nodes.iter_mut()) {
            if !ask["roles"].as_array().is_some_and(|r| r.contains(&p["role"]))
                || p["state"] == panes::ASKING
                || p["state"] == panes::EXITED
            {
                continue;
            }
            let role = text(p, "role").to_string();
            let mut b = panes::button(&role, "budget", text(&ask, "label"), ask["scope"].as_str(), "");
            b["add"] = ask["add"].clone();
            // 21 Dec: keeping the pause is the recommended answer; it changes nothing until midnight
            let mut keep = panes::button(&role, "keep", text(&ask, "keep"), ask["scope"].as_str(), "");
            keep["recommended"] = json!(true);
            let kept = ask["kept"] == true;
            let buttons = if kept { vec![b] } else { vec![b, keep] };
            let mut f = panes::fix(&role, buttons, text(&ask, "text"), None);
            f["kept"] = json!(kept);
            // one question for the whole pause, put once: a team of eight at its limit is one decision
            f["asks"] = json!(!kept && bud["asks"][ai]["fix"].is_null());
            if ask["limit"].is_i64() {
                f["limit"] = ask["limit"].clone();
            }
            f["ask"] = json!("assieme");
            f["budget"] = ask["scope"].clone();
            f["who"] = ask["who"].clone();
            f["detail"] = ask["detail"].clone();
            p["detail"] = json!("Paused at today’s limit");
            n["paused"] = json!(true);
            let a = &mut bud["asks"][ai];
            a["fix"] = a.get("fix").cloned().unwrap_or(f["id"].clone());
            a["role"] = a.get("role").cloned().unwrap_or(json!(role));
            a["buttons"] = a.get("buttons").cloned().unwrap_or(f["buttons"].clone());
            p["fix"] = f;
        }
    }
}

/// Second pass: an agent paused after a fix that didn't work shows that card, unless a budget pause has it.
fn fix_pauses(team_name: &str, pane_list: &mut [Value], nodes: &mut [Value], strip: &mut Vec<Value>) {
    let live: BTreeSet<String> =
        pane_list.iter().filter(|p| p["state"] != panes::EXITED).map(|p| text(p, "role").to_string()).collect();
    for (p, n) in pane_list.iter_mut().zip(nodes.iter_mut()) {
        let role = text(p, "role").to_string();
        let card = if n["paused"] == true || p["state"] == panes::ASKING || p["state"] == panes::EXITED {
            None
        } else {
            fixes::pane_fix(team_name, &role, n["parent"].as_str().filter(|r| live.contains(*r)))
        };
        p["paused_by_fix"] = json!(card.is_some());
        if let Some(card) = card {
            // after Esc it usually reads idle, yet it is waiting for the person
            let why = if card["pause"]["memory"] == true { "its memory fills up" } else { "still stuck after a fix" };
            (p["fix"], p["detail"], n["paused"]) = (card, json!(format!("Paused: {why}")), json!(true));
            strip.retain(|x| x["role"] != role.as_str());
            strip.push(json!({"role": role, "state": panes::STUCK, "text": format!("{role} is paused: {why}")}));
        }
    }
    strip.sort_by_key(|x| panes::NEEDS_YOU.iter().position(|u| x["state"] == *u));
}

/// Third pass: an agent at its plan's limit, unless one of the passes before has paused it.
fn limit_pauses(
    pane_list: &mut [Value],
    nodes: &mut [Value],
    strip: &mut Vec<Value>,
    plan_limits: &Value,
    now: Timestamp,
) {
    for (p, n) in pane_list.iter_mut().zip(nodes.iter_mut()) {
        // at its plan's limit an agent waits for the reset: the person can do nothing about it
        let lim = &plan_limits[text(p, "agent")];
        if lim["reached"] == true
            && (p["state"] == panes::WORKING || p["state"] == panes::STUCK)
            && p["paused_by_fix"] != true
            && p["fix"]["budget"].is_null()
        {
            let back =
                lim["resets_at"].as_f64().map(|t| stopped_at((t * 1000.0) as i64, now)).filter(|t| !t.is_empty());
            let name = KIND_NAMES.iter().find(|k| p["agent"] == k.0).map_or(text(p, "agent"), |k| k.1);
            p["detail"] = json!(format!(
                "Stopped: {name} plan limit reached{}",
                back.map_or(String::new(), |b| format!(", back at {b}"))
            ));
            (p["state"], n["state"], p["fix"]) = (json!(panes::AT_LIMIT), json!(panes::AT_LIMIT), Value::Null);
            strip.retain(|x| x["role"] != p["role"]);
        }
    }
}

/// The window's title and the line under it.
pub(super) fn headline(pane_list: &[Value], map_groups: &Option<Vec<Value>>, bud: &Value) -> (String, String) {
    let need = pane_list.iter().filter(|p| waits_for_you(p)).count();
    let (mut title, mut sub) = (
        if need == 0 {
            "All quiet".to_string()
        } else {
            format!(
                "{} agent{} need{} you",
                word(need),
                if need == 1 { "" } else { "s" },
                if need == 1 { "s" } else { "" }
            )
        },
        subtitle(pane_list, map_groups, need),
    );
    let asks = objects(bud, "asks");
    if !asks.is_empty() && !pane_list.iter().any(needs_you) {
        let who: Vec<&str> = asks.iter().map(|a| text(a, "who")).collect();
        let covered: BTreeSet<String> =
            asks.iter().flat_map(|a| a["roles"].as_array().into_iter().flatten()).map(Value::to_string).collect();
        title = "Paused at today’s limit".into();
        sub = if asks.iter().any(|a| a["scope"] == budget::TEAM) {
            "The agents stopped where they were. Nothing is lost, and nothing was closed.".into()
        } else {
            format!(
                "{} stopped where {}.{}",
                who.join(" and "),
                if asks.len() == 1 { "it was" } else { "they were" },
                if pane_list.len() > covered.len() { " The others carry on." } else { "" }
            )
        };
    }
    (title, sub)
}

/// An agent that asks names the Board card that waits for the person: its own, or one it made that nobody has yet.
fn name_waiting_cards(pane_list: &mut [Value], cards: &[Value]) {
    for p in pane_list.iter_mut().filter(|p| p["state"] == panes::ASKING) {
        let whose = |c: &Value| if util::is_set(&c["role"]) { c["role"] == p["role"] } else { c["by"] == p["role"] };
        let card = cards.iter().find(|c| c["status"] != "done" && c["needs_you"] == true && whose(c));
        if let Some(title) = card.map(|c| c["title"].clone()) {
            p["holds"] = title;
        }
    }
}

/// What a working agent waits to run, or runs, by the queue for full tests and builds. `queued`: what it waits for, who
/// runs now (`role` is null for an agent of another team), and when it starts at the latest.
fn queued(pane_list: &mut [Value], rows: &[Value], now: Timestamp) {
    crate::queue::refresh(now);
    for p in pane_list.iter_mut().filter(|p| p["state"] == panes::WORKING) {
        let address = text(p, "address").to_string();
        let Some(mut q) = crate::queue::of_terminal(&address, now) else { continue };
        let what = match text(&q, "what") {
            "test" => "the full tests",
            "build" => "a build",
            _ => "a heavy command",
        };
        if q["waits"] == true {
            p["detail"] = json!(format!("Waits to run {what}"));
            if q["behind"].is_object() {
                let row = rows.iter().find(|r| r["address"] == q["behind"]["terminal"]);
                q["behind"]["role"] = row.map_or(Value::Null, |r| r["labels"][team::ROLE].clone());
            }
            p["queued"] = q;
        } else {
            p["detail"] = json!(format!("Running {what}"));
        }
    }
}

/// The Board's tasks as the team's header counts them, with the titles of those still in To do, oldest first; without
/// the team's own first card. None when it has no others.
fn task_counts(cards: &[Value]) -> Option<Value> {
    let mut others: Vec<&Value> = cards.iter().filter(|c| c["own"] != true).collect();
    others.sort_by_key(|c| c["ms"].as_i64());
    let todo: Vec<&Value> = others.iter().filter(|c| c["status"] == "todo").map(|c| &c["title"]).collect();
    let count = |status: &str| others.iter().filter(|c| c["status"] == status).count();
    (!others.is_empty())
        .then(|| json!({"done": count("done"), "review": count("review"), "total": others.len(), "todo": todo}))
}

/// How the team's run stands, and the Activity rows of what was done for the person.
fn run_summary(team_name: &str, rows: &[Value], cards: &[Value], now: Timestamp) -> (Value, Vec<Value>) {
    let today_date = local(now).strftime("%Y-%m-%d").to_string();
    let all = per_view("activity", || Rc::new(objects(&activity::list_rows(None, "all", None, Some(now)), "rows")));
    let every: Vec<Value> = all.iter().filter(|r| activity::is_of(r, team_name)).cloned().collect();
    let done: Vec<Value> =
        every.iter().filter(|r| DONE_FOR_YOU.iter().any(|a| r["action"] == *a)).take(DONE_ROWS).cloned().collect();
    let mine: Vec<&Value> = done.iter().filter(|r| text(r, "day") == today_date && r["by"] == "auto").collect();
    let fixes_today = json!({"fixed": mine.iter().filter(|r| r["outcome"] == "fixed" || r["action"] == "quiet").count(),
                             "checking": mine.iter().filter(|r| r["outcome"] == "checking").count()});
    let stopped = !rows.iter().any(|r| r["state"] == "live");
    let today_ms = local(now).start_of_day().map_or(0, |d| d.timestamp().as_millisecond());
    let last = last_row(&every, rows, stopped, today_ms);
    let open_tasks: Vec<&Value> = cards.iter().filter(|c| c["status"] != "done").collect();
    let run = json!({
        "stopped": stopped, "fixes_today": fixes_today,
        "last_at": last.map_or(Value::Null, |r| r["at"].clone()),
        "last_day": last.map_or(Value::Null, |r| r["day"].clone()),
        "running_min": if stopped { Value::Null } else { running_min(rows, now) },
        "started_ms": if stopped { None } else { started_ms(rows) },
        "open_tasks": open_tasks.len(), "own_task_open": open_tasks.iter().any(|c| c["own"] == true),
        "run": if stopped && !rows.is_empty() { run_of(rows, &done, team_name) } else { Value::Null },
    });
    (run, done)
}

/// The window's data for one team.
#[allow(clippy::too_many_arguments)]
pub(super) fn build(
    team_name: &str,
    rows: &[Value],
    agents: &[Agent],
    now: Timestamp,
    read: &dyn Fn(&str) -> String,
    answers: &Answers,
    today: &Today,
    st: &Value,
    found: bool,
    roster: &BTreeMap<String, Value>,
    plan_limits: &Value,
) -> Value {
    let edits = |role: &str| roster.get(role).map(|r| r["edits"] == true);
    let judged = panes::judged(rows, agents, &|role| edits(role) == Some(true));
    let agents = judged.as_deref().unwrap_or(agents);
    let v = panes::view(team_name, rows, agents, now, read, answers, st["show_commands"] == true);
    let alias = aliases(rows);
    let log_of = panes::matching(rows, agents);
    let log_name: BTreeMap<&str, &String> =
        log_of.iter().filter_map(|(t, a)| Some((a.name.as_str(), alias.get(t)?))).collect();
    let mut pane_list = objects(&v, "panes");
    forget_removed(&mut pane_list, roster);
    for p in &mut pane_list {
        p["edits"] = json!(edits(text(p, "role"))); // null for an agent Assieme didn't start
        p["kind"] = roster.get(text(p, "role")).map_or(Value::Null, |r| r["kind"].clone());
    }
    queued(&mut pane_list, rows, now);
    if let Some(run) =
        pane_list.iter().any(|p| p["state"] == panes::EXITED).then(|| comeback::run_of(team_name)).flatten()
    {
        let returns =
            |p: &Value| p["state"] == panes::EXITED && run.roles.get(text(p, "role")).is_some_and(|e| run.returns(e));
        pane_list.iter_mut().filter(|p| returns(p)).for_each(|p| p["can_return"] = json!(true));
    }
    let mut strip = objects(&v, "strip");
    let mut nodes = nodes_of(&mut pane_list, rows, &alias, found, roster);
    let roles: BTreeSet<String> = nodes.iter().map(|n| text(n, "role").to_string()).collect();
    let rep = team_report(rows, &today.sessions(), now);
    let edges = edges_of(&rep, &roles);
    let waits: Vec<Value> = log_of
        .values()
        .flat_map(|a| {
            a.waits_on
                .iter()
                .filter_map(|w| Some(json!({"from": log_name.get(a.name.as_str())?, "to": log_name.get(w.as_str())?})))
        })
        .collect();
    let map_groups = groups(&nodes, &edges);
    let tokens_of = |role: &str| rep["agents"][role]["tokens"].as_i64().unwrap_or(0);
    let total: i64 =
        rep["agents"].as_object().map_or(0, |a| a.values().map(|x| x["tokens"].as_i64().unwrap_or(0)).sum());
    let tips = if found { vec![] } else { tips_of(&rep, rows, &alias, &roles) };
    let mut bud = Value::Null;
    if !found {
        // agents found on this Mac get no limit: their messages can't be held
        let used = nodes.iter().map(|n| (text(n, "role").to_string(), tokens_of(text(n, "role")))).collect();
        bud = budget::view(team_name, &used, total, now);
        budget_pauses(&mut pane_list, &mut nodes, &mut bud);
    }
    fix_pauses(team_name, &mut pane_list, &mut nodes, &mut strip);
    limit_pauses(&mut pane_list, &mut nodes, &mut strip, plan_limits, now);
    ask_first(team_name, &mut pane_list, &tips, st, now);
    panes::mark_settling(&mut pane_list, &log_of, plan_limits);
    let (title, sub) = headline(&pane_list, &map_groups, &bud);
    let cards = objects(&tasks::board(team_name), "cards");
    name_waiting_cards(&mut pane_list, &cards);
    let (run, done) = run_summary(team_name, rows, &cards, now);
    let shares: Map<String, Value> = if total == 0 {
        Map::new()
    } else {
        roles.iter().map(|r| (r.clone(), json!((100.0 * tokens_of(r) as f64 / total as f64).round() as i64))).collect()
    };
    let spend = (total != 0).then(|| {
        let waste = rep["empty_tokens"].as_f64().unwrap_or(0.0) / total as f64;
        json!({"tokens": total, "waste_share": (waste * 1e4).round() / 1e4})
    });
    let mut out = json!({
        "team": team_name, "found": found, "stopped": run["stopped"], "fixes_today": run["fixes_today"],
        "last_at": run["last_at"], "last_day": run["last_day"], "running_min": run["running_min"],
        "started_ms": run["started_ms"], "open_tasks": run["open_tasks"],
        "own_task_open": run["own_task_open"], "run": run["run"],
        "title": title, "subtitle": sub, "budget": bud, "panes": pane_list, "strip": strip, "nodes": nodes, "edges": edges,
        "waits": waits, "groups": map_groups, "tips": tips, "done": done, "limits": plan_limits, "shares": shares, "spend": spend,
        "spend_ready": today.ready(),
        // brain-only (Brain::map strips it): the sessions with a tool call still open, for a pause's tool boundary
        "open_calls": agents.iter().filter(|a| !a.pending.is_empty()).map(status::session_id).collect::<Vec<_>>(),
    });
    if let Some(counts) = task_counts(&cards) {
        out["tasks"] = counts;
    }
    if found {
        out["run_by_assieme"] = json!(st["run_found"][team_name] == true);
    }
    // agents that start by themselves once a sign-in or Docker is ready
    let waiting = crate::newteam::team_folder(&crate::newteam::teams_dir(), team_name)
        .map(|f| crate::newteam::waiting(&f))
        .unwrap_or_default();
    if !waiting.is_empty() {
        out["waiting"] = json!(waiting);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_pause_offers_more_first() {
        let pause = |scope: &str, label: &str, keep: &str, limit: Value| {
            let mut bud = json!({"asks": [{"scope": scope, "who": "dev", "roles": ["dev"], "text": "t", "detail": "d",
                                           "label": label, "keep": keep, "add": 1, "limit": limit}]});
            let mut panes = [json!({"role": "dev", "state": panes::IDLE})];
            budget_pauses(&mut panes, &mut [json!({})], &mut bud);
            let fix = panes[0]["fix"].take();
            let labels: Vec<String> = objects(&fix, "buttons").iter().map(|b| text(b, "label").to_string()).collect();
            assert_eq!(bud["asks"][0]["buttons"], fix["buttons"]);
            (labels.join(", "), fix.get("limit").cloned())
        };
        let (one, team) = ("Keep it paused until midnight", "Keep paused");
        assert_eq!(
            pause("dev", "Allow 1M more", one, json!(3_000_000)),
            (format!("Allow 1M more, {one}"), Some(json!(3_000_000)))
        );
        assert_eq!(
            pause("*", "Allow 2M more", team, json!(10_000_000)),
            (format!("Allow 2M more, {team}"), Some(json!(10_000_000)))
        );
        assert_eq!(pause("dev", "Carry on", one, Value::Null).1, None, "its limit no longer applies");
    }

    /// A pause is one question however many agents it holds, and none once the person keeps it.
    #[test]
    fn a_limit_pause_asks_once_and_not_after_keep_paused() {
        let paused = |kept: bool| {
            let mut bud = json!({"asks": [{"scope": "*", "who": "crew", "roles": ["dev", "qa"], "text": "t", "detail": "d",
                                           "label": "Allow 1M more", "keep": "Keep paused", "add": 1, "kept": kept}]});
            let mut panes = ["dev", "qa"].map(|r| json!({"role": r, "state": panes::IDLE}));
            budget_pauses(&mut panes, &mut [json!({}), json!({})], &mut bud);
            let need = panes.iter().filter(|p| waits_for_you(p)).count();
            assert!(panes.iter().all(|p| p["fix"]["kept"] == kept && p["fix"]["budget"] == "*"), "{panes:?}");
            (need, objects(&panes[1]["fix"], "buttons").len())
        };
        assert_eq!(paused(false), (1, 2));
        assert_eq!(paused(true), (0, 1), "only Allow more is left");
    }

    #[test]
    fn a_limit_that_resets_another_day_names_the_day() {
        let now = Timestamp::from_second(1_800_000_000).unwrap();
        let resets = now + jiff::SignedDuration::from_hours(72);
        let mut panes = [json!({"role": "dev", "agent": "claude", "state": panes::WORKING})];
        let limits = json!({"claude": {"reached": true, "resets_at": resets.as_second()}});
        limit_pauses(&mut panes, &mut [json!({})], &mut vec![], &limits, now);
        let day = stopped_at(resets.as_millisecond(), now);
        assert!(day.contains(" on "), "{day}");
        assert_eq!(panes[0]["detail"], format!("Stopped: Claude plan limit reached, back at {day}"));
    }

    #[test]
    fn a_waiting_agents_line_names_what_it_waits_for_and_who_runs() {
        let _scratch = crate::testkit::scratch("view-queue");
        let ask = |root: u32, what: &str| {
            crate::queue::ask(crate::queue::Job {
                ticket: root.into(),
                root,
                terminal: format!("q{root}"),
                what: what.into(),
                part: "sleep 61.7".into(),
                ..Default::default()
            })
        };
        let me = std::process::id(); // its tests run below this process, as an agent's do below its terminal's first
        assert!(ask(me, "test") && !ask(900_002, "build"));
        let row = |address: &str, role: &str| json!({"address": address, "labels": {team::ROLE: role}});
        let first = format!("q{me}");
        let look = |rows: &[Value]| {
            let pane = |address: &str| json!({"address": address, "state": panes::WORKING, "detail": "thinking"});
            let mut panes = [pane(&first), pane("q900002")];
            queued(&mut panes, rows, status::now_utc());
            panes
        };
        let both = [row(&first, "builder-1"), row("q900002", "builder-3")];
        assert_eq!(look(&both)[0]["detail"], "thinking", "a rule may still refuse it");
        let mut tests = std::process::Command::new("sleep").arg("61.7").spawn().unwrap();
        let [runs, waits] = look(&both);
        assert_eq!((&runs["detail"], &runs["queued"]), (&json!("Running the full tests"), &Value::Null));
        assert_eq!(waits["detail"], "Waits to run a build");
        assert_eq!(waits["queued"]["behind"]["role"], "builder-1");
        assert_eq!(look(&both[1..])[1]["queued"]["behind"]["role"], Value::Null, "an agent of another team");
        tests.kill().unwrap();
        tests.wait().unwrap();
        let [ended, waits] = look(&both);
        assert_eq!(ended["detail"], "thinking");
        assert_eq!(waits["queued"]["behind"], Value::Null, "it starts within a second");
    }

    /// The log is read once for all the teams of one view, and each team still gets its own rows.
    #[test]
    fn a_view_reads_the_activity_log_once() {
        let _scratch = crate::testkit::scratch("activity-once");
        let now = status::now_utc();
        for (action, team) in [("nudge", Some("one")), ("nudge", Some("two")), ("fix_mode", None), ("nudge", None)] {
            live::record(live::Record { action, agent: team.unwrap_or("all"), by: "auto", team, ..Default::default() });
        }
        VIEW_MEMO.with(|s| *s.borrow_mut() = Some(ViewMemo::new()));
        let _end = ViewMemoGuard;
        let last = |team: &str| run_summary(team, &[], &[], now).0["last_at"].clone();
        let agents = |team: &str| {
            run_summary(team, &[], &[], now).1.iter().map(|r| text(r, "agent").to_string()).collect::<Vec<_>>()
        };
        assert_eq!(agents("one"), ["one"]);
        assert!(last("none").is_string(), "a change to a setting is every team's");
        std::fs::remove_file(live::log_path()).unwrap();
        assert_eq!(agents("two"), ["two"]);
    }
}
