//! Where the reviewer's answers come from: a model server already running on this Mac, a computer on the network
//! the person paired, or the person's Claude plan. The person's choice lives in the settings; the pairing (address,
//! pinned IP and key) in a 0600 file in the state folder, listed in `SECRET_PATHS`. No RPC ever returns the key.

use super::net::{self, Endpoint, NetError};
use crate::server::{BrainError, Handler, Handlers};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const LOCAL_PORTS: [u16; 4] = [1234, 11434, 8080, 1337];
pub const PROBE_MS: u64 = 300;
const PAIR_FILE: &str = "reviewer-pair.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Claude,
    Server { base: String, model: String },
    Paired { model: String },
    None,
}

impl Source {
    /// What the review panel calls the source: "From a review by <name> ...".
    pub fn name(&self) -> &'static str {
        match self {
            Source::Claude => "your Claude plan",
            Source::Server { base, .. } => {
                match base.rsplit(':').next().and_then(|p| p.trim_end_matches('/').parse().ok()) {
                    Some(1234) => "LM Studio on this Mac",
                    Some(11434) => "Ollama on this Mac",
                    Some(8080) => "llama.cpp on this Mac",
                    Some(1337) => "Jan on this Mac",
                    _ => "the model server on this Mac",
                }
            }
            Source::Paired { .. } => "your paired computer",
            Source::None => "no source",
        }
    }
}

/// The reviewer's RPC methods; the note reads the agents' branches through `reviews`.
pub struct Reviewer {
    pub reviews: Arc<crate::review::Review>,
}

/// A computer on the network: longer than a port on this Mac, short enough for a settings screen.
pub(crate) const NETWORK_MS: u64 = 2000;

/// What answers now, in the default order: a server already running, then a paired computer, then the plan.
pub fn discover() -> Vec<Source> {
    let claude = crate::ask::installed().iter().any(|a| a == "claude");
    discover_on(&LOCAL_PORTS, paired(), claude)
}

fn discover_on(ports: &[u16], paired: Option<Endpoint>, claude: bool) -> Vec<Source> {
    let mut found = vec![];
    for port in ports {
        let base = format!("http://127.0.0.1:{port}");
        let e = Endpoint { base: base.clone(), pin: None, key: None };
        let served = net::models(&e, PROBE_MS).unwrap_or_default();
        found.extend(served.into_iter().map(|model| Source::Server { base: base.clone(), model }));
    }
    if let Some(e) = paired {
        found.extend(net::models(&e, NETWORK_MS).unwrap_or_default().into_iter().map(|model| Source::Paired { model }));
    }
    if claude {
        found.push(Source::Claude);
    }
    found
}

const UNENCRYPTED: &str = "This connection is not encrypted: other devices on this network can read the key and \
     the work sent for review. Pair over Tailscale to encrypt it.";

fn pair_path() -> PathBuf {
    crate::quiet::state_dir().join(PAIR_FILE)
}

/// Check the address rules, resolve and pin, and list `/v1/models` with the key. `keep` also saves
/// `reviewer-pair.json` (0600), which every later check uses: only once the person chose a model there.
pub fn pair(address: &str, key: &str, keep: bool) -> Result<(Endpoint, Vec<String>), NetError> {
    let file = pair_path();
    // agents are denied the key only at the default place (`permissions::SECRET_PATHS`): XDG_STATE_HOME moves it
    if file != PathBuf::from(crate::rules::home()).join(".local/state/assieme").join(PAIR_FILE) {
        return Err(NetError::NotAllowed("pairing needs the default state folder; unset XDG_STATE_HOME"));
    }
    pair_at(&file, address, key, keep)
}

