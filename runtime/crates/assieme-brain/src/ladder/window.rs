//! The canonical window of a Claude Code or Codex transcript: one line per step, newest last. The export and the
//! reader at run time both take it from here, so training never sees other text.
use crate::adapters::{self, Read, get, get_str, get_true, id_of, or_obj};
use crate::prelude::*;
use crate::{detect, limits, util};
use regex::Regex;
use std::borrow::Cow;

/// About 2,000 tokens.
pub const WINDOW_BYTES: usize = 8000;
const SAID: usize = 300; // characters of a prompt or message
const SHOWN: usize = 200; // characters of a call's input, an output's tail or an error
/// Without it a finished turn ends on the agent's last message, as a turn in progress does.
const TURN_ENDS: &str = "turn ends";

/// Claude Code's results for a call the person refused, and Codex's: at the start of the output only, so a file that
/// quotes the words is not read as a refusal.
static REFUSED_BY_PERSON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(The user doesn't want to (proceed with this tool use|take this action)|(?i:(exec command )?(rejected|aborted) by (the )?user))")
        .unwrap()
});

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum What {
    /// A prompt, or Codex's task start: a turn begins.
    Prompt,
    Say,
    Call {
        /// The row of its result.
        done: Option<usize>,
        /// A call that puts a question or a plan to the person.
        asks: bool,
        refused: bool,
    },
    Result,
    /// An API error a turn can end in.
    Error {
        limit: bool,
    },
    /// A reached limit, from the log's structured fields.
    Limit,
    /// The turn's end: Claude Code's `end_turn`, Codex's task complete.
    End,
    /// The person stopped the turn; `at_tool` only when they declined a permission prompt (the turn's last call was
    /// refused, with nothing said after it). Esc on a running call is a plain interruption.
    Aborted {
        at_tool: bool,
    },
    /// A line that changes no turn.
    Note,
}

#[derive(Debug, Clone)]
pub(crate) struct Step {
    pub row: usize,
    pub at: Option<Timestamp>,
    pub what: What,
    /// "" for a step the window shows no line for; a call's line lacks its "call " or "pending call ".
    pub line: String,
}

impl Step {
    /// What the person asked, when this step opens a turn: a person's prompt reads "person: ...", while a teammate's
    /// message, Codex's empty task start and a slash command's rows (`<command-name>`, `<command-message>`,
    /// `<local-command-stdout>`) open none.
    pub fn asked(&self) -> Option<&str> {
        let said = self.line.strip_prefix("person: ").filter(|_| self.what == What::Prompt)?;
        let command = ["<command-name>", "<command-message>", "<local-command-"].iter().any(|t| said.starts_with(t));
        (!command).then_some(said)
    }
}

/// The text of a transcript's steps up to and including row `upto`.
pub fn window(rows: &[Map<String, Value>], upto: usize) -> String {
    text(&steps(&rows[..rows.len().min(upto.saturating_add(1))]), upto)
}

/// [`window`] from steps already read: a step never depends on a later row, so both give the same text.
pub(crate) fn text(steps: &[Step], upto: usize) -> String {
    let end = steps.partition_point(|s| s.row <= upto);
    let (mut lines, mut size) = (vec![], 0);
    for s in steps[..end].iter().rev().filter(|s| !s.line.is_empty()) {
        let line = match s.what {
            What::Call { done, .. } if done.is_some_and(|row| row <= upto) => format!("call {}", s.line),
            What::Call { .. } => format!("pending call {}", s.line),
            _ => s.line.clone(),
        };
        size += line.len() + usize::from(!lines.is_empty());
        if size > WINDOW_BYTES {
            break;
        }
        lines.push(line);
    }
    lines.reverse();
    lines.join("\n")
}

/// A transcript's steps in row order. A row in a shape this can't read adds no step.
pub(crate) fn steps(rows: &[Map<String, Value>]) -> Vec<Step> {
    let mut b = Builder::default();
    for (i, o) in rows.iter().enumerate() {
        b.row = i;
        b.at = o.get("timestamp").and_then(crate::model::parse_ts);
        let _ = if o.contains_key("payload") { b.codex(o) } else { b.claude(o) };
    }
    b.steps
}

#[derive(Default)]
struct Builder {
    steps: Vec<Step>,
    row: usize,
    at: Option<Timestamp>,
    /// Calls waiting for a result: id -> (step, tool).
    open: BTreeMap<String, (usize, String)>,
    /// Calls already seen and rows already read: a resumed session's log repeats earlier rows.
    calls: BTreeSet<String>,
    seen: BTreeSet<String>,
    /// Claude Code message id -> its end step, moved to the message's last row.
    ends: BTreeMap<String, usize>,
    /// A Codex subagent's log: its prompts come from an agent.
    subagent: bool,
}

/// A text without secrets, paths and numbers, on one line, cut to `max` characters. Secrets go first: blanking the
/// numbers or cutting could leave part of a key that no longer matches.
pub(crate) fn clean(text: &str, max: usize) -> String {
    util::words(&detect::scrub(&scrub_secrets(text))).join(" ").chars().take(max).collect()
}

