//! `wait`: when a team's status has news for a session, decided from readings of `mcp.status`, without I/O.
use serde_json::{Map, Value, json};

/// How long a team rests with nobody working before the wait ends.
const QUIET_S: u64 = 30;

pub struct Waiter {
    agents: Vec<String>,
    seen: Map<String, Value>,
    quiet: u64,
}

impl Waiter {
    /// `agents`: the agents watched, all when empty; `seen`: each agent's mark already reported.
    pub fn new(agents: Vec<String>, seen: Map<String, Value>) -> Waiter {
        Waiter { agents, seen, quiet: 0 }
    }

    /// One reading of mcp.status, `elapsed` seconds after the last. Some(reply) ends the wait; a reply with `error`
    /// ends it with that text.
    pub fn read(&mut self, status: &Value, elapsed: u64) -> Option<Value> {
        let rows = status["agents"].as_array().cloned().unwrap_or_default();
        if rows.iter().any(|r| r.get("mark").is_none()) {
            return Some(json!({"error": crate::mcpserver::OLDER}));
        }
        let name = |r: &Value| r["agent"].as_str().unwrap_or("").to_string();
        if let Some(missing) = self.agents.iter().find(|a| !rows.iter().any(|r| name(r) == **a)) {
            let all: Vec<String> = rows.iter().map(name).collect();
            let team = status["team"].as_str().unwrap_or("the team");
            return Some(
                json!({"error": format!("No agent named {missing} in {team}. Its agents: {}.", all.join(", "))}),
            );
        }
        let watched: Vec<&Value> =
            rows.iter().filter(|r| self.agents.is_empty() || self.agents.contains(&name(r))).collect();
        let working = |r: &Value| r["starting"] == true || (r["state"] == "working" && r["dismissed"] != true);
        // a dismissed alert reads as working, but nobody is: it is no news either
        let resting = |r: &Value| r["starting"] == true || r["state"] == "working";
        let news: Vec<Value> = watched
            .iter()
            .filter(|r| !resting(r) && self.seen.get(&name(r)) != Some(&r["mark"]))
            .map(|r| (*r).clone())
            .collect();
        if !news.is_empty() {
            for r in &news {
                self.seen.insert(name(r), r["mark"].clone());
            }
            return Some(self.reply("news", news));
        }
        if watched.iter().any(|r| working(r)) {
            self.quiet = 0;
            return None;
        }
        self.quiet += elapsed;
        (self.quiet >= QUIET_S).then(|| self.reply("nobody_working", vec![]))
    }

    pub fn timed_out(&self) -> Value {
        self.reply("timeout", vec![])
    }

