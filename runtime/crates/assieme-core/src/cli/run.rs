// Changed by Assieme: renamed and adapted from herdr-core v0.1.21; see NOTICE.
//! `asm run …`: what a run that waited prints.

use super::*;

/// A run that waited: its output as text (like read), a last line when there
/// is more to say, and the program's exit code as asm's (124: still running).
pub(super) fn ran(r: &Value) -> Result<Option<Out>, RpcError> {
    use std::io::Write;
    let t = r["address"].as_str().unwrap_or("?");
    // An older asm (on another machine) ignores the wait: it only started it.
    if r.get("wait").is_none() {
        let fix = t.split_once('/').map(|(m, _)| format!(": asm machine update {m}")).unwrap_or_default();
        println!("[asm] started as {t}, not waited on: that asm is older{fix}");
        std::process::exit(0);
    }
    let w = &r["wait"];
    let status = w["status"].as_str().unwrap_or("no status");
    let (note, code) = match w["reason"].as_str() {
        Some("timeout") => (Some(format!("still running as {t}: asm wait {t}, asm read {t}")), 124),
        Some("exit") => match (w["exit_code"].as_i64(), w["signal"].as_i64()) {
            (Some(0), _) => (None, 0),
            (Some(c), _) => (Some(format!("{t} exited (exit {c})")), c as i32),
            (_, Some(sig)) => (Some(format!("{t} ended by signal {sig}")), 128 + sig as i32),
            _ => (Some(format!("{t} ended")), 1),
        },
        _ if status == "blocked" => {
            (Some(format!("{t} is blocked: read it, then answer with asm send or asm keys")), 0)
        }
        _ => (Some(format!("{t} is {status}: asm send {t} <text>")), 0),
    };
    let mut text = r["output"].as_str().unwrap_or_default().trim_end().to_string();
    if let Some(note) = note {
        text.push_str(&format!("\n[asm] {note}"));
    }
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{}", text.trim_start_matches('\n')).and_then(|_| out.flush());
    std::process::exit(code);
}
