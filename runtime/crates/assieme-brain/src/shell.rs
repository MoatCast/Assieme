//! Reading shell commands: POSIX word splitting, the commands in a Codex `exec` script, heredocs, `&&` chains, and
//! the real program behind wrappers such as `uv run` or `timeout 60`.
use crate::prelude::*;
use crate::util::base_name;
use regex::Regex;

const WRAPPERS: &str = "env time nice command exec sudo caffeinate npx bunx pnpx";
const RUNNERS: &str = "uv poetry pipenv hatch pdm";
const VALUE_FLAGS: &str =
    "--with --python -p --project --directory --package --extra --group --env-file --from -n -k -s -g";

/// A word of a space-separated list.
pub(crate) fn one_of(list: &str, w: &str) -> bool {
    list.split_whitespace().any(|x| x == w)
}

pub(crate) fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| re(r"^\w+="));

// --- shell words ------------------------------------------------------------------------------------------------------

/// Shell words as POSIX quoting reads them, split at whitespace: a `#` starts a comment even mid-word, and inside
/// double quotes a backslash escapes only `"` and `\`.
pub(crate) struct Shlex<'a> {
    pub whitespace: &'a str,
    pub commenters: &'a str,
    pub punctuation: &'a str,
}

impl Shlex<'_> {
    /// The words, or None for an open quote or a backslash at the end.
    pub fn tokens(&self, text: &str) -> Option<Vec<String>> {
        let (out, bad) = self.read(text);
        (!bad).then_some(out)
    }

    /// The words read so far, and whether it stopped on an error (an open quote or a lone backslash).
    pub fn read(&self, text: &str) -> (Vec<String>, bool) {
        let chars: Vec<char> = text.chars().collect();
        let (mut pos, mut pushback, mut out) = (0usize, Vec::<char>::new(), vec![]);
        let mut state = Some(' ');
        loop {
            let mut token = String::new();
            let (mut quoted, mut escaped_state) = (false, ' ');
            loop {
                let next: Option<char> = if !self.punctuation.is_empty() && !pushback.is_empty() {
                    pushback.pop()
                } else {
                    let c = chars.get(pos).copied();
                    pos += c.is_some() as usize;
                    c
                };
                let is = |set: &str| next.is_some_and(|c| set.contains(c));
                let skip_line = |pos: &mut usize| {
                    while *pos < chars.len() {
                        *pos += 1;
                        if chars[*pos - 1] == '\n' {
                            break;
                        }
                    }
                };
                match state {
                    None => {
                        token.clear();
                        break;
                    }
                    Some(' ') => match next {
                        None => {
                            state = None;
                            break;
                        }
                        Some(_) if is(self.whitespace) => {
                            if !token.is_empty() || quoted {
                                break;
                            }
                        }
                        Some(_) if is(self.commenters) => skip_line(&mut pos),
                        Some('\\') => {
                            escaped_state = 'a';
                            state = Some('\\');
                        }
                        Some(c) if self.punctuation.contains(c) => {
                            token.push(c);
                            state = Some('c');
                        }
                        Some(c @ ('\'' | '"')) => state = Some(c),
                        Some(c) => {
                            token.push(c);
                            state = Some('a');
                        }
                    },
                    Some(q @ ('\'' | '"')) => {
                        quoted = true;
                        match next {
                            None => return (out, true),
                            Some(c) if c == q => state = Some('a'),
                            Some('\\') if q == '"' => {
                                escaped_state = q;
                                state = Some('\\');
                            }
                            Some(c) => token.push(c),
                        }
                    }
                    Some('\\') => {
                        let Some(c) = next else { return (out, true) };
                        if (escaped_state == '\'' || escaped_state == '"') && c != '\\' && c != escaped_state {
                            token.push('\\');
                        }
                        token.push(c);
                        state = Some(escaped_state);
                    }
                    Some(st) => {
                        // 'a' (a word) or 'c' (punctuation)
                        match next {
                            None => {
                                state = None;
                                break;
                            }
                            Some(_) if is(self.whitespace) => {
                                state = Some(' ');
                                if !token.is_empty() || quoted {
                                    break;
                                }
                            }
                            Some(_) if is(self.commenters) => {
                                skip_line(&mut pos);
                                state = Some(' ');
                                if !token.is_empty() || quoted {
                                    break;
                                }
                            }
                            Some(c) if st == 'c' => {
                                if self.punctuation.contains(c) {
                                    token.push(c);
                                } else {
                                    if !self.whitespace.contains(c) {
                                        pushback.push(c);
                                    }
                                    state = Some(' ');
                                    break;
                                }
                            }
                            Some(c @ ('\'' | '"')) => state = Some(c),
                            Some('\\') => {
                                escaped_state = 'a';
                                state = Some('\\');
                            }
                            Some(c) if !self.punctuation.contains(c) => token.push(c),
                            Some(c) => {
                                pushback.push(c);
                                state = Some(' ');
                                if !token.is_empty() || quoted {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if token.is_empty() && !quoted {
                return (out, false); // end of input
            }
            out.push(token);
        }
    }
}

/// The shell words of a command line, with `#` comments; None for an open quote.
pub(crate) fn shlex_split(s: &str) -> Option<Vec<String>> {
    Shlex { whitespace: " \t\r\n", commenters: "", punctuation: "" }.tokens(s)
}

// --- reading commands -----------------------------------------------------------------------------------------------

/// A shell command, or a Codex `exec` script -> the shell commands in it. A command held in a variable can't be read.
pub fn commands_of(raw: Option<&str>) -> Vec<String> {
    let raw = raw.unwrap_or("");
    if !raw.contains("tools.") {
        return if raw.is_empty() { vec![] } else { vec![raw.into()] };
    }
    script_commands(raw).into_iter().map(|body| unescape(&body)).collect()
}

/// The tools a Codex `exec` script calls.
pub fn tools_of(script: &str) -> Vec<&str> {
    static TOOL: LazyLock<Regex> = LazyLock::new(|| re(r"\btools\.(\w+)"));
    TOOL.captures_iter(script).map(|m| m.get(1).unwrap().as_str()).collect()
}

/// Whether a Codex `exec` script only looks at a command that already runs: `write_stdin` with no text to send.
pub fn only_looks(script: &str) -> bool {
    static NO_TEXT: LazyLock<Regex> = LazyLock::new(|| re(r#"\bchars\b["']?\s*:\s*(?:""|''|``)"#));
    let tools = tools_of(script);
    !tools.is_empty() && tools.iter().all(|t| *t == "write_stdin") && !NO_TEXT.replace_all(script, "").contains("chars")
}

/// Bodies of `cmd: "..."` (or `'...'`, or backquotes) in a script.
fn script_commands(raw: &str) -> Vec<String> {
    let c: Vec<char> = raw.chars().collect();
    let word = |i: usize| c.get(i).is_some_and(|&ch| ch.is_alphanumeric() || ch == '_');
    let (mut out, mut i) = (vec![], 0);
    'scan: while i < c.len() {
        let at = i;
        i += 1;
        if !(c[at..].starts_with(&['c', 'm', 'd']) && (at == 0 || !word(at - 1)) && !word(at + 3)) {
            continue;
        }
        let mut j = at + 3;
        while j < c.len() && c[j].is_whitespace() {
            j += 1;
        }
        if c.get(j) != Some(&':') {
            continue;
        }
        j += 1;
        while j < c.len() && c[j].is_whitespace() {
            j += 1;
        }
        let Some(&q) = c.get(j).filter(|q| matches!(q, '"' | '\'' | '`')) else { continue };
        let (start, mut k) = (j + 1, j + 1);
        loop {
            match c.get(k) {
                None => continue 'scan,
                Some('\\') if k + 1 < c.len() => k += 2,
                Some('\\') => continue 'scan,
                Some(&ch) if ch == q => break,
                Some(_) => k += 1,
            }
        }
        out.push(c[start..k].iter().collect());
        i = k + 1;
    }
    out
}

/// `re.sub(r'\\(.)', ...)`: `\n` and `\t` become their characters, any other escaped character itself.
fn unescape(body: &str) -> String {
    let mut out = String::new();
    let mut it = body.chars().peekable();
    while let Some(ch) = it.next() {
        match (ch, it.peek()) {
            ('\\', Some(&n)) if n != '\n' => {
                it.next();
                out.push(match n {
                    'n' => '\n',
                    't' => '\t',
                    n => n,
                });
            }
            _ => out.push(ch),
        }
    }
    out
}

/// A heredoc's body is dropped, the rest of its first line kept.
fn drop_heredocs(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let (mut out, mut i) = (String::new(), 0);
    while i < c.len() {
        match heredoc_at(&c, i, word) {
            Some((rest, end)) => {
                out.extend(&c[rest.0..rest.1]);
                i = end;
            }
            None => {
                out.push(c[i]);
                i += 1;
            }
        }
    }
    out
}

/// A heredoc starting at `i` -> (the rest of its first line, where the match ends).
fn heredoc_at(c: &[char], i: usize, word: impl Fn(char) -> bool) -> Option<((usize, usize), usize)> {
    if !c[i..].starts_with(&['<', '<']) {
        return None;
    }
    let mut j = i + 2;
    if c.get(j) == Some(&'-') {
        j += 1;
    }
    while j < c.len() && c[j].is_whitespace() {
        j += 1;
    }
    if matches!(c.get(j), Some('\'' | '"')) {
        j += 1;
    }
    let w0 = j;
    while j < c.len() && word(c[j]) {
        j += 1;
    }
    for w1 in (w0 + 1..=j).rev() {
        let mut k = w1;
        if w1 == j && matches!(c.get(k), Some('\'' | '"')) {
            k += 1;
        }
        let rest = k;
        while k < c.len() && c[k] != '\n' {
            k += 1;
        }
        if k >= c.len() {
            continue;
        }
        let line_end = (rest, k);
        let name = &c[w0..w1];
        // `\n.*?^\s*NAME\s*$`: the first line start after it where the name stands alone
        let mut p = k + 1;
        while p <= c.len() {
            if p == k + 1 || c[p - 1] == '\n' {
                let mut q = p;
                while q < c.len() && c[q].is_whitespace() {
                    q += 1;
                }
                if c[q..].starts_with(name) {
                    let after = q + name.len();
                    let mut r = after;
                    let mut last_newline = None;
                    while r < c.len() && c[r].is_whitespace() {
                        if c[r] == '\n' {
                            last_newline = Some(r);
                        }
                        r += 1;
                    }
                    if r == c.len() {
                        return Some((line_end, r));
                    }
                    if let Some(n) = last_newline {
                        return Some((line_end, n));
                    }
                }
            }
            p += 1;
        }
    }
    None
}

/// `'a && b | c'` -> `[['a'], ['b'], ['c']]`, respecting quotes and dropping heredoc bodies. None if it can't be read.
pub(crate) fn segments(command: &str) -> Option<Vec<Vec<String>>> {
    static DUP: LazyLock<Regex> = LazyLock::new(|| re(r"\d*>&\d+"));
    let text = DUP.replace_all(&drop_heredocs(command), "").into_owned();
    let tokens = Shlex { whitespace: " \t\r", commenters: "#", punctuation: ";&|()\n" }.tokens(&text)?;
    let (mut out, mut now) = (vec![], vec![]);
    for tok in tokens {
        if !tok.is_empty() && tok.chars().all(|c| ";&|()\n".contains(c)) {
            out.push(std::mem::take(&mut now));
        } else {
            now.push(tok);
        }
    }
    out.push(now);
    Some(out.into_iter().filter(|s| !s.is_empty()).collect())
}

/// Programs joined only by `&&`, outside quotes: the command exits 0 only if each of them did.
pub(crate) fn and_chain(command: &str) -> bool {
    let shlex = Shlex { whitespace: " \t\r", commenters: "#", punctuation: ";&|()\n" };
    let Some(tokens) = shlex.tokens(&drop_heredocs(command)) else { return false };
    let sep = |t: &String| !t.is_empty() && t.chars().all(|c| ";&|()\n".contains(c));
    tokens.iter().any(|t| !sep(t)) && tokens.iter().filter(|t| sep(t)).all(|t| t == "&&")
}

/// Drop what only starts the real program: variables, `uv run`, `npx`, `python -m`, `timeout 60`.
pub(crate) fn core(words: &[String]) -> &[String] {
    past(words, false)
}

/// `core`, also past `uvx`, for Review alone: `core` feeds the stuck-agent reader, trained without it, and the rules on
/// what an agent may run, where `uvx` itself can be the refused program.
pub(crate) fn past_uvx(words: &[String]) -> &[String] {
    past(words, true)
}

fn past(words: &[String], uvx: bool) -> &[String] {
    static DURATION: LazyLock<Regex> = LazyLock::new(|| re(r"^[\d.]+[smhd]?$"));
    static PYTHON: LazyLock<Regex> = LazyLock::new(|| re(r"^python[\d.]*$"));
    let mut w = words;
    while let Some(first) = w.first() {
        let base = base_name(first);
        let second = w.get(1).map(String::as_str);
        if ASSIGNMENT.is_match(first) {
            w = &w[1..];
        } else if base == "timeout" {
            w = &w[1..];
            while w.first().is_some_and(|x| x.starts_with('-') || DURATION.is_match(x)) {
                w = &w[1..];
            }
        } else if one_of(WRAPPERS, base)
            || (uvx && base == "uvx")
            || (one_of(RUNNERS, base) && second == Some("run"))
            || (base == "pnpm" && second == Some("exec"))
        {
            w = if one_of(RUNNERS, base) || base == "pnpm" { &w[2.min(w.len())..] } else { &w[1..] };
            while let Some(flag) = w.first().filter(|x| x.starts_with('-')) {
                let n = if one_of(VALUE_FLAGS, flag) && !flag.contains('=') { 2 } else { 1 };
                w = &w[n.min(w.len())..];
            }
        } else if PYTHON.is_match(base) && second == Some("-m") {
            w = &w[2..];
        } else {
            break;
        }
    }
    w
}

/// The program a command runs, for a cite's "Step N · HH:MM · pytest": the first segment's real program after
/// variables and wrappers, skipping `cd`. Falls back to the first word when the command can't be read.
pub(crate) fn program(command: &str) -> Option<String> {
    let Some(segs) = segments(command) else { return command.split_whitespace().next().map(Into::into) };
    segs.iter().map(|s| core(s)).find_map(|w| w.first().map(|p| base_name(p)).filter(|p| *p != "cd")).map(Into::into)
}