/// An output's last two non-empty lines. Secrets go before the cut: a key block's last lines name no key.
fn tail(output: &str) -> String {
    let output = scrub_secrets(output);
    let lines: Vec<&str> = util::lines(&output).into_iter().filter(|l| !l.trim().is_empty()).collect();
    clean(&lines[lines.len().saturating_sub(2)..].join(" "), SHOWN)
}

/// The strings inside a value scrubbed one by one: written as JSON, a line break would hide where a key starts.
fn scrubbed(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(scrub_secrets(s)),
        Value::Array(a) => Value::Array(a.iter().map(scrubbed).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), scrubbed(v))).collect()),
        other => other.clone(),
    }
}

/// A call's main input: its command, file, search or question; else the whole input.
fn main_input(input: &Value) -> String {
    const MAIN: [&str; 9] =
        ["command", "file_path", "notebook_path", "pattern", "path", "url", "query", "description", "prompt"];
    let question = || input.get("questions")?.get(0)?.get("question")?.as_str();
    match MAIN.iter().find_map(|k| input.get(*k).and_then(Value::as_str)).or_else(question) {
        Some(found) => found.into(),
        None => match input {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => {
                let mut input = scrubbed(other);
                input.sort_all_objects();
                input.to_string()
            }
        },
    }
}

/// An output as text: a string, or the texts of its blocks.
fn output_of(content: Option<&Value>) -> Read<String> {
    match content {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(Value::Array(a)) => Ok(adapters::texts(a, "\n", false)?.unwrap_or_default()),
        _ => Ok(String::new()),
    }
}

impl Builder {
    fn push(&mut self, what: What, line: String) {
        self.steps.push(Step { row: self.row, at: self.at, what, line });
    }

    fn said(&mut self, what: What, who: &str, text: &str) {
        if !text.trim().is_empty() {
            self.push(what, format!("{who}: {}", clean(text, SAID)));
        }
    }

    fn prompt(&mut self, text: &str, from_agent: bool) {
        let person = !from_agent && adapters::wake_sender(text).0 == crate::model::HUMAN;
        let what = match text.strip_prefix("[Request interrupted") {
            Some(rest) => What::Aborted { at_tool: rest.starts_with(" by user for tool use]") && self.declined() },
            None => What::Prompt,
        };
        self.said(what, if person { "person" } else { "team" }, text);
    }

    /// The turn's last call was refused by the person and the agent said nothing after it: a stop there is a no at a
    /// permission prompt, not Esc on a running call.
    fn declined(&self) -> bool {
        (self.steps.iter().rev())
            .take_while(|s| s.what != What::Prompt)
            .find_map(|s| match s.what {
                What::Call { refused, .. } => Some(refused),
                What::Say => Some(false),
                _ => None,
            })
            .unwrap_or(false)
    }

    fn error(&mut self, what: What, text: &str) {
        self.push(what, format!("api error: {}", clean(text, SHOWN)));
    }

    fn limit(&mut self, name: &str, resets: Option<f64>) {
        let now = self.at.map(adapters::seconds);
        // the minutes are the brain's own figure, so they stay a number
        let back = match (resets, now) {
            (Some(r), Some(now)) => format!(", resets in {} min", ((r - now) / 60.0).ceil().max(0.0) as i64),
            _ => String::new(),
        };
        self.push(What::Limit, format!("limit: {}{back}", clean(name, SHOWN)));
    }

    fn call(&mut self, id: String, tool: &str, input: &str, asks: bool) {
        if !id.is_empty() && !self.calls.insert(id.clone()) {
            return;
        }
        let tool = clean(tool, SHOWN);
        self.open.insert(id, (self.steps.len(), tool.clone()));
        self.push(What::Call { done: None, asks, refused: false }, format!("{tool}: {}", clean(input, SHOWN)));
    }

    fn result(&mut self, id: &str, failed: bool, output: &str, by_person: bool) {
        let Some((step, tool)) = self.open.remove(id) else { return };
        if let What::Call { done, refused, .. } = &mut self.steps[step].what {
            *done = Some(self.row);
            *refused = failed && (by_person || REFUSED_BY_PERSON.is_match(output));
        }
        let how = if failed { "error" } else { "ok" };
        self.push(What::Result, format!("result {tool} {how}: {}", tail(output)));
    }

