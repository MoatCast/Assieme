//! Who waits on whom: work waiting, wait edges between agents, and the stall alarm.
use super::*;

/// Every name an agent is addressed by: our name and its short forms.
pub(super) fn aliases(agents: &[Agent]) -> BTreeMap<String, usize> {
    let mut alias: BTreeMap<String, usize> = agents.iter().enumerate().map(|(i, a)| (a.name.clone(), i)).collect();
    for (i, a) in agents.iter().enumerate() {
        for short in [a.name.rsplit(':').next(), a.name.rsplit('-').next()].into_iter().flatten() {
            alias.entry(short.into()).or_insert(i);
        }
    }
    alias
}

/// A message sent to an idle agent after its last turn began, that started no turn: work is waiting.
pub(super) fn work_waiting(agents: &mut [Agent], now: Timestamp, alias: &BTreeMap<String, usize>) {
    for s in 0..agents.len() {
        for (ts, target) in agents[s].sends.clone() {
            let Some(&r) = alias.get(&target).filter(|&&r| r != s) else { continue };
            let (sender, receiver) = (agents[s].name.clone(), agents[r].name.clone());
            agents[s].peers.insert(receiver);
            agents[r].peers.insert(sender.clone());
            let a = &mut agents[r];
            if a.state == IDLE
                && secs(now, ts) > GRACE
                && a.turn_start.is_none_or(|t| ts > t)
                && a.last.is_none_or(|l| ts > l)
            {
                a.state = WORK_WAITING.into();
                a.detail = format!("message from {sender} {} ago started no turn", ago(secs(now, ts)));
            }
        }
    }
}

/// F2: who each agent is blocked on. Also links agents that woke each other into one team.
pub(super) fn wait_edges(agents: &mut [Agent], alias: &BTreeMap<String, usize>) {
    for a in 0..agents.len() {
        for (_, sender) in agents[a].wakes.clone() {
            if let Some(&s) = alias.get(&sender).filter(|&&s| s != a) {
                let (an, sn) = (agents[a].name.clone(), agents[s].name.clone());
                agents[a].peers.insert(sn);
                agents[s].peers.insert(an);
            }
        }
    }
    for a in 0..agents.len() {
        let cmd = agents[a].tool().map(|t| t.command.clone()).unwrap_or_default();
        let waited: Vec<String> = message_targets(&cmd, "wait")
            .iter()
            .filter_map(|t| alias.get(t))
            .map(|&w| agents[w].name.clone())
            .collect();
        let me = &agents[a];
        if me.state == WAITING_ON_YOU {
            agents[a].waits_on = vec!["you".into()];
        } else if me.state == WORKING && !waited.is_empty() {
            // `asm wait <agent>`: busy on paper, blocked in fact
            agents[a].detail = format!("waiting for {}", waited.join(", "));
            agents[a].waits_on = waited;
        } else if me.state == IDLE {
            // its last message this turn went to X, and X has not answered since: it may wait on X
            let sends: Vec<(Timestamp, usize)> = me
                .sends
                .iter()
                .filter_map(|(ts, t)| alias.get(t).filter(|&&x| x != a).map(|&x| (*ts, x)))
                .filter(|(ts, _)| me.turn_start.is_none_or(|start| *ts >= start))
                .collect();
            let latest = sends.iter().copied().fold(None::<(Timestamp, usize)>, |best, s| match best {
                Some(b) if s.0 <= b.0 => Some(b),
                _ => Some(s),
            });
            if let Some((ts, x)) = latest
                && !me.wakes.iter().any(|(w_ts, w)| *w_ts > ts && alias.get(w) == Some(&x))
            {
                agents[a].waits_on = vec![agents[x].name.clone()];
                agents[a].sent_at = Some(ts);
            }
        }
    }
    // X took A's message and finished with nothing open: that was a report, not a request. Repeat until stable.
    let mut changed = true;
    while changed {
        changed = false;
        for a in 0..agents.len() {
            let me = &agents[a];
            let Some(&x) = me.waits_on.first().filter(|_| me.state == IDLE).and_then(|w| alias.get(w)) else {
                continue;
            };
            let other = &agents[x];
            let sent = me.sent_at;
            let answered =
                other.wakes.iter().any(|(w_ts, w)| sent.is_some_and(|s| *w_ts >= s) && alias.get(w) == Some(&a))
                    || matches!((other.turn_start, sent), (Some(t), Some(s)) if t > s);
            if other.state == IDLE && other.waits_on.is_empty() && answered {
                agents[a].waits_on.clear();
                changed = true;
            }
        }
    }
}