fn pair_at(file: &Path, address: &str, key: &str, keep: bool) -> Result<(Endpoint, Vec<String>), NetError> {
    let address = address.trim().trim_end_matches('/');
    let base = if address.contains("://") { address.to_string() } else { format!("http://{address}") };
    let key = Some(key.trim().to_string()).filter(|k| !k.is_empty());
    // an HTTP header can't hold it, and the call would fail as if the computer were away
    if key.as_deref().is_some_and(|k| !k.bytes().all(|b| b.is_ascii_graphic())) {
        return Err(NetError::NotAllowed("the key can hold only letters, digits and symbols, without spaces"));
    }
    let e = pinned(Endpoint { base, pin: None, key })?;
    let served = net::models(&e, NETWORK_MS)?;
    if keep {
        save(file, &e).map_err(|_| NetError::Bad(SAVE_FAILED.into()))?;
    }
    Ok((e, served))
}

const SAVE_FAILED: &str = "the pairing could not be saved";

/// Plain HTTP is pinned to the address checked now; `resolve_checked` applies the address rules first.
fn pinned(mut e: Endpoint) -> Result<Endpoint, NetError> {
    e.pin = Some(net::resolve_checked(&e)?);
    Ok(e)
}

/// A model server on this Mac, written the way `discover` finds it: plain HTTP to a loopback host, with a port.
pub(crate) fn on_this_mac(base: &str) -> bool {
    let Ok(uri) = base.parse::<ureq::http::Uri>() else { return false };
    let host = uri.host().unwrap_or_default().trim_start_matches('[').trim_end_matches(']');
    uri.scheme_str() == Some("http")
        && uri.port_u16().is_some()
        && matches!(uri.path(), "" | "/")
        && ["127.0.0.1", "::1", "localhost"].contains(&host.to_ascii_lowercase().as_str())
}

fn save(file: &Path, e: &Endpoint) -> std::io::Result<()> {
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
    let text = json!({"base": e.base, "pin": e.pin, "key": e.key}).to_string();
    assieme_core::paths::write_atomic_private(file, text.as_bytes())
}

pub fn paired() -> Option<Endpoint> {
    paired_at(&pair_path())
}

fn paired_at(file: &Path) -> Option<Endpoint> {
    let v: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let base = v["base"].as_str()?.to_string();
    let pin = Some(v["pin"].as_str()?.parse().ok()?);
    Some(Endpoint { base, pin, key: v["key"].as_str().map(str::to_string) })
}

pub fn chosen(settings: &Value) -> Source {
    serde_json::from_value(settings["reviewer"]["source"].clone()).unwrap_or(Source::None)
}

/// A pairing failure in words the person reads.
fn words(e: NetError) -> String {
    let sentence = |s: &str| {
        let mut c = s.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect::<String>() + ".")
    };
    match e {
        NetError::NotAllowed(s) => sentence(s),
        NetError::Bad(s) if s == SAVE_FAILED => sentence(&s),
        NetError::Bad(_) => "The computer could not be reached.".into(),
        NetError::PinMismatch => "The computer's address changed while pairing. Try again.".into(),
        NetError::Timeout => "The computer did not answer in time.".into(),
        NetError::Http(401 | 403) => "The computer refused the key.".into(),
        NetError::Http(code) => format!("The computer answered with HTTP {code}."),
    }
}

/// Whether the source answers now: a server or paired computer lists its models within `PROBE_MS`; the Claude plan
/// always does.
fn answers(source: &Source) -> bool {
    match source {
        Source::Claude => true,
        Source::None => false,
        _ => super::admission::endpoint(source).is_some_and(|e| net::models(&e, PROBE_MS).is_ok()),
    }
}