    fn claude(&mut self, o: &Map<String, Value>) -> Read<()> {
        if let Some(uuid) = o.get("uuid").and_then(Value::as_str)
            && !self.seen.insert(uuid.into())
        {
            return Ok(());
        }
        // as limits.rs: Claude Code 2.1 writes `quotaLimits` on its error row, older versions `rate_limit_info`
        for key in ["rate_limit_info", "quotaLimits"] {
            if let Some(Value::Object(info)) = o.get(key)
                && info.get("status").and_then(Value::as_str) == Some("rejected")
            {
                let name = info.get("rateLimitType").and_then(Value::as_str).unwrap_or("window");
                let resets = info.get("resetsAt").and_then(Value::as_f64);
                self.limit(name, resets);
            }
        }
        let kind = o.get("type").and_then(Value::as_str);
        if kind == Some("system") {
            match o.get("subtype").and_then(Value::as_str) {
                Some("compact_boundary") => self.push(What::Note, "compact".into()),
                Some("api_error") => {
                    let e = o.get("error").and_then(Value::as_object);
                    let said = get_str(e, "formatted").or_else(|| get_str(e, "message")).unwrap_or("");
                    self.error(What::Note, said); // a try that is repeated
                }
                _ => {}
            }
            return Ok(());
        }
        let msg = or_obj(o.get("message"))?;
        let content = get(msg, "content");
        let blocks: Vec<&Map<String, Value>> = match content {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_object).collect(),
            _ => vec![],
        };
        let is = |b: &Map<String, Value>, t: &str| b.get("type").and_then(Value::as_str) == Some(t);
        let from_agent = get_true(Some(o), "isSidechain");
        if kind == Some("assistant") {
            if get_true(Some(o), "isApiErrorMessage") {
                let said = adapters::try_text_of(content.unwrap_or(&Value::Null))?.unwrap_or_default();
                let limit = matches!(
                    o.get("error").and_then(Value::as_str),
                    Some("rate_limit" | "billing_error" | "authentication_failed")
                ) || said.starts_with("Prompt is too long");
                // the limit line above, when there is one, belongs after the error it explains
                let after = self.steps.pop_if(|s| s.row == self.row && s.what == What::Limit);
                self.error(What::Error { limit }, &said);
                self.steps.extend(after);
                return Ok(());
            }
            for block in &blocks {
                if is(block, "text") {
                    self.said(What::Say, "agent", block.get("text").and_then(Value::as_str).unwrap_or(""));
                } else if is(block, "tool_use") {
                    let tool = get_str(Some(block), "name").unwrap_or("?");
                    let input = main_input(block.get("input").unwrap_or(&Value::Null));
                    let asks = matches!(tool, "AskUserQuestion" | "ExitPlanMode");
                    self.call(id_of(block.get("id")), tool, &input, asks);
                }
            }
            if get_str(msg, "stop_reason") == Some("end_turn") {
                let id = id_of(get(msg, "id"));
                if let Some(&earlier) = self.ends.get(&id) {
                    // shortcut: a window cut between two rows of one message still shows this line; a reader at run
                    // time sees that only until the message's next row, milliseconds later
                    (self.steps[earlier].what, self.steps[earlier].line) = (What::Note, String::new());
                }
                if !id.is_empty() {
                    self.ends.insert(id, self.steps.len());
                }
                self.push(What::End, TURN_ENDS.into());
            }
        } else if kind == Some("user") && !get_true(Some(o), "isMeta") && !get_true(Some(o), "isCompactSummary") {
            if let Some(said) = adapters::try_text_of(content.unwrap_or(&Value::Null))? {
                self.prompt(&said, from_agent);
            }
            let by_person = get_str(Some(o), "toolUseResult").is_some_and(|r| r.starts_with("User rejected"));
            for block in blocks.iter().filter(|b| is(b, "tool_result")) {
                let output = output_of(block.get("content"))?;
                let failed = get_true(Some(block), "is_error");
                self.result(&id_of(block.get("tool_use_id")), failed, &output, by_person);
            }
        }
        Ok(())
    }

    fn codex(&mut self, o: &Map<String, Value>) -> Read<()> {
        let row_type = o.get("type").and_then(Value::as_str);
        if row_type == Some("compacted") {
            self.push(What::Note, "compact".into());
            return Ok(());
        }
        let p = or_obj(o.get("payload"))?;
        if row_type == Some("session_meta") {
            let source = get(p, "source").and_then(Value::as_object);
            self.subagent = get(source, "subagent").is_some_and(util::is_set);
            return Ok(());
        }
        let role = get_str(p, "role");
        match get_str(p, "type") {
            Some("message") if role == Some("user") => {
                let said = adapters::joined(get(p, "content"), " ")?;
                if !adapters::injected(&said) {
                    self.prompt(&said, self.subagent);
                }
            }
            Some("message") if role == Some("assistant") => {
                self.said(What::Say, "agent", &adapters::joined(get(p, "content"), " ")?);
            }
            // a message between agents; the event of the same name repeats the agent's own message
            Some("agent_message") if row_type == Some("response_item") => {
                self.said(What::Note, "team", &adapters::joined(get(p, "content"), " ")?);
            }
            Some("task_started") => self.push(What::Prompt, String::new()),
            Some("task_complete") => self.push(What::End, TURN_ENDS.into()),
            Some("turn_aborted") => self.push(What::Aborted { at_tool: self.declined() }, String::new()),
            Some("function_call" | "custom_tool_call") => {
                let p = p.ok_or(adapters::Bad)?;
                let tool = get_str(Some(p), "name").unwrap_or("?");
                let mut input = adapters::codex_command(p)?;
                if input.is_empty() {
                    let raw = p.get("arguments").or_else(|| p.get("input")).cloned().unwrap_or_default();
                    let parsed = raw.as_str().and_then(|s| util::parse_json(s).ok());
                    input = main_input(&parsed.unwrap_or(raw));
                }
                self.call(id_of(p.get("call_id")), tool, &input, tool == "request_user_input");
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let output = adapters::output_text(get(p, "output"))?;
                let refused = REFUSED_BY_PERSON.is_match(&output);
                let failed = refused || detect::codex_failed(&output);
                self.result(&id_of(get(p, "call_id")), failed, &output, refused);
            }
            Some("token_count") => {
                if let (Some(Value::Object(rl)), Some(at)) = (get(p, "rate_limits"), self.at)
                    && !limits::codex_credits(rl)
                {
                    let now = adapters::seconds(at);
                    let reached = limits::codex_windows(rl, now, now).into_iter().find(|w| w.1 >= 100.0);
                    if let Some((name, _, resets)) = reached {
                        self.limit(name, resets.and_then(|r| r.as_f64()));
                    }
                }
            }
            Some(kind @ ("error" | "stream_error")) => {
                let said = get_str(p, "message").unwrap_or("");
                let info = get(p, "codex_error_info").map(adapters::as_text).unwrap_or_default();
                let limit =
                    ["usage_limit", "rate_limit", "context_window", "unauthorized"].iter().any(|w| info.contains(w));
                let what = if kind == "error" { What::Error { limit } } else { What::Note };
                self.error(what, said);
            }
            _ => {}
        }
        Ok(())
    }
}