/// F2: teams where nobody is making progress but work is open. Returns one description per stalled team.
pub fn stalls(agents: &[Agent], now: Timestamp) -> Vec<Value> {
    let by: BTreeMap<&str, usize> = agents.iter().enumerate().map(|(i, a)| (a.name.as_str(), i)).collect();
    let (mut seen, mut out) = (BTreeSet::<&str>::new(), vec![]);
    for start in agents {
        if seen.contains(start.name.as_str()) || start.peers.is_empty() {
            continue;
        }
        let (mut team, mut todo) = (vec![], vec![start]);
        while let Some(a) = todo.pop() {
            if !seen.insert(&a.name) {
                continue;
            }
            team.push(a);
            todo.extend(
                a.peers
                    .iter()
                    .filter(|p| !seen.contains(p.as_str()))
                    .filter_map(|p| by.get(p.as_str()))
                    .map(|&i| &agents[i]),
            );
        }
        if team.len() < 2 {
            continue;
        }
        let moving =
            team.iter().any(|a| matches!(a.state.as_str(), WORKING | WAITING_ON_SUBAGENTS) && a.waits_on.is_empty());
        let blocked = team
            .iter()
            .any(|a| !a.waits_on.is_empty() || matches!(a.state.as_str(), STUCK | WORK_WAITING | WAITING_ON_YOU));
        let quiet = team.iter().map(|a| a.last.map_or(0.0, |l| secs(now, l))).fold(f64::INFINITY, f64::min);
        if moving || !blocked || quiet < GRACE {
            continue;
        }
        let mut roots: Vec<((usize, bool), Vec<&Agent>)> = vec![];
        for a in &team {
            let (r, looped) = root(a, agents, &by);
            if !std::ptr::eq(&agents[r], *a) || a.state != IDLE {
                match roots.iter_mut().find(|(k, _)| *k == (r, looped)) {
                    Some((_, v)) => v.push(a),
                    None => roots.push(((r, looped), vec![a])),
                }
            }
        }
        let others = |r: usize, deps: &[&Agent]| -> Vec<String> {
            let mut v: Vec<String> =
                deps.iter().filter(|d| !std::ptr::eq(**d, &agents[r])).map(|d| d.name.clone()).collect();
            v.sort();
            v
        };
        let mut ranked: Vec<&((usize, bool), Vec<&Agent>)> = roots.iter().collect();
        ranked.sort_by_key(|(_, deps)| std::cmp::Reverse(deps.len()));
        let parts: Vec<String> = ranked
            .iter()
            .map(|((r, looped), deps)| {
                let o = others(*r, deps);
                let who = if o.is_empty() {
                    String::new()
                } else {
                    let verb = if o.len() > 1 { "agents wait" } else { "agent waits" };
                    format!("{} {verb} on {} ({}); ", o.len(), agents[*r].name, o.join(", "))
                };
                who + &blocker(&agents[*r], *looped)
            })
            .collect();
        let mut names: Vec<&str> = team.iter().map(|a| a.name.as_str()).collect();
        names.sort();
        let roots: Vec<Value> = roots
            .iter()
            .map(|((r, looped), deps)| {
                json!({"agent": agents[*r].name, "state": agents[*r].state, "looped": looped,
                       "waiting": others(*r, deps)})
            })
            .collect();
        out.push(json!({"team": names, "quiet_seconds": quiet as i64, "roots": roots,
                        "text": format!("Team stalled for {}: {}", ago(quiet), parts.join("; "))}));
    }
    out
}

/// Follow waits-on links to the agent at the end of the chain -> (agent, true if the chain loops).
pub(super) fn root(a: &Agent, agents: &[Agent], by: &BTreeMap<&str, usize>) -> (usize, bool) {
    let mut path = vec![by[a.name.as_str()]];
    while let Some(&next) = agents[*path.last().unwrap()].waits_on.first().and_then(|w| by.get(w.as_str())) {
        if path.contains(&next) {
            return (next, true);
        }
        path.push(next);
    }
    (*path.last().unwrap(), false)
}

pub(super) fn blocker(r: &Agent, looped: bool) -> String {
    match r.state.as_str() {
        WAITING_ON_YOU => format!("{} waits on you ({})", r.name, r.detail),
        STUCK => format!("{} is stuck ({})", r.name, r.detail),
        EXITED => format!("{} has exited (its session is closed)", r.name),
        WORK_WAITING => format!("{} never started on its message ({})", r.name, r.detail),
        _ if looped => format!("{} and {} wait on each other", r.name, r.waits_on.first().map_or("", |w| w.as_str())),
        _ => format!("{} is idle with nothing to do", r.name),
    }
}