    fn reply(&self, reason: &str, agents: Vec<Value>) -> Value {
        json!({"reason": reason, "agents": agents, "seen": self.seen})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(agent: &str, state: &str, mark: &str) -> Value {
        json!({"agent": agent, "state": state, "mark": mark, "starting": false})
    }

    fn status(rows: &[Value]) -> Value {
        json!({"team": "crew", "agents": rows})
    }

    fn seen(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs.iter().map(|(a, m)| (a.to_string(), json!(m))).collect()
    }

    #[test]
    fn an_idle_agent_is_news_once() {
        let s = status(&[row("a", "idle", "idle|3|k")]);
        let got = Waiter::new(vec![], Map::new()).read(&s, 0).unwrap();
        assert_eq!(got["reason"], "news");
        assert_eq!(got["agents"][0]["agent"], "a");
        assert_eq!(got["seen"], json!({"a": "idle|3|k"}));
        assert!(Waiter::new(vec![], seen(&[("a", "idle|3|k")])).read(&s, 0).is_none());
    }

    #[test]
    fn working_or_starting_is_never_news() {
        let mut starting = row("b", "idle", "idle||");
        starting["starting"] = json!(true);
        let s = status(&[row("a", "working", "working|3|"), starting]);
        let mut w = Waiter::new(vec![], Map::new());
        assert!(w.read(&s, 0).is_none());
        assert!(w.read(&s, 60).is_none(), "someone is working");
        let mut closed = row("a", "working", "working|3|stuck|x");
        closed["dismissed"] = json!(true);
        let mut w = Waiter::new(vec![], Map::new());
        assert!(w.read(&status(std::slice::from_ref(&closed)), 0).is_none());
        let got = w.read(&status(&[closed]), 30).unwrap();
        assert_eq!((&got["reason"], &got["agents"]), (&json!("nobody_working"), &json!([])));
    }

    #[test]
    fn a_whole_turn_between_readings_is_news() {
        let s = status(&[row("a", "idle", "idle|5|k2")]);
        let got = Waiter::new(vec![], seen(&[("a", "idle|4|k")])).read(&s, 0).unwrap();
        assert_eq!((&got["reason"], &got["seen"]["a"]), (&json!("news"), &json!("idle|5|k2")));
    }

    #[test]
    fn agents_limits_the_wait() {
        let s = status(&[row("a", "idle", "idle|1|"), row("b", "working", "working|2|")]);
        let mut w = Waiter::new(vec!["b".into()], Map::new());
        assert!(w.read(&s, 0).is_none(), "a's news isn't watched");
        let s = status(&[row("a", "working", "working|1|"), row("b", "idle", "idle|2|")]);
        let mut w = Waiter::new(vec!["b".into()], seen(&[("b", "idle|2|")]));
        assert!(w.read(&s, 0).is_none());
        assert_eq!(w.read(&s, 30).unwrap()["reason"], "nobody_working", "a's work isn't watched");
        let got = Waiter::new(vec!["zed".into()], Map::new()).read(&s, 0).unwrap();
        assert_eq!(got["error"], "No agent named zed in crew. Its agents: a, b.");
    }

    #[test]
    fn an_agent_without_its_brief_is_news() {
        let got = Waiter::new(vec![], Map::new()).read(&status(&[row("a", "idle", "idle||")]), 0).unwrap();
        assert_eq!(got["reason"], "news");
        let older = status(&[json!({"agent": "a", "state": "idle"})]);
        let got = Waiter::new(vec![], Map::new()).read(&older, 0).unwrap();
        assert_eq!(got["error"], crate::mcpserver::OLDER);
    }

    #[test]
    fn a_resting_team_ends_after_thirty_seconds() {
        let resting = status(&[row("a", "idle", "idle|1|")]);
        let busy = status(&[row("a", "working", "working|2|")]);
        let mut w = Waiter::new(vec![], seen(&[("a", "idle|1|")]));
        assert!(w.read(&resting, 0).is_none());
        assert!(w.read(&resting, 25).is_none());
        assert!(w.read(&busy, 5).is_none(), "work starts the 30 seconds again");
        assert!(w.read(&resting, 25).is_none());
        let got = w.read(&resting, 5).unwrap();
        assert_eq!(got["reason"], "nobody_working");
        assert_eq!(got["seen"], json!({"a": "idle|1|"}));
        assert_eq!(w.timed_out(), json!({"reason": "timeout", "agents": [], "seen": {"a": "idle|1|"}}));
    }

    #[test]
    fn the_replys_seen_gives_no_news_again() {
        let s = status(&[row("a", "idle", "idle|1|"), row("b", "stuck", "stuck|2|hang")]);
        let got = Waiter::new(vec![], seen(&[("c", "idle|9|")])).read(&s, 0).unwrap();
        assert_eq!(got["agents"].as_array().unwrap().len(), 2);
        assert_eq!(got["seen"]["c"], "idle|9|", "given marks are kept");
        let again: Map<String, Value> = serde_json::from_value(got["seen"].clone()).unwrap();
        assert!(Waiter::new(vec![], again).read(&s, 0).is_none());
    }
}