/// `reviewer.sources`, `reviewer.pair`, `reviewer.choose`, `reviewer.status` and the note's methods. None of them
/// returns the key.
pub fn handlers(this: Arc<Reviewer>) -> Handlers {
    let sources: Handler = Box::new(|_, _| Ok(json!({"sources": discover()})));
    let pair: Handler = Box::new(|p, _| {
        let text = |k: &str| p[k].as_str().unwrap_or("");
        // Without a model it only looks: a computer paired before stays in use until the person chooses this one.
        let model = p["model"].as_str();
        let (e, models) =
            self::pair(text("address"), text("key"), model.is_some()).map_err(|e| BrainError::new(words(e)))?;
        if let Some(model) = model {
            crate::settings::set_value("reviewer.source", &json!({"kind": "paired", "model": model}), None)?;
        }
        // allowed, but the person is told: plain HTTP on a home network is readable by its other devices
        let warning = net::readable_on_network(&e.base).then_some(UNENCRYPTED);
        Ok(json!({"models": models, "warning": warning}))
    });
    let choose: Handler = Box::new(|p, _| {
        let source: Source = serde_json::from_value(p["source"].clone())
            .map_err(|_| BrainError::new("That review source is not recognised."))?;
        if matches!(source, Source::Paired { .. }) && paired().is_none() {
            return Err(BrainError::new("Pair a computer on the network first."));
        }
        let settings = crate::settings::set_value("reviewer.source", &p["source"], None)?;
        Ok(json!({"source": chosen(&settings)}))
    });
    let status: Handler = Box::new(|_, _| {
        let source = chosen(&crate::settings::load(None));
        Ok(json!({"source": source, "answers": answers(&source)}))
    });
    let mut all: Handlers = vec![
        ("reviewer.sources", sources),
        ("reviewer.pair", pair),
        ("reviewer.choose", choose),
        ("reviewer.status", status),
    ];
    all.extend(super::note::handlers(this.reviews.clone()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reviewer::net::tests::{ok, serve};
    use std::os::unix::fs::PermissionsExt;

    fn models_reply(ids: &[&str]) -> String {
        ok(&json!({"data": ids.iter().map(|id| json!({"id": id})).collect::<Vec<_>>()}))
    }

    #[test]
    fn discovery_lists_a_running_server_first() {
        let (port, _) = serve(vec![models_reply(&["qwen3"])]);
        // Port 9 (discard) has no listener on a test machine: it answers with a refusal and is skipped.
        let (other, _) = serve(vec![models_reply(&["gemma"])]);
        let ip = "127.0.0.1".parse().ok();
        let paired = Endpoint { base: format!("http://127.0.0.1:{other}"), pin: ip, key: Some("k".into()) };
        let found = discover_on(&[9, port], Some(paired), true);
        let base = format!("http://127.0.0.1:{port}");
        let want = [Source::Server { base, model: "qwen3".into() }, Source::Paired { model: "gemma".into() }];
        assert_eq!(found, [&want[..], &[Source::Claude]].concat());
        assert_eq!(discover_on(&[9], None, false), vec![]);
    }

    #[test]
    fn pairing_keeps_the_key_private_and_pinned() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/reviewer-pair.json");
        let (port, _) = serve(vec![models_reply(&["gemma", "qwen3"]), models_reply(&["gemma", "qwen3"])]);
        let address = format!("localhost:{port}");
        assert_eq!(pair_at(&file, &address, "secret-key", false).unwrap().1, vec!["gemma", "qwen3"]);
        assert!(!file.exists(), "looking saves nothing");
        pair_at(&file, &address, "secret-key", true).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        let e = paired_at(&file).unwrap();
        assert_eq!(e.base, format!("http://localhost:{port}"));
        assert!(e.pin.is_some_and(|ip| ip.is_loopback()), "{e:?}");
        assert_eq!(e.key.as_deref(), Some("secret-key"));
        assert!(!format!("{e:?}").contains("secret-key"));
    }

    #[test]
    fn pairing_over_https_is_refused_for_now() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("reviewer-pair.json");
        assert!(matches!(pair_at(&file, "https://studio.example:8443", "k", true), Err(NetError::NotAllowed(_))));
        assert!(!file.exists());
        // A file with no pin is not a pairing.
        std::fs::write(&file, r#"{"base": "http://192.168.1.20:1234", "pin": null, "key": "k"}"#).unwrap();
        assert_eq!(paired_at(&file), None);
    }

    #[test]
    fn pairing_failures_read_plainly() {
        assert_eq!(
            words(NetError::Bad("io: Connection refused (os error 61)".into())),
            "The computer could not be reached."
        );
        assert_eq!(words(NetError::Bad(SAVE_FAILED.into())), "The pairing could not be saved.");
    }

    #[test]
    fn pairing_refuses_a_public_plain_address() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("reviewer-pair.json");
        for address in ["http://8.8.8.8:1234", "8.8.8.8:1234", "example.com:1234"] {
            assert!(matches!(pair_at(&file, address, "k", true), Err(NetError::NotAllowed(_))), "{address}");
        }
        assert!(matches!(pair_at(&file, "192.168.1.20:1234", "", true), Err(NetError::NotAllowed(_))), "no key");
        assert!(matches!(pair_at(&file, "192.168.1.20:1234", "two words", true), Err(NetError::NotAllowed(_))));
        assert!(!file.exists());
        assert_eq!(paired_at(&file), None);
    }

    #[test]
    fn the_settings_keep_a_reviewer_choice() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let fresh = crate::settings::load(Some(&file));
        assert_eq!(fresh["reviewer"], json!({"source": {"kind": "none"}, "plan_cap": 50}));
        assert_eq!(chosen(&fresh), Source::None);
        let server = json!({"kind": "server", "base": "http://127.0.0.1:1234", "model": "qwen3"});
        let set = crate::settings::set_value("reviewer", &json!({"source": server, "plan_cap": 20}), Some(&file));
        let got = set.unwrap();
        assert_eq!(got["reviewer"], json!({"source": server, "plan_cap": 20}));
        let want = Source::Server { base: "http://127.0.0.1:1234".into(), model: "qwen3".into() };
        assert_eq!(chosen(&crate::settings::load(Some(&file))), want);
        let paired = json!({"kind": "paired", "model": "gemma"});
        let got = crate::settings::set_value("reviewer.source", &paired, Some(&file)).unwrap();
        assert_eq!(chosen(&got), Source::Paired { model: "gemma".into() });
        assert_eq!(got["reviewer"]["plan_cap"], 20);
        for bad in [
            json!({"source": {"kind": "codex"}}),
            json!({"source": {"kind": "server", "base": "http://8.8.8.8", "model": "m"}}),
            json!({"source": {"kind": "server", "base": "https://any.host", "model": "m"}}),
            json!({"source": {"kind": "server", "base": "http://127.0.0.1", "model": "m"}}),
            json!({"source": {"kind": "server", "base": "http://192.168.1.20:1234", "model": "m"}}),
            json!({"plan_cap": 500}),
            json!({"colour": "red"}),
        ] {
            assert!(crate::settings::set_value("reviewer", &bad, Some(&file)).is_err(), "{bad}");
        }
        assert!(crate::settings::set_value("reviewer.source", &json!({"kind": "codex"}), Some(&file)).is_err());
        assert_eq!(chosen(&crate::settings::load(Some(&file))), Source::Paired { model: "gemma".into() });
    }

    #[test]
    fn a_server_is_named_by_its_port() {
        let name = |port: &str| Source::Server { base: format!("http://127.0.0.1:{port}"), model: "m".into() }.name();
        assert_eq!(
            ["1234", "11434", "8080", "1337", "9999"].map(name),
            [
                "LM Studio on this Mac",
                "Ollama on this Mac",
                "llama.cpp on this Mac",
                "Jan on this Mac",
                "the model server on this Mac"
            ]
        );
    }

    #[test]
    fn the_pairing_file_is_a_secret_path() {
        let listed = format!("~/.local/state/assieme/{PAIR_FILE}");
        assert!(crate::permissions::SECRET_PATHS.contains(&listed.as_str()));
        // The default state folder, which is the same on macOS and Linux.
        if std::env::var_os("XDG_STATE_HOME").is_none_or(|x| x.is_empty()) {
            let home = std::env::home_dir().unwrap();
            assert_eq!(pair_path(), home.join(&listed[2..]));
        }
    }
}
