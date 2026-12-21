//! Small readers the brain shares: JSON values from agents' logs, settings and team files, times, lines, file
//! patterns and programs on PATH. Checked by `tests/it/util.rs` on the recorded cases in `tests/data/util.json`.
use jiff::Timestamp;
use serde_json::Value;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Two lowercase hexadecimal digits per byte.
pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}

/// Whether a JSON value says something: not null, false, zero, an empty text, list or object.
pub fn is_set(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// An RFC 3339 / ISO 8601 time such as `2026-11-29T10:00:00Z` or `2026-11-29 10:00:00.5+01:00`; a time without an
/// offset, or a date alone, is read as UTC.
pub fn timestamp(s: &str) -> Option<Timestamp> {
    if let Ok(t) = s.parse::<Timestamp>() {
        return Some(t);
    }
    let local = s.parse::<jiff::civil::DateTime>().ok()?;
    jiff::tz::Offset::UTC.to_timestamp(local).ok()
}

/// One JSON value; surrounding whitespace is allowed.
pub fn parse_json(s: &str) -> Result<Value, String> {
    serde_json::from_str(s).map_err(|e| e.to_string())
}

/// One JSON value from bytes, which must be UTF-8.
pub fn parse_json_bytes(line: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(line).map_err(|e| e.to_string())
}

/// The lines of a text: each ends at `\n`, `\r\n` or a lone `\r`, which logs written on any system use.
pub fn lines(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let (mut start, bytes) = (0, s.as_bytes());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
            out.push(&s[start..i]);
            if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// The paths matching a pattern (`*`, `?` and `[...]` within one name), sorted. A wildcard never matches a name
/// starting with a dot.
pub fn glob(pattern: &Path) -> Vec<PathBuf> {
    let Some(text) = pattern.to_str() else { return vec![] };
    let options = glob::MatchOptions {
        case_sensitive: true,
        require_literal_separator: true,
        require_literal_leading_dot: false,
    };
    let Ok(paths) = glob::glob_with(text, options) else { return vec![] };
    // Applied here, as the crate's own option also hides `.x` from `.*`, and lists `.` and `..` for it.
    let parts: Vec<&str> = text.split('/').collect();
    let real = |p: &PathBuf| {
        let got = p.to_str().unwrap_or_default();
        got.split('/')
            .zip(&parts)
            .all(|(g, want)| g == *want || !(g == "." || g == ".." || (g.starts_with('.') && !want.starts_with('.'))))
    };
    let mut out: Vec<PathBuf> = paths.flatten().filter(real).collect();
    out.sort();
    out
}

/// Whether `name` matches a shell pattern where `*` also crosses `/`; a pattern that isn't valid matches nothing.
pub fn matches(name: &str, pattern: &str) -> bool {
    glob::Pattern::new(pattern).is_ok_and(|p| p.matches(name))
}

/// Whether this process may run the file.
pub fn executable(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    unsafe { libc::access(c.as_ptr(), libc::X_OK) == 0 }
}

/// A program by name: a name with a slash is checked as it is; otherwise the first executable file of that name in
/// PATH (the system default when PATH is unset).
pub fn which(name: &str) -> Option<PathBuf> {
    let usable = |p: &Path| p.exists() && executable(p) && !p.is_dir();
    if name.contains('/') {
        return usable(Path::new(name)).then(|| PathBuf::from(name));
    }
    let default = if cfg!(target_os = "macos") { "/usr/bin:/bin:/usr/sbin:/sbin" } else { "/bin:/usr/bin" };
    let path = std::env::var("PATH").unwrap_or_else(|_| default.into());
    let mut seen = vec![];
    for dir in path.split(':').filter(|d| !d.is_empty()) {
        if seen.contains(&dir) {
            continue;
        }
        seen.push(dir);
        let candidate = Path::new(dir).join(name);
        if usable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// The words of a text, split at any run of whitespace.
pub fn words(s: &str) -> Vec<&str> {
    s.split_whitespace().collect()
}

/// A mutex's guard, also when another thread panicked holding it: the brain's state stays readable.
/// "a", "a and b", "a, b and c"; past `most` names, "a, b and 3 more".
pub fn and_list(names: &[String], most: usize) -> String {
    let (shown, more) = (&names[..names.len().min(most)], names.len().saturating_sub(most));
    match (shown, more) {
        ([], _) => String::new(),
        ([one], 0) => one.clone(),
        (all, 0) => format!("{} and {}", all[..all.len() - 1].join(", "), all[all.len() - 1]),
        (all, n) => format!("{} and {n} more", all.join(", ")),
    }
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The text at `k` of a JSON object; "" when it is missing or not text.
pub fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// The text after a path's last `/`; "" for a path ending in `/`.
pub fn base_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// A path's last part, ignoring slashes at its end.
pub fn last_name(p: &str) -> &str {
    p.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

/// A path's last part as `Path::file_name` reads it: slashes at its end are ignored, and `/` or a path ending in
/// `..` gives "".
pub fn file_name(p: &str) -> String {
    Path::new(p).file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The path without its last part and the slashes before it; `/` stays `/`.
pub fn dir_name(p: &str) -> String {
    let head = &p[..p.rfind('/').map_or(0, |i| i + 1)];
    if !head.is_empty() && head.chars().any(|c| c != '/') {
        head.trim_end_matches('/').to_string()
    } else {
        head.to_string()
    }
}
