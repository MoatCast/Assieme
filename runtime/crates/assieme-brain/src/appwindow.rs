//! A session's requests to Assieme's app: open a window, or quit. The service can't reach the app, so it keeps the
//! request and opens the app in the background; macOS tells the running app, which takes the request (`app.take`).
use crate::prelude::*;
use crate::runtime::Runtime;
use crate::server::{Call, Handler};
use crate::util::lock;
use serde_json::json;
use std::sync::Mutex;

/// A request the app hasn't taken by then is dropped.
const EXPIRES_S: i64 = 60;
pub const VIEWS: [&str; 4] = ["terminals", "review", "settings", "new_team"];

#[derive(Default)]
pub struct Requests(Mutex<Option<(Value, i64)>>);

impl Requests {
    /// `app.open`: a later request replaces an earlier one.
    pub fn open(&self, p: &Value, now_s: i64) -> Result<Value, BrainError> {
        let text = |k: &str| p[k].as_str().filter(|s| !s.is_empty());
        if let Some(view) = text("view").filter(|v| !VIEWS.contains(v)) {
            return Err(BrainError::new(format!("No view named {view}. Use one of: {}.", VIEWS.join(", "))));
        }
        let request = json!({"kind": "open", "team": text("team"), "role": text("role"), "view": text("view")});
        *lock(&self.0) = Some((request, now_s));
        Ok(json!({"ok": true}))
    }

    /// `app.quit`: only with the list of agents the quit stops, so the person's yes names them.
    pub fn quit(&self, stops: &[String], live: &[String], now_s: i64) -> Value {
        if !same(stops, live) {
            return json!({"ok": false, "detail": format!(
                "Quitting also stops these agents: {}. Call again with that list as stops.",
                live.join(", ")
            )});
        }
        *lock(&self.0) = Some((json!({"kind": "quit", "stops": stops}), now_s));
        json!({"ok": true, "detail": "Assieme is quitting."})
    }

    /// `app.take`: the waiting request, once; null when none, when it expired, or for a quit when the agents it would
    /// stop are no longer the ones the person agreed to.
    pub fn take(&self, now_s: i64, live: impl FnOnce() -> Vec<String>) -> Value {
        let Some((request, at)) = lock(&self.0).take() else { return Value::Null };
        if now_s - at > EXPIRES_S {
            return Value::Null;
        }
        if request["kind"] == "quit" {
            let stops: Vec<String> = serde_json::from_value(request["stops"].clone()).unwrap_or_default();
            if !same(&stops, &live()) {
                return Value::Null;
            }
        }
        request
    }
}

fn same(a: &[String], b: &[String]) -> bool {
    let sorted = |v: &[String]| {
        let mut v = v.to_vec();
        v.sort();
        v.dedup();
        v
    };
    sorted(a) == sorted(b)
}

/// Each agent running on this Mac, as `team/role`. Another machine's keep running when Assieme quits.
pub fn live_here(rt: &Runtime) -> Result<Vec<String>, BrainError> {
    let rows = rt.list(&Default::default(), true)?;
    Ok(rows
        .iter()
        .filter(|r| r["state"] == "live")
        .filter_map(|r| {
            let labels = &r["labels"];
            Some(format!("{}/{}", labels[crate::team::TEAM].as_str()?, labels[crate::team::ROLE].as_str()?))
        })
        .collect())
}

fn open_app() {
    if !cfg!(test) {
        let _ = std::process::Command::new("open").args(["-g", "-b", "dev.assieme.app"]).status();
    }
}

fn now_s() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// `app.open`, `app.quit` and `app.take`: never routed to another machine.
pub fn handlers(this: Arc<Requests>, rt: Runtime) -> Handlers {
    let rt = Arc::new(rt);
    let me = this.clone();
    let open: Handler = Box::new(move |p, _: &Call| {
        let got = me.open(&p, now_s())?;
        open_app();
        Ok(got)
    });
    let (me, at) = (this.clone(), rt.clone());
    let quit: Handler = Box::new(move |p, _: &Call| {
        let stops: Vec<String> = serde_json::from_value(p["stops"].clone()).unwrap_or_default();
        let got = me.quit(&stops, &live_here(&at)?, now_s());
        if got["ok"] == true {
            open_app();
        }
        Ok(got)
    });
    let take: Handler = Box::new(move |_, _: &Call| Ok(this.take(now_s(), || live_here(&rt).unwrap_or_default())));
    vec![("app.open", open), ("app.quit", quit), ("app.take", take)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_request_is_taken_once_and_expires() {
        let r = Requests::default();
        r.open(&json!({"team": "t", "role": "b", "view": "review"}), 100).unwrap();
        let want = json!({"kind": "open", "team": "t", "role": "b", "view": "review"});
        assert_eq!(r.take(110, Vec::new), want);
        assert_eq!(r.take(110, Vec::new), Value::Null);
        r.open(&json!({"view": "settings"}), 100).unwrap();
        assert_eq!(r.take(161, Vec::new), Value::Null, "expired");
        r.open(&json!({"view": "settings"}), 100).unwrap();
        r.open(&json!({"team": "t"}), 101).unwrap();
        assert_eq!(r.take(102, Vec::new), json!({"kind": "open", "team": "t", "role": null, "view": null}));
        assert!(r.open(&json!({"view": "garden"}), 100).is_err());
    }

    #[test]
    fn quitting_names_the_agents_it_stops() {
        let tmp = crate::testkit::Temp::new();
        let sock = tmp.0.join("core.sock");
        let row = |address: &str, role: &str| json!({"address": address, "state": "live", "labels": {"assieme.team": "t", "assieme.role": role}});
        let rows = json!([row("t1", "b"), row("t2", "c"), row("gpu/t9", "d"), {"address": "t3", "state": "live", "labels": {}}]);
        let _core = crate::testkit::FakeCore::start(
            &sock,
            std::collections::HashMap::from([("terminal.list", json!({"terminals": rows}))]),
        );
        let live = live_here(&Runtime::new("t", Some(sock))).unwrap();
        assert_eq!(live, names(&["t/b", "t/c"]), "another machine's agents keep running");
        let r = Requests::default();
        let got = r.quit(&names(&["t/b"]), &live, 100);
        assert_eq!(
            got,
            json!({"ok": false, "detail": "Quitting also stops these agents: t/b, t/c. Call again with that list as stops."})
        );
        assert_eq!(r.take(100, || live.clone()), Value::Null, "no request kept");
        assert_eq!(r.quit(&names(&["t/c", "t/b"]), &live, 100)["ok"], true);
    }

    #[test]
    fn a_quit_is_dropped_when_another_agent_started() {
        let r = Requests::default();
        let live = names(&["t/b"]);
        r.quit(&live, &live, 100);
        assert_eq!(r.take(101, || live.clone()), json!({"kind": "quit", "stops": ["t/b"]}));
        r.quit(&live, &live, 100);
        assert_eq!(r.take(101, || names(&["t/b", "t/new"])), Value::Null);
    }
}