/// A text with its keys, tokens and passwords replaced by `<secret>`.
pub fn scrub_secrets(text: &str) -> String {
    static SECRETS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        const NAME: &str = r"[A-Za-z0-9_.-]*(?:KEY|TOKEN|SECRET|PASSWORD|PASSWD)[A-Za-z0-9_.-]*";
        const QUOTED: &str = r#""(?:\\.|[^"\\])*"|'[^']*'"#;
        // where a word starts, after a printed `\n`, or after URL-encoded (also twice: `%253D`) or escaped text
        const STARTS: &str = r"(^|[^A-Za-z0-9]|\\[nrt]|%(?:25)*[0-9A-Fa-f]{2}|\\u00[0-9A-Fa-f]{2})";
        [
            // a block with no end line was cut off: the rest of the text is inside it
            (
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)".into(),
                "<secret>",
            ),
            (r"sk-ant-[A-Za-z0-9_-]+".into(), "<secret>"),
            // `sk-` only where a word starts: "task-list" holds no key
            (format!("{STARTS}sk-[A-Za-z0-9_-]{{8,}}"), "${1}<secret>"),
            (r"(?:ghp_|gho_|github_pat_)[A-Za-z0-9_]+|xox[abpr]-[A-Za-z0-9-]+|AKIA[0-9A-Z]{16}".into(), "<secret>"),
            (
                r"(?:sk|rk)_live_[A-Za-z0-9]+|AIza[0-9A-Za-z_-]{20,}|glpat-[A-Za-z0-9_-]{8,}|npm_[A-Za-z0-9]{20,}"
                    .into(),
                "<secret>",
            ),
            // Hugging Face, Tailscale and xAI tokens, where a word starts
            (
                format!("{STARTS}(?:hf_[A-Za-z0-9]{{30,}}|tskey-[A-Za-z0-9-]{{10,}}|xai-[A-Za-z0-9]{{20,}})"),
                "${1}<secret>",
            ),
            // a JWT's three long parts are no word
            (r"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}".into(), "<secret>"),
            (r"(?i)\b(bearer\s+)[A-Za-z0-9._~+/=-]{8,}".into(), "${1}<secret>"),
            // a password inside a URL
            (r#"([a-zA-Z][a-zA-Z0-9+.-]*://[^/\s:@"']*:)[^/\s@"']+@"#.into(), "${1}<secret>@"),
            // a quoted name in JSON, also JSON written inside a string, or in a Python dict; the value a text or a list
            (
                format!(r#"(?i)(\\?["']{NAME}\\?["']\s*:\s*)(?:\\"(?:[^\\]|\\[^"])*\\"|{QUOTED}|\[[^\]]*\])"#),
                r#"${1}"<secret>""#,
            ),
            // `name: 'value'` as in an object or YAML: a quoted text with no space
            (
                format!(r#"(?i)({NAME}:[ \t]*)(?:\\"[^"\s\\]{{6,}}\\"|"[^"\s\\]{{6,}}"|'[^'\s\\]{{6,}}')"#),
                r#"${1}"<secret>""#,
            ),
            // `name: value` as in YAML or a header, only where the value ends the line or the quote: `key: String,` is code
            (format!(r#"(?im)({NAME}:[ \t]+)[^\s"',;(){{}}<>\[\]]{{6,}}([ \t\r]*(?:$|["']))"#), "${1}<secret>${2}"),
            // `NAME=value`, or `NAME = "value"`: unquoted after spaces is code, not a value
            (format!(r#"(?i)({NAME})(?:(=)(?:{QUOTED}|[^\s"']+)|(\s*=\s*)(?:{QUOTED}))"#), "${1}${2}${3}<secret>"),
        ]
        .into_iter()
        .map(|(rx, with): (String, &str)| (Regex::new(&rx).unwrap(), with))
        .collect()
    });
    SECRETS.iter().fold(text.to_string(), |text, (rx, with)| match rx.replace_all(&text, *with) {
        Cow::Borrowed(_) => text,
        Cow::Owned(replaced) => replaced,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rows(values: &[Value]) -> Vec<Map<String, Value>> {
        values.iter().map(|v| v.as_object().unwrap().clone()).collect()
    }
    fn all(values: &[Value]) -> String {
        window(&rows(values), values.len() - 1)
    }
    const AT: &str = "2026-11-25T10:00:00Z";
    fn user(content: Value) -> Value {
        json!({"type": "user", "timestamp": AT, "message": {"content": content}})
    }
    fn assistant(block: Value) -> Value {
        json!({"type": "assistant", "timestamp": AT, "message": {"content": [block]}})
    }
    fn say(text: &str) -> Value {
        assistant(json!({"type": "text", "text": text}))
    }
    fn call(id: &str, name: &str, input: Value) -> Value {
        assistant(json!({"type": "tool_use", "id": id, "name": name, "input": input}))
    }
    fn result(id: &str, error: bool, out: Value) -> Value {
        user(json!([{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": out}]))
    }
    fn api_error(error: &str, text: &str, quota: Value) -> Value {
        json!({"type": "assistant", "timestamp": AT, "isApiErrorMessage": true, "error": error, "quotaLimits": quota,
               "message": {"content": [{"type": "text", "text": text}], "stop_reason": "stop_sequence"}})
    }
    fn codex(payload: Value) -> Value {
        let kind = match payload["type"].as_str() {
            Some("token_count" | "task_started" | "task_complete" | "error") => "event_msg",
            _ => "response_item",
        };
        json!({"type": kind, "timestamp": AT, "payload": payload})
    }
    fn codex_says(role: &str, text: &str) -> Value {
        codex(json!({"type": "message", "role": role, "content": [{"type": "input_text", "text": text}]}))
    }
    /// 2026-11-25T10:00:00Z as seconds since 1970.
    fn at_secs() -> i64 {
        AT.parse::<Timestamp>().unwrap().as_second()
    }

    #[test]
    fn claude_lines_one_per_step() {
        let text = all(&[
            user(json!("fix the parser")),
            user(json!(r#"<asm from="builder">done"#)),
            say("I will look\n\nat it"),
            call("t1", "Bash", json!({"command": "cargo test", "description": "run"})),
            result("t1", true, json!("first\nsecond\n\nthird line\nlast line\n\n")),
            call("t2", "Read", json!({"file_path": "/Users/me/src/a.rs"})),
            result("t2", false, json!([{"type": "text", "text": "fine"}])),
            json!({"type": "system", "subtype": "compact_boundary", "timestamp": AT}),
            call("t3", "AskUserQuestion", json!({"questions": [{"question": "Which one?", "options": []}]})),
        ]);
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            vec![
                "person: fix the parser",
                r#"team: <asm from="builder">done"#,
                "agent: I will look at it",
                "call Bash: cargo test",
                "result Bash error: third line last line",
                "call Read: /",
                "result Read ok: fine",
                "compact",
                "pending call AskUserQuestion: Which one?",
            ]
        );
    }

    #[test]
    fn claude_marker_is_at_a_tool_only_after_a_refused_call_with_nothing_said_after_it() {
        const MARKER: &str = "[Request interrupted by user for tool use]";
        let aborted = |before: &[Value]| {
            let mut v = vec![user(json!("fix it")), call("c1", "Bash", json!({"command": "rm x"}))];
            v.extend_from_slice(before);
            v.push(user(json!(MARKER)));
            steps(&rows(&v)).last().map(|s| s.what.clone())
        };
        let declined =
            result("c1", true, json!("The user doesn't want to proceed with this tool use. The tool use was rejected"));
        assert_eq!(aborted(std::slice::from_ref(&declined)), Some(What::Aborted { at_tool: true }));
        // Esc on a running call: its result carries the interruption message, or there is none
        assert_eq!(aborted(&[result("c1", true, json!(MARKER))]), Some(What::Aborted { at_tool: false }));
        assert_eq!(aborted(&[]), Some(What::Aborted { at_tool: false }));
        assert_eq!(aborted(&[declined.clone(), say("I will not")]), Some(What::Aborted { at_tool: false }));
        assert_eq!(aborted(&[declined, user(json!("try again"))]), Some(What::Aborted { at_tool: false }));
    }

    #[test]
    fn codex_turn_aborted_is_at_a_tool_only_with_nothing_said_after_the_refused_call() {
        let aborted = |after: &[Value]| {
            let mut v = vec![
                codex(json!({"type": "task_started"})),
                codex(json!({"type": "function_call", "name": "exec_command", "call_id": "c1",
                             "arguments": "{\"cmd\": \"rm x\"}"})),
                codex(json!({"type": "function_call_output", "call_id": "c1", "output": "rejected by user"})),
            ];
            v.extend_from_slice(after);
            v.push(codex(json!({"type": "turn_aborted"})));
            steps(&rows(&v)).last().map(|s| s.what.clone())
        };
        assert_eq!(aborted(&[]), Some(What::Aborted { at_tool: true }));
        assert_eq!(aborted(&[codex_says("assistant", "I will not")]), Some(What::Aborted { at_tool: false }));
    }

    #[test]
    fn a_call_is_pending_until_its_result_is_inside_the_window() {
        let r = rows(&[call("t1", "Bash", json!({"command": "ls"})), result("t1", false, json!("out"))]);
        assert_eq!(window(&r, 0), "pending call Bash: ls");
        assert_eq!(window(&r, 1), "call Bash: ls\nresult Bash ok: out");
    }

    #[test]
    fn a_tool_with_no_main_input_shows_its_input_with_sorted_keys() {
        let text = all(&[call("t1", "Ask", json!({"b": "two", "a": "one"}))]);
        assert_eq!(text, r#"pending call Ask: {"a":"one","b":"two"}"#);
    }

    #[test]
    fn long_texts_are_cut_by_kind() {
        let long = "x".repeat(500);
        let text = all(&[
            user(json!(long.clone())),
            say(&long),
            call("t1", "Bash", json!({"command": long.clone()})),
            result("t1", false, json!(long.clone())),
        ]);
        let x = |n: usize| "x".repeat(n);
        assert_eq!(
            text,
            format!("person: {}\nagent: {}\ncall Bash: {}\nresult Bash ok: {}", x(300), x(300), x(200), x(200))
        );
    }

    #[test]
    fn numbers_and_paths_are_blanked() {
        assert_eq!(all(&[say("see line 42 of src/main.rs now")]), "agent: see line n of / now");
    }

    #[test]
    fn api_error_and_limit_lines() {
        let quota = json!({"status": "rejected", "rateLimitType": "five_hour", "resetsAt": at_secs() + 3600});
        let text = all(&[
            api_error("rate_limit", "You have hit your limit", quota),
            json!({"type": "system", "subtype": "api_error", "timestamp": AT, "error": {"formatted": "no connection"}}),
            json!({"timestamp": AT, "type": "system",
                   "rate_limit_info": {"status": "rejected", "rateLimitType": "weekly", "resetsAt": at_secs() + 90}}),
            json!({"timestamp": AT, "type": "system",
                   "rate_limit_info": {"status": "allowed", "rateLimitType": "weekly", "resetsAt": at_secs() + 90}}),
        ]);
        assert_eq!(
            text,
            "api error: You have hit your limit\nlimit: five_hour, resets in 60 min\napi error: no connection\n\
             limit: weekly, resets in 2 min"
        );
    }

    #[test]
    fn codex_lines_one_per_step() {
        let count = |used: f64| {
            codex(json!({"type": "token_count",
                         "rate_limits": {"primary": {"used_percent": used, "resets_at": at_secs() + 600}}}))
        };
        let text = all(&[
            json!({"type": "session_meta", "timestamp": AT, "payload": {"cwd": "/w"}}),
            codex_says("developer", "rules"),
            codex_says("user", "<environment_context>x"),
            codex(json!({"type": "task_started"})),
            codex_says("user", "run the tests"),
            codex_says("assistant", "running"),
            codex(json!({"type": "function_call", "name": "exec_command", "call_id": "c1",
                         "arguments": "{\"cmd\": \"cargo test\"}"})),
            codex(json!({"type": "function_call_output", "call_id": "c1",
                         "output": "boom\nProcess exited with code 1"})),
            codex(json!({"type": "custom_tool_call", "name": "exec", "call_id": "c2", "input": "ls\n  -la"})),
            codex(json!({"type": "custom_tool_call_output", "call_id": "c2",
                         "output": [{"type": "input_text", "text": "done"}]})),
            count(40.0),
            count(100.0),
            codex(json!({"type": "agent_message", "content": [{"type": "input_text", "text": "carry on"}]})),
            codex(json!({"type": "error", "message": "stream broke"})),
            json!({"type": "compacted", "timestamp": AT, "payload": {}}),
            codex(json!({"type": "function_call", "name": "request_user_input", "call_id": "c3",
                         "arguments": "{\"questions\": [{\"question\": \"Proceed?\"}]}"})),
        ]);
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            vec![
                "person: run the tests",
                "agent: running",
                "call exec_command: cargo test",
                "result exec_command error: boom Process exited with code n",
                "call exec: ls -la",
                "result exec ok: done",
                "limit: primary, resets in 10 min",
                "team: carry on",
                "api error: stream broke",
                "compact",
                "pending call request_user_input: Proceed?",
            ]
        );
    }

    #[test]
    fn a_full_codex_window_with_credits_left_shows_no_limit() {
        let count = |credits: Value| {
            codex(json!({"type": "token_count", "rate_limits": {
                "primary": {"used_percent": 100.0, "resets_at": at_secs() + 600}, "credits": credits}}))
        };
        assert_eq!(all(&[count(json!({"has_credits": true}))]), "");
        assert_eq!(all(&[count(json!({"has_credits": false}))]), "limit: primary, resets in 10 min");
    }

    #[test]
    fn a_turns_end_has_a_line_once_per_message() {
        // without it, a finished turn ends on the agent's last message, as a turn in progress does
        let mut end = say("done");
        end["message"]["stop_reason"] = json!("end_turn");
        end["message"]["id"] = json!("m1");
        assert_eq!(all(&[user(json!("go")), end.clone(), end]), "person: go\nagent: done\nagent: done\nturn ends");
        let codex_end = [
            codex(json!({"type": "task_started"})),
            codex_says("assistant", "done"),
            codex(json!({"type": "task_complete"})),
        ];
        assert_eq!(all(&codex_end), "agent: done\nturn ends");
    }

    #[test]
    fn a_subagents_prompts_come_from_the_team() {
        let mut first = user(json!("do the part"));
        first["isSidechain"] = json!(true);
        assert_eq!(all(&[first]), "team: do the part");
        let meta = json!({"type": "session_meta", "timestamp": AT,
                          "payload": {"source": {"subagent": {"other": "memory"}}}});
        assert_eq!(all(&[meta, codex_says("user", "do the part")]), "team: do the part");
    }

    #[test]
    fn meta_summary_and_repeated_rows_add_no_line() {
        let mut meta = user(json!("caveat"));
        meta["isMeta"] = json!(true);
        let mut summary = user(json!("This session is being continued"));
        summary["isCompactSummary"] = json!(true);
        let mut once = say("hello");
        once["uuid"] = json!("u1");
        assert_eq!(all(&[meta, summary, once.clone(), once]), "agent: hello");
    }

    #[test]
    fn the_cut_keeps_the_newest_whole_lines_within_8000_bytes() {
        let many: Vec<Value> = (0..100).map(|i| say(&format!("{} é{}", "word ".repeat(40), "!".repeat(i)))).collect();
        let r = rows(&many);
        let text = window(&r, 99);
        assert!(text.len() <= WINDOW_BYTES, "{}", text.len());
        assert!(text.ends_with(&"!".repeat(99)));
        assert!(text.lines().all(|l| l.starts_with("agent: word")));
        // one more line would not have fitted
        let kept = text.lines().count();
        assert!(text.len() + window(&r[99 - kept..100 - kept], 0).len() + 1 > WINDOW_BYTES);
    }

    #[test]
    fn the_same_rows_give_the_same_text_and_later_rows_change_nothing() {
        let r = rows(&[
            user(json!("go")),
            call("t1", "Bash", json!({"command": "ls"})),
            say("meanwhile"),
            result("t1", false, json!("out")),
            say("done"),
        ]);
        for upto in 0..r.len() {
            assert_eq!(window(&r, upto), window(&r, upto));
            assert_eq!(window(&r, upto), window(&r[..=upto], upto));
            assert_eq!(window(&r, upto), text(&steps(&r), upto));
        }
    }

    #[test]
    fn every_secret_form_is_replaced() {
        let aws = concat!("AKIA", "IOSFODNN7EXAMPLE");
        for (secret, input) in [
            ("abcdef", "key sk-ant-api03-abcdefabcdef here".to_string()),
            ("abcdef", "key sk-abcdefabcdef here".to_string()),
            ("abcdef", r"printed\nsk-abcdefabcdef".to_string()),
            ("abcdef", "ghp_abcdefabcdef".to_string()),
            ("abcdef", "gho_abcdefabcdef".to_string()),
            ("abcdef", "github_pat_11abcdef_abcdef".to_string()),
            ("abcdef", "xoxb-1111-abcdef".to_string()),
            ("abcdef", "xoxp-1111-abcdef".to_string()),
            ("IOSFODNN", format!("id {aws}.")),
            ("abcdef", "Authorization: Bearer abcdef.abcdef-abcdef".to_string()),
            ("abcdef", "-----BEGIN RSA PRIVATE KEY-----\nabcdef\nabcdef\n-----END RSA PRIVATE KEY-----".to_string()),
            ("abcdef", "-----BEGIN PRIVATE KEY-----\nabcdef cut off".to_string()),
            ("abcdef", "API_KEY=abcdef make".to_string()),
            ("abcdef", "export db_password='abc abcdef'".to_string()),
            ("abcdef", "PGPASSWD=abcdef psql".to_string()),
            ("abcdef", r#"client_secret = "abcdef""#.to_string()),
            ("abcdef", r#"{"access_token": "abcdef\"abcdef", "n": 1}"#.to_string()),
            ("abcdef", r#"curl -d "{\"password\": \"abcdef\", \"n\": 1}""#.to_string()),
            ("abcdef", "{'api_key': 'abcdef'}".to_string()),
            ("abcdef", r#"{"tokens": ["abcdef", "abcdef"]}"#.to_string()),
            ("abcdef", "db:\n  password: abcdef99\n  port: 5".to_string()),
            ("abcdef", r#"curl -H "X-Api-Key: abcdef99" host"#.to_string()),
            ("abcdef", "const c = { authToken: 'abcdefabcdef' };".to_string()),
            ("abcdef", r#"password: "abcdef99" # db"#.to_string()),
            ("abcdef", "postgres://admin:abcdef@db.local/app".to_string()),
            ("abcdef", concat!("sk_", "live_abcdefabcdef").to_string()),
            ("abcdef", concat!("AI", "zaabcdefabcdefabcdefabcdef").to_string()),
            ("abcdef", concat!("gl", "pat-abcdefabcdef").to_string()),
            ("abcdef", concat!("np", "m_abcdefabcdefabcdefabcdef").to_string()),
        ] {
            let out = scrub_secrets(&input);
            assert!(out.contains("<secret>"), "{input} -> {out}");
            assert!(!out.contains(secret), "{input} -> {out}");
        }
        for plain in [
            "a task-list and risk-free work",
            "the key is in the drawer",
            r#"{"tokens": 5}"#,
            "token count",
            "    token: String,",
            "the primary key: the user id",
            "open http://localhost:3000/a@b",
            "npm_config_registry",
        ] {
            assert_eq!(scrub_secrets(plain), plain);
        }
    }

    #[test]
    fn each_new_token_form_is_replaced() {
        let jwt = concat!("ey", "Jabcdefghij.abcdefghij.abcdefghij");
        for input in [
            format!("{}{}", "hf", "_abcdefghijabcdefghijabcdefghijab"),
            jwt.to_string(),
            format!("{}{}", "ts", "key-auth-abcdefghij"),
            format!("{}{}", "xa", "i-abcdefghijabcdefghijab"),
        ] {
            for text in [format!("export X={input} ok"), format!("a\\n{input}"), input.clone()] {
                let out = scrub_secrets(&text);
                assert!(out.contains("<secret>") && !out.contains("abcdefghij"), "{text} -> {out}");
            }
        }
    }

    #[test]
    fn a_token_after_encoded_text_is_replaced() {
        let hf = format!("{}{}", "hf", "_abcdefghijabcdefghijabcdefghijab");
        let jwt = concat!("ey", "Jabcdefghij.abcdefghij.abcdefghij");
        let ts = format!("{}{}", "ts", "key-auth-abcdefghij");
        let xai = format!("{}{}", "xa", "i-abcdefghijabcdefghijab");
        let sk = format!("{}{}", "sk", "-proj-abcdefghij");
        for text in [
            format!("key%3D{sk}"),
            format!("key%253D{sk}"),
            format!("token%253D{hf}"),
            format!("q\\u003d{sk}"),
            format!("token%3D{hf}"),
            format!("a%20{ts}"),
            format!("q\\u003d{xai}"),
            format!("x{jwt}"),
            format!("x%3D{jwt}"),
        ] {
            let out = scrub_secrets(&text);
            assert!(out.contains("<secret>") && !out.contains("abcdefghij"), "{text} -> {out}");
        }
    }

    #[test]
    fn look_alikes_are_kept() {
        for plain in [
            "shf_sizes",
            "eyJ",
            "taskey-1",
            "xai-short",
            "hf_short",
            "mythf_abcdefghijabcdefghijabcdefghijab",
            "task-list-abcdefghij",
        ] {
            assert_eq!(scrub_secrets(plain), plain);
        }
    }

    #[test]
    fn secrets_never_reach_a_window() {
        let key = "-----BEGIN PRIVATE KEY-----\nzzzzqqqq\nwwwwqqqq\n-----END PRIVATE KEY-----";
        let text = all(&[
            user(json!("use sk-abcdefabcdefqqqq")),
            call("t1", "Bash", json!({"command": "cat k"})),
            result("t1", false, json!(key)), // its last two lines are inside the block
            call("t2", "mcp__x__send", json!({"body": "a\nsk-qqqqabcdefab", "api_token": "qqqqabcdef"})),
            say(&format!("{} sk-abcdefabcdefqqqq", "x".repeat(285))), // the cut falls inside the secret
        ]);
        assert!(!text.contains("qqqq") && !text.contains("sk-"), "{text}");
        assert!(text.contains("<secret>"));
    }
}
