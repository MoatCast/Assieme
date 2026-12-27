//! Prompts and questions an agent shows, recognised from its screen text.
//!
//! Claude Code's folder-trust prompt defaults to "No, exit", so it is never answered with a bare Enter.
//! Codex's hook review is never answered by Assieme: the user reviews hooks themselves.
use crate::prelude::*;
use crate::util::lines;
use regex::Regex;

const META: [&str; 3] = ["Type something.", "Type something else", "Chat about this"]; // Claude's own extras: Reply covers them
const LABEL_MAX: usize = 40;
const ALWAYS_LABEL: &str = "Always allow for this agent";

static ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([❯›>]\s*)?(\d+)\.\s+(\S.*?)\s*$").unwrap());
static ALWAYS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^Yes, (and )?(don.t ask again|allow all|always)").unwrap());
static AGENT_TEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[⏺•]\s?(.*)$").unwrap());
/// A reply that leaves a decision to the person without asking it as a question ("Open issues: … a decision for you").
static DECIDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(a decision for you|for you to decide|your (decision|call|go-ahead|approval)|you('ll| will)? need to decide|needs? (your|a) (decision|input|go-ahead|approval)|a decision (is )?needed)\b").unwrap()
});
/// The same words saying that no decision is needed: "Needs a decision: none", "I don't need your approval".
static NO_DECISION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(decision|input|go-ahead|approval)[*_]*\s*[:–—-][\s*_]*(none|no|nothing|n/a)\b|(not|n['’]t) need\b",
    )
    .unwrap()
});
/// What was said or written elsewhere, told again: "a note saying it needs a decision" doesn't ask for one.
static RETOLD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(saying|says|said)\b[^.!?;:]*?\bneeds? an? (decision|input|go-ahead|approval)\b").unwrap()
});
/// The team rule's own choice of words copied as a label, "done, blocked, or needs a decision: blocked": not a decision.
static REPORT_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bdone, blocked,? or needs a decision\b[*_]*\s*([:–—-]\s*)?").unwrap());
/// A paragraph that only labels the reply, "**Status:** needs a decision.": what to decide is in the one above.
static ONLY_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[*_]*(status|state|result)?[*_]*\s*:?[*_]*\s*(done|blocked)?[,;:.]?\s*(this |it )?needs? (a|your) decision[*_.]*$").unwrap()
});
/// Markdown's bold, and a mark that opens a list item or a heading: a card shows its text as plain words.
static BOLD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*\*(\S(?:.*?\S)?)\*\*").unwrap());
static OPENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([-*•]|#+)\s+").unwrap());
static BOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([❯›]|─{3,})").unwrap());

/// A paragraph as one line, without markdown's bold: trimming marks from its ends would leave half of "**Label:** …".
fn flat(p: &str) -> String {
    BOLD.replace_all(&p.split_whitespace().collect::<Vec<_>>().join(" "), "$1").into_owned()
}

fn strip(s: &str) -> &str {
    s.trim_matches(char::is_whitespace)
}

/// The keys that answer "yes" to a folder-trust prompt on screen, or None.
pub fn trust_keys(screen: &str) -> Option<Vec<&'static str>> {
    if screen.contains("Yes, I trust this folder") || screen.contains("Yes, I trust this repository") {
        Some(vec!["down", "enter"])
    } else if screen.contains("Trust and continue") {
        Some(vec!["enter"])
    } else {
        None
    }
}

/// ["enter"] (keep the default) on one of Claude Code's and Antigravity's first-run screens that only choose a look
/// or say what to be careful about, else None. Never the sign-in, which stays the person's. Compared without
/// spaces, since a screen read can lose them.
pub fn first_run_keys(screen: &str) -> Option<Vec<&'static str>> {
    let flat: String = screen.chars().filter(|c| !c.is_whitespace()).collect();
    let has = |s: &str| flat.contains(s);
    (has("Choosethetextstylethatlooksbestwithyourterminal")
        || has("Chooseyourcolorscheme:")
        || (has("Securitynotes:") && has("PressEntertocontinue")))
    .then(|| vec!["enter"])
}

/// Claude Code's sign-in, from choosing a login method to "Login successful", and Codex's first screen without one: the
/// person's, and anything typed into it is lost. Compared without spaces, as first_run_keys. Not the "Login successful" the conversation keeps afterwards.
/// shortcut: "Login successful. Press Enter to continue" is from Claude Code's source, not seen live; recheck when it is.
pub fn sign_in(screen: &str) -> bool {
    let flat: String = screen.chars().filter(|c| !c.is_whitespace()).collect();
    [
        "Selectloginmethod:",
        "Openingbrowsertosignin",
        "Pastecodehereifprompted",
        "Loginsuccessful.PressEntertocontinue",
        "SigninwithChatGPTtouseCodex",
    ]
    .iter()
    .any(|s| flat.contains(s))
}

pub fn hook_review(screen: &str) -> bool {
    screen.contains("Hooks need review")
}

/// Claude Code asks how to resume a large conversation: the person's choice, as it spends their limits. Only at the
/// bottom of the screen: one answered earlier is over.
/// shortcut: matched by the option's words in Claude Code 2.1.346, never seen live; recheck when it is.
pub fn resume_question(screen: &str) -> bool {
    tail(screen).iter().rev().take(8).any(|l| strip(l).ends_with("Resume full session as-is"))
}

/// Claude Code asks, before it starts, whether to use the MCP servers a project's `.mcp.json` names: the person's
/// choice, as such a server runs programs. Its options carry no numbers. Seen live in 2.1.358 for one server; for
/// several the words are from its source.
pub fn server_question(screen: &str) -> bool {
    let asks = |l: &&str| {
        let l = strip(l);
        l.starts_with("New MCP server found in this project:") || l.ends_with("new MCP servers found in this project")
    };
    !input_box_below(screen) && tail(screen).iter().any(asks)
}

/// The question of [`server_question`], as Claude Code 2.1.358 shows it.
#[cfg(test)]
pub(crate) const SERVERS: &str = " New MCP server found in this project: sample\n\n MCP servers may execute code or access \
     system resources.\n\n ❯ Use this MCP server\n   Use this and all future MCP servers in this project\n   Continue \
     without using this MCP server\n\n Enter to confirm · Esc to cancel";

/// The last 40 lines that matter: runs of blank lines squeezed to one (a tall screen is mostly blank).
fn tail(screen: &str) -> Vec<&str> {
    let mut out: Vec<&str> = vec![];
    for line in lines(screen) {
        if !strip(line).is_empty() || out.last().is_some_and(|l| !strip(l).is_empty()) {
            out.push(line);
        }
    }
    out.split_off(out.len().saturating_sub(40))
}

/// (items, index of item 1, lines) of the last numbered block on screen; no items when there is none.
fn block(screen: &str) -> (Vec<(u32, String)>, usize, Vec<&str>) {
    let lines = tail(screen);
    let (mut found, mut pointer, mut first): (Vec<(u32, String)>, bool, Option<usize>) = (vec![], false, None);
    for i in (0..lines.len()).rev() {
        let Some(m) = ITEM.captures(lines[i]) else { continue };
        let n: u32 = m[2].parse().unwrap_or(u32::MAX);
        if found.last().is_some_and(|l| n + 1 != l.0) {
            break;
        }
        found.push((n, m[3].to_string()));
        pointer |= m.get(1).is_some();
        if n == 1 {
            first = Some(i);
            break;
        }
    }
    // A real menu draws its selection pointer; an agent's own numbered list in its reply has none.
    match first {
        Some(first) if pointer && (2..=9).contains(&found.len()) => {
            found.reverse();
            (found, first, lines)
        }
        _ => (vec![], 0, lines),
    }
}

/// Codex's tool approval, all its options in order. It shows only the ones the server allows, always from "Allow" to
/// "Cancel", and the last ones can be below the fold.
const CODEX_TOOL_APPROVAL: [&str; 4] = ["Allow", "Allow for this session", "Always allow", "Cancel"];
/// Codex's count under a list cut to fit: "option 1/4".
static OF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*option \d+/(\d)\s*$").unwrap());

/// The numbered menu at the bottom of the screen as [(n, label)], or [] when there is none: only the last block
/// counts, it must show the selection pointer, and there are 2 to 9 items numbered from 1. A label is its option's
/// name, without the description Codex sets beside it; options Codex lists below the fold are kept.
pub fn menu(screen: &str) -> Vec<(u32, String)> {
    let (found, first, lines) = block(screen);
    let mut items: Vec<(u32, String)> = found
        .into_iter()
        .map(|(n, l)| (n, l.split("  ").next().unwrap_or("").to_string()))
        .filter(|(_, l)| !META.contains(&l.as_str()))
        .collect();
    let shown = items.last().map_or(0, |i| i.0);
    let of = lines[first..].iter().rev().find_map(|l| OF.captures(l)).and_then(|c| c[1].parse::<u32>().ok());
    if let Some(of) = of.filter(|of| *of > shown && shown > 0) {
        let codex = is_codex_approval(&items);
        for n in shown + 1..=of {
            let known = if n == of { CODEX_TOOL_APPROVAL.last() } else { CODEX_TOOL_APPROVAL.get(n as usize - 1) };
            let known = known.filter(|_| codex);
            items.push((n, known.map_or_else(|| format!("Option {n}"), |l| l.to_string())));
        }
    }
    let items: Vec<_> = items
        .into_iter()
        .map(|(n, l)| match l.chars().count() > LABEL_MAX {
            true => (n, l.chars().take(LABEL_MAX - 1).chain(['…']).collect()),
            false => (n, l),
        })
        .collect();
    if items.len() >= 2 { items } else { vec![] }
}

/// Codex's own tool approval: its options as Codex names them.
pub fn is_codex_approval(items: &[(u32, String)]) -> bool {
    let mut known = CODEX_TOOL_APPROVAL.iter();
    items.len() >= 2 && items[0].1 == CODEX_TOOL_APPROVAL[0] && items.iter().all(|(_, l)| known.any(|k| k == l))
}

/// The first line of a Codex permission prompt, at its own indent (Task 0 recorded each).
static CODEX_FIRST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^  (Would you like to (run the following command|make the following edits)\?|Allow the .+ MCP server to run tool ".+"\?|Hooks need review)$"#).unwrap()
});
/// A prompt the CLI drew only in part: Claude Code's "↑ 46 more lines" and "+2 more options", Codex's "[… 67 lines] ⌃a view all".
static CUT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*([↑↓] \d+ more lines?|\+\d+ more options?|\[… \d+ lines?\])").unwrap());

/// A menu the CLI drew only in part because the terminal is short ("❯ 1. Yes", then "↑ 5 more lines"): its other
/// options, or what it asks about, can't be read from this screen.
pub fn menu_cut(screen: &str) -> bool {
    let lines = tail(screen);
    lines.iter().any(|l| CUT.is_match(l))
        && lines.iter().any(|l| ITEM.captures(l).is_some_and(|m| m.get(1).is_some()))
        && !input_box_below(screen)
}

fn rule(l: &str) -> bool {
    let l = l.trim_end();
    l.len() >= 3 && l.chars().all(|c| c == '─')
}

/// The agent's own input box is below any menu on the screen: Claude Code's `❯` row under a rule, or Codex's `›`
/// row that isn't a numbered option. Text above an input box is what was said, not a prompt.
fn input_box_below(screen: &str) -> bool {
    let lines = lines(screen);
    let boxed = |i: usize| {
        let l = lines[i];
        (l.starts_with('❯') && i > 0 && rule(lines[i - 1])) || (l.starts_with('›') && !ITEM.is_match(l))
    };
    (0..lines.len()).rev().find(|&i| boxed(i) || ITEM.is_match(lines[i])).is_some_and(boxed)
}

/// A menu, a folder-trust prompt, the hook review or the question about resuming a large conversation is showing.
pub fn prompt_on_screen(screen: &str) -> bool {
    !input_box_below(screen)
        && (!menu(screen).is_empty()
            || trust_keys(screen).is_some()
            || hook_review(screen)
            || resume_question(screen)
            || server_question(screen))
}

/// A permission prompt's whole text above its menu, from its first line, or None when that line isn't on the screen,
/// the CLI drew the prompt only in part, or the layout isn't a recorded one. Claude Code draws its dialog under a rule
/// at the screen's edge, and indents its own lines, so a command's own rule can't move the start. Codex has no rule:
/// its prompt starts at the topmost known first line, so a copy of that line further down can't shorten the text.
pub fn request(screen: &str) -> Option<String> {
    if !prompt_on_screen(screen) || menu(screen).is_empty() {
        return None;
    }
    let lines = lines(screen);
    let end = lines.iter().rposition(|l| ITEM.captures(l).is_some_and(|m| &m[2] == "1"))?;
    let start = match lines[..end].iter().rposition(|l| rule(l)) {
        Some(top) => top + 1,
        None => lines[..end].iter().position(|l| CODEX_FIRST.is_match(l))?,
    };
    if lines[start..].iter().any(|l| CUT.is_match(l)) {
        return None;
    }
    let body: Vec<&str> = lines[start..end]
        .iter()
        .map(|l| l.trim_end())
        .filter(|l| !(l.len() >= 3 && l.trim().chars().all(|c| "─╌".contains(c))))
        .collect();
    let indent = body.iter().filter(|l| !l.is_empty()).map(|l| l.len() - l.trim_start().len()).min()?;
    let text: Vec<&str> = body.iter().map(|l| l.get(indent..).unwrap_or("")).collect();
    Some(text.join("\n").trim_matches('\n').to_string()).filter(|t| !t.is_empty())
}

/// The lines at the end of `about` that Claude Code draws behind a side bar: an agent's question, wrapped. A permission
/// menu's command has the bar too, but its own question comes after it.
fn barred<'a>(about: &[&'a str]) -> Vec<&'a str> {
    let mut out: Vec<&str> = about.iter().rev().map_while(|l| l.strip_prefix('│')).collect();
    out.reverse();
    out
}

/// How many lines a question takes that fits its terminal's width: Claude Code draws no side bar then, only its header
/// ("Ask · Import") under a rule. None for other prompts.
fn unbarred(above: &[&str]) -> Option<usize> {
    let top = above.iter().rposition(|l| rule(l))?;
    let mut own = above[top + 1..].iter().map(|l| strip(l)).filter(|l| !l.is_empty());
    own.next().filter(|l| l.starts_with("Ask "))?;
    Some(own.count()).filter(|n| *n > 0)
}

/// What a menu asks, from the text above it: the question behind a side bar (else all of that text), its last line
/// that is a question, else its last line (Codex sets a detail such as "App: Assieme" under its question).
pub fn menu_question(about: &str) -> String {
    let lines: Vec<&str> = about.lines().collect();
    let text = barred(&lines).join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() {
        return question_in(&text).unwrap_or(text).chars().take(300).collect();
    }
    lines.iter().rev().find(|l| l.ends_with('?')).or(lines.last()).unwrap_or(&"").to_string()
}

/// An agent's permission menu in Assieme's words: Allow once, Always allow for this agent, Block; {} for other menus.
pub fn permission_labels(items: &[(u32, String)]) -> BTreeMap<u32, &'static str> {
    let yes_first = items.first().is_some_and(|i| i.1.starts_with("Yes"));
    if !yes_first || !items[1..].iter().any(|i| i.1.starts_with("No")) {
        return BTreeMap::new();
    }
    let mut out = BTreeMap::from([(items[0].0, "Allow once")]);
    for (n, label) in &items[1..] {
        if ALWAYS.is_match(label) && !out.values().any(|v| *v == ALWAYS_LABEL) {
            out.insert(*n, ALWAYS_LABEL);
        } else if label.starts_with("No") && !out.values().any(|v| *v == "Block") {
            out.insert(*n, "Block");
        }
    }
    out
}

/// Whether the menu on the screen is Claude Code's question tool's: only that one adds choices of its own.
pub fn question_menu(screen: &str) -> bool {
    block(screen).0.iter().any(|(_, l)| META.contains(&l.split("  ").next().unwrap_or("")))
}

/// How many of the menu's items are the choices of one of the questions `asked` (from the agent's log), when an item of
/// Claude Code's own follows them: "Type something else" becomes the text typed there. None for any other menu: without
/// that item, a permission request's Yes and No could be a question's.
pub fn own_choices(items: &[(u32, String)], asked: &[Vec<String>]) -> Option<usize> {
    let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    // the screen can cut or wrap a long label; a short one matches whole, as a permission menu's "Yes" starts many
    let is = |label: &str, choice: &str| {
        let (label, choice) = (flat(label.trim_end_matches('…')), flat(choice));
        label == choice || (label.chars().count() >= 20 && choice.starts_with(&label))
    };
    let fits = |q: &&Vec<String>| {
        items.iter().zip(1..).all(|((n, l), i)| *n == i && q.get(i as usize - 1).is_none_or(|c| is(l, c)))
    };
    asked.iter().filter(|q| !q.is_empty() && q.len() < items.len()).find(fits).map(Vec::len)
}

/// The number of the menu item the pointer is on.
pub fn pointed(screen: &str) -> Option<u32> {
    let (_, first, lines) = block(screen);
    lines[first..].iter().filter_map(|l| ITEM.captures(l)).find(|m| m.get(1).is_some())?[2].parse().ok()
}

/// The text just above the menu (the question, the tool line): what the menu is about.
pub fn menu_context(screen: &str) -> String {
    let (found, first, lines) = block(screen);
    if found.is_empty() {
        return String::new();
    }
    let above: Vec<&str> = lines[..first]
        .iter()
        // Claude Code blinks a waiting tool call's "⏺": with it, the context (part of every button's id) would change
        .map(|l| strip(strip(l).trim_start_matches('⏺')))
        .filter(|l| !l.is_empty() && !l.chars().all(|c| "─╌-".contains(c)))
        .collect();
    // a question alone, without the lines above it: how many of those show changes with the terminal's height, and the
    // context is part of every button's id
    let asked = match barred(&above).len() {
        0 => unbarred(&lines[..first]),
        n => Some(n),
    };
    above[above.len().saturating_sub(asked.unwrap_or(8))..].join("\n")
}

/// The agent's last message, when its last paragraph is a question, as one line.
pub fn question(screen: &str) -> Option<String> {
    let lines = tail(screen);
    // a long reply's first line ("⏺ …") can be above the screen: its indented lines still are on it
    let (start, mut body) = match lines.iter().rposition(|l| AGENT_TEXT.is_match(l)) {
        Some(i) => (i + 1, vec![AGENT_TEXT.captures(lines[i])?[1].to_string()]),
        // never a menu's own prompt: only a reply's lines, indented by two spaces, with no menu below them
        None if menu(screen).is_empty() => {
            (lines.iter().position(|l| l.starts_with("  ") && !strip(l).is_empty())?, vec![])
        }
        None => return None,
    };
    for l in &lines[start..] {
        // The message's own lines are indented; the CLI's status lines ("✻ Brewed for 3s") and the input box aren't.
        // Nor is a tool's result ("⎿ Interrupted · What should Claude do instead?"): Claude Code says that, not the agent.
        if BOX.is_match(l) || strip(l).starts_with('⎿') || (!strip(l).is_empty() && !l.starts_with(char::is_whitespace))
        {
            break;
        }
        body.push(strip(l).to_string());
    }
    asked_in(&body.join("\n")).map(|q| short(&q))
}

/// What a card shows of [`asked_in`]: without markdown's marks and, when it is long, from the sentence that asks.
pub fn short(q: &str) -> String {
    const MAX: usize = 300;
    let q = BOLD.replace_all(OPENS.replace(q, "").as_ref(), "$1").into_owned();
    let fits = |s: &str| s.chars().count() <= MAX;
    if fits(&q) {
        return q;
    }
    if let Some(asks) = question_in(&q).filter(|a| fits(a)) {
        return asks;
    }
    let decides = DECIDE.find(&q).map_or(0, |m| m.start());
    let ends = q[..decides].rmatch_indices(['.', '!', '?', ':']).map(|(at, _)| at + 1);
    let from = ends.into_iter().find(|&at| q[at..].starts_with(' ')).unwrap_or(0);
    let asks = q[from..].trim_start();
    asks.chars().take(MAX).collect()
}

/// The question a reply ends its turn on: its last paragraph when that ends in "?", else the last paragraph that is
/// one line ending in "?" (a question set apart, then its options or reasons). A question with more text in the same
/// paragraph is not one. Headings don't count; markdown emphasis around the question is dropped. Without a question,
/// the last paragraph that leaves a decision to the person counts.
pub fn asked_in(text: &str) -> Option<String> {
    let paragraphs: Vec<&str> = text.split("\n\n").filter(|p| !strip(p).is_empty()).collect();
    let said = |p: &str| REPORT_LABEL.replace(&flat(p), "").into_owned();
    let bare = |s: &str| s.trim_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '_')).to_string();
    let last = bare(&flat(paragraphs.last()?));
    if last.ends_with('?') {
        return Some(last);
    }
    paragraphs
        .iter()
        .rev()
        .filter(|p| lines(strip(p)).len() == 1 && !strip(p).starts_with('#'))
        .map(|p| bare(&flat(p)))
        .find(|p| p.ends_with('?'))
        .or_else(|| {
            let i = paragraphs.iter().rposition(|p| {
                let p = said(p);
                DECIDE.is_match(&RETOLD.replace_all(&p, "")) && !NO_DECISION.is_match(&p)
            })?;
            // the question it asked beats a line that only leaves the decision (bug 47): that paragraph's, else the one above
            let asked = [Some(i), i.checked_sub(1)].into_iter().flatten().find_map(|k| question_in(paragraphs[k]));
            let own = bare(&said(paragraphs[i]));
            let above = || Some(bare(&said(paragraphs[i.checked_sub(1)?])));
            Some(asked.or_else(|| above().filter(|a| ONLY_LABEL.is_match(&own) && !a.is_empty())).unwrap_or(own))
        })
}

/// The paragraph of a reply that holds `question` ([`asked_in`]'s), as one line; the question alone when none does.
pub fn around(text: &str, question: &str) -> String {
    text.rsplit("\n\n").map(flat).find(|p| p.contains(question)).unwrap_or_else(|| question.into())
}

/// The last question of a paragraph, with the questions asked just before it, even with more text after it; none in
/// code. A `?` must end a sentence (not `parse(s)?;`, a link's `?q=` or a shell's `$?`), and a sentence starts only at a capital,
/// never after an abbreviation ("e.g. Redis", "Redis vs. Postgres" go on).
fn question_in(p: &str) -> Option<String> {
    const ABBREVIATIONS: [&str; 4] = ["e.g.", "i.e.", "vs.", "etc."];
    if p.contains("```") || p.lines().all(|l| l.starts_with("    ") || l.starts_with('\t')) {
        return None;
    }
    let p = flat(p);
    let ends = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || matches!(c, '*' | '_' | ')' | '"'));
    let marks = p.match_indices('?').map(|(at, _)| at).filter(|&at| !p[..at].ends_with('$'));
    let end = marks.rev().find(|&at| ends(p[at + 1..].chars().next()))?;
    let abbreviated = |at: usize| {
        let word = p[..=at].rsplit(' ').next().unwrap_or("").trim_start_matches(['(', '*', '_']).to_lowercase();
        ABBREVIATIONS.contains(&word.as_str())
    };
    let opens =
        |at: usize| !abbreviated(at - 2) && p[at..].trim_start_matches(['*', '_']).starts_with(char::is_uppercase);
    // questions asked one after another are one ("A, or B? Or C?"): it starts after the last sentence that isn't one
    let start = p[..end]
        .char_indices()
        .filter(|&(at, c)| matches!(c, '.' | '!' | '?') && p[at + 1..].starts_with(' ') && opens(at + 2))
        .filter(|&(_, c)| c != '?')
        .map(|(at, _)| at + 2)
        .next_back()
        .unwrap_or(0);
    Some(p[start..=end].trim_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '_')).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded() -> Vec<Value> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/permission_screens.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Lines of a Claude Code dialog at 100 columns, with `body` between its top rule and its menu.
    fn claude_dialog(body: &str) -> String {
        format!(
            "⏺ Bash(things)\n\n{}\n{body}\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. No\n\n esc to cancel\n",
            "─".repeat(100)
        )
    }

    #[test]
    fn a_request_is_shown_whole_or_not_at_all() {
        for r in recorded() {
            let (screen, what) = (r["screen"].as_str().unwrap(), format!("{} {}", r["cli"], r["what"]));
            let got = request(screen);
            match r["starts"].as_str() {
                Some(starts) => assert!(got.as_deref().is_some_and(|g| g.starts_with(starts)), "{what}: {got:?}"),
                None => assert_eq!(got, None, "{what}"),
            }
            if what.contains("60 lines")
                && let Some(text) = got
            {
                let all = (1..=60).all(|n| text.lines().any(|l| l.ends_with(&format!(" probe-dir-{n}"))));
                assert!(all, "{what}: whole or nothing\n{text}");
            }
        }
        // a command's own rule, or a copy of the first line, doesn't move where the request starts
        let own_rule =
            claude_dialog(" Bash command\n Run two steps\n\n │ echo a\n │ ───────────\n │ Bash command\n │ echo b");
        let got = request(&own_rule).unwrap();
        assert!(
            got.starts_with("Bash command\nRun two steps") && got.contains("echo a") && got.contains("echo b"),
            "{got}"
        );
        let one = recorded().into_iter().find(|r| r["cli"] == "codex" && r["what"] == "a one-line command").unwrap();
        let copied = one["screen"].as_str().unwrap().replace(
            "  $ mkdir -p probe-one-line-dir",
            "  $ mkdir -p probe-one-line-dir\n    Would you like to run the following command?\n  echo done",
        );
        let got = request(&copied).unwrap();
        assert!(
            got.starts_with("Would you like to run the following command?")
                && got.contains("$ mkdir -p probe-one-line-dir"),
            "{got}"
        );
    }

    #[test]
    fn a_prompt_on_screen_is_seen() {
        for r in recorded() {
            assert!(prompt_on_screen(r["screen"].as_str().unwrap()), "{} {}", r["cli"], r["what"]);
        }
        let rule = "─".repeat(100);
        let claude_box = format!("\n{rule}\n❯ \n{rule}\n  ⏸ manual mode on · ? for shortcuts\n");
        let codex_box =
            "\n› Ask Codex to do anything\n\n  GPT-6.3-Astra low · /work\n  ← for agents · ? for shortcuts\n";
        let codex_form = "• I'll call asks.\n\n    ▸ Calling probe.asks\n\n  Field 1/1 (1 required unanswered)\n  Server: probe\n  Run it?\n\n  › 1. True\n    2. False\n\n  enter to submit | f6 to decline | esc to cancel\n";
        for screen in [
            "Do you trust the files in this folder?\n ❯ 1. Yes, I trust this folder\n 2. No, exit".to_string(),
            "  Hooks need review\n  2 hooks are new or changed.\n\n› 1. Review hooks\n  2. Trust all and continue\n"
                .into(),
            format!("› Call asks\n\n{codex_form}"),
        ] {
            assert!(prompt_on_screen(&screen), "{screen}");
        }
        for screen in [
            claude_box.clone(),
            format!("⏺ Here is the plan:\n  1. First\n  2. Second\n{claude_box}"),
            format!("❯ 1. Rename the file\n  2. Run the tests\n\n⏺ Done.\n{claude_box}"),
            format!("› 1. Rename the file\n  2. Run the tests\n\n• Done.\n{codex_box}"),
            format!(
                "⏺ Codex said \"Hooks need review\", and Claude Code asks:\n  ❯ 1. Yes, I trust this folder\n    2. No, exit\n{claude_box}"
            ),
        ] {
            assert!(!prompt_on_screen(&screen), "{screen}");
        }
    }

    #[test]
    fn a_menus_context_is_the_same_while_its_tool_marker_blinks() {
        // Claude Code blinks the "⏺" of a tool call waiting on a permission menu; the context is part of every
        // button's id, so a blink would refuse every answer as "its question changed".
        let menu = "\n────\n Bash command\n │ ls\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. No\n";
        let on = format!("⏺ Listing the folder\n  ⎿  $ ls{menu}");
        let off = format!("  Listing the folder\n  ⎿  $ ls{menu}");
        assert!(menu_context(&on).starts_with("Listing the folder\n"), "{:?}", menu_context(&on));
        assert_eq!(menu_context(&on), menu_context(&off));
    }

    #[test]
    fn a_question_set_apart_counts_even_with_options_after_it() {
        let reply = "Before I change anything, I need your answer on one question:\n\n**Should `add()` accept floats?**\n\n\
                     - Yes: add() takes ints and floats.\n- No: add() stays int-only.\n\n\
                     I haven't touched the repo yet. Once you answer, I'll make the change.";
        assert_eq!(asked_in(reply).as_deref(), Some("Should `add()` accept floats?"));
        assert_eq!(
            asked_in("Done.\n\nShould I also update the docs?").as_deref(),
            Some("Should I also update the docs?")
        );
    }

    #[test]
    fn a_decision_left_to_the_person_counts_as_asking() {
        let reply = "Added subtract() with a test.\n\nOpen issues: pytest needs to be installed to run the tests; \
                     that is a decision for you.";
        assert_eq!(
            asked_in(reply).as_deref(),
            Some("Open issues: pytest needs to be installed to run the tests; that is a decision for you.")
        );
        assert_eq!(asked_in("Added subtract() with a test. All tests pass."), None);
        let live = "Reviewer: I sent commit 8b5bd0b to the reviewer.\n\nDone, with the pytest run blocked on the missing \
                    package. Needs a decision: install pytest here, or accept the stdlib run as the evidence.";
        assert!(asked_in(live).is_some_and(|q| q.starts_with("Done, with the pytest run")));
    }

    /// Bug 47: the card quoted the reply's closing decision line, not the question asked just above it.
    /// Seen live 21 Dec: a finished builder's report was listed under Needs you.
    #[test]
    fn a_report_that_no_decision_is_needed_is_not_asking() {
        for none in [
            "Needs a decision: none. Done, pending the reviewer's verdict.",
            "**Needs a decision:** none.",
            "Needs a decision — no.",
            "I don't need your approval for this.",
            "done, blocked, or needs a decision: **blocked**",
            "Done, blocked or needs a decision: done.",
            "I recorded it with a note saying it needs a decision on the limit design, and asked no questions.",
            "The reviewer said the limit needs a decision. I left it as it is.",
        ] {
            assert_eq!(asked_in(&format!("The tests pass.\n\n{none}")), None, "{none}");
        }
        assert!(asked_in("The tests pass.\n\nNeeds a decision: Redis or Postgres.").is_some());
        assert!(asked_in("The tests pass.\n\nThe limit design needs a decision.").is_some());
        assert!(asked_in("The reviewer said it needs a decision. The choice is your call.").is_some());
        let label = "The tests pass.\n\nDone, blocked, or needs a decision: needs a decision, Redis or Postgres.";
        assert_eq!(asked_in(label).as_deref(), Some("needs a decision, Redis or Postgres."));
    }

    #[test]
    fn a_decision_line_gives_the_question_asked_just_above_it() {
        let q = "Should I rerun the slow benchmark, or keep the numbers from this morning?";
        let reply = format!(
            "The fix is committed as 4f2a9c1.\n\nThe benchmark ran once. **{q}** Either works for me.\n\nThis one is your call."
        );
        assert_eq!(asked_in(&reply).as_deref(), Some(q));
        let screen = "⏺ The fix is committed as 4f2a9c1.\n\n  The benchmark ran once. Should I rerun the slow benchmark, or keep\n  \
                      the numbers from this morning? Either works for me.\n\n  This one is your call.\n\n✻ Cogitated for 4s\n❯ \n";
        assert_eq!(question(screen).as_deref(), Some(q));
        // a question inside the decision paragraph itself comes first; "e.g." doesn't start a sentence
        let own = "Should I keep the old flag, e.g. for the nightly runs, or remove it? That one needs your decision.";
        assert_eq!(
            asked_in(&format!("Is the cache warm? Yes.\n\n{own}")).as_deref(),
            Some("Should I keep the old flag, e.g. for the nightly runs, or remove it?")
        );
    }

    /// Bug 67: questions asked one after another are one question; the last of them alone drops the main choice.
    #[test]
    fn a_shells_exit_code_is_no_question() {
        let own = "It ran. I can undo it, but I'd need your go-ahead first.";
        let reply = format!("It was refused: \"git push 2>&1; echo \"exit=$?\" has been denied.\"\n\n{own}");
        assert_eq!(asked_in(&reply).as_deref(), Some(own));
    }

    #[test]
    fn questions_asked_one_after_another_stay_together() {
        let q = "Do you want me to revert `9761486` on this branch, or keep it and have you accept the exception? Or \
                 should I rerun the note task as written?";
        let screen = "⏺ Stopped: this brief repeats the first task I already finished.\n\n  - Working tree: clean.\n\n  \
                      Do you want me to revert `9761486` on this branch, or keep it and have you accept the\n  exception? \
                      Or should I rerun the note task as written?\n\n  Status: needs a decision.\n\n✻ Baked for 3s\n❯ \n";
        assert_eq!(question(screen).as_deref(), Some(q));
        assert_eq!(
            asked_in(&format!("The tests pass. {q} Either works.\n\nThis one is your call.")).as_deref(),
            Some(q)
        );
    }

    /// Codex leaves out the choices a server does not let it remember; "Cancel" is always the last.
    #[test]
    fn codex_tool_approvals_are_known_with_fewer_choices() {
        let screen = recorded().into_iter().find(|r| r["what"] == "an MCP tool approval").unwrap();
        assert!(is_codex_approval(&menu(screen["screen"].as_str().unwrap())));
        let of = |labels: &[&str]| -> bool {
            is_codex_approval(&labels.iter().zip(1..).map(|(l, n)| (n, l.to_string())).collect::<Vec<_>>())
        };
        assert!(of(&["Allow", "Allow for this session", "Cancel"]) && of(&["Allow", "Always allow", "Cancel"]));
        assert!(!of(&["Allow", "Deny it"]) && !of(&["Cancel", "Allow"]) && !of(&[]));
        let folded =
            "  Allow the probe MCP server to run tool \"asks\"?\n\n  › 1. Allow\n    2. Always allow\n  option 1/3\n";
        assert_eq!(menu(folded)[2], (3, "Cancel".to_string()));
        assert!(is_codex_approval(&menu(folded)));
    }

    /// An option below the fold of another Codex list is kept by its number.
    #[test]
    fn an_option_below_the_fold_is_kept() {
        let screen =
            "  Pick a model\n\n› 1. Fast      Quick answers\n  2. Careful   Slower, more thorough\n  option 1/3\n";
        let want = [(1, "Fast"), (2, "Careful"), (3, "Option 3")].map(|(n, l)| (n, l.to_string()));
        assert_eq!(menu(screen), want);
        assert_eq!(menu_question("Server: x\nAllow it?\nApp: Assieme"), "Allow it?");
        assert_eq!(menu_question("Bash command\nls"), "ls");
    }

    /// A short terminal: Claude Code folds the options after the first.
    #[test]
    fn a_folded_menu_is_known_from_a_whole_one_and_from_text() {
        let folded = " Do you want to proceed?\n ❯ 1. Yes\n ↑ 5 more lines\n tab to amend · esc to cancel";
        assert!(menu_cut(folded) && menu(folded).is_empty());
        assert!(
            menu_cut(" ↑ 46 more lines\n Do you want to proceed?\n ❯ 1. Yes\n   2. No\n esc to cancel"),
            "its command"
        );
        assert!(!menu_cut(" Do you want to proceed?\n ❯ 1. Yes\n   2. No\n esc to cancel"));
        assert!(!menu_cut(&format!("{folded}\n\n────────\n❯ \n────────")), "an input box below: it is over");
        assert!(!menu_cut(" 1. First\n ↑ 5 more lines"), "a list, no pointer");
        // Claude Code 2.1.357 counts the options instead (screen seen 23 Dec)
        let counted = " Ask · Color\n\n Red or blue?\n ❯ 1. Red\n      Choose red\n +2 more options\n \
            ↑/↓ to navigate · enter to select · esc to cancel";
        assert!(menu_cut(counted) && menu(counted).is_empty());
        assert!(menu_cut(&counted.replace("+2 more options", "+1 more option")));
    }

    /// An abbreviation followed by a capital doesn't start a sentence.
    #[test]
    fn a_question_is_not_cut_at_an_abbreviation() {
        for q in ["Should I use Redis vs. Postgres for the queue?", "Should I pick a store, e.g. Redis, for the queue?"]
        {
            assert_eq!(
                asked_in(&format!("The tests pass. {q} Both work.\n\nThat one is your call.")).as_deref(),
                Some(q)
            );
        }
    }

    /// Only the paragraph just above counts, and never code or a link's `?`.
    #[test]
    fn a_decision_line_never_quotes_an_old_question_or_code() {
        let decide = "This one is your call.";
        for above in [
            "Why does the import fail? The path was wrong, so I fixed it.\n\nAll tests pass now.",
            "```rust\nlet n = parse(s)?;\n```",
            "    let n = parse(s)?;\n    total += n;",
            "The log is at https://ci.example.test/run?id=42 for now.",
        ] {
            assert_eq!(asked_in(&format!("{above}\n\n{decide}")).as_deref(), Some(decide), "{above}");
        }
    }

    /// The paragraph goes along when Assieme asks for suggested answers: the choices are often beside the question.
    #[test]
    fn a_question_after_a_bold_label_loses_both_marks_and_keeps_its_paragraph() {
        let q = "Your decision: where should the cat sleep with eight agents?";
        let more = "I suggest keeping the bed for small teams, or the windowsill for eight.";
        let reply = format!("Two frames differ.\n\n**Your decision:** {} {more}", &q["Your decision: ".len()..]);
        assert_eq!(asked_in(&reply).as_deref(), Some(q));
        assert_eq!(around(&reply, q), format!("{q} {more}"));
        let alone = reply.replace(&format!(" {more}"), "");
        assert_eq!((asked_in(&alone).as_deref(), around(&alone, q).as_str()), (Some(q), q));
        assert_eq!(around("Done.", q), q, "not in this text: the question alone");
    }

    #[test]
    fn a_card_shows_the_sentence_that_asks_without_marks() {
        assert_eq!(short("- **Conflict:** keep `main` or **mine**?"), "Conflict: keep `main` or mine?");
        assert_eq!(short("run f(**a, **b)?"), "run f(**a, **b)?");
        let long = "The two files say different words. ".repeat(12);
        assert_eq!(short(&format!("{long}Should I keep yours?")), "Should I keep yours?");
        let asks = "If you want the word “total”, that is your call.";
        assert_eq!(short(&format!("{long}{asks}")), asks);
    }

    #[test]
    fn a_last_line_that_only_says_a_decision_is_needed_gives_what_to_decide() {
        let asks = "Tell me if you want me to make the change and brief c2 and c3.";
        for label in ["Status: needs a decision.", "**Status:** needs a decision", "Needs your decision."] {
            assert_eq!(asked_in(&format!("The tests pass.\n\n{asks}\n\n{label}")).as_deref(), Some(asks), "{label}");
        }
        assert_eq!(asked_in("Needs a decision.").as_deref(), Some("Needs a decision."));
    }

    #[test]
    fn a_reply_whose_first_line_scrolled_away_still_gives_its_question() {
        let screen = "  Open issue: install pytest yourself, or tell me which interpreter has it.\n\n  Done. Needs a \
                      decision: install pytest here, or accept the stdlib run.\n\n✻ Cogitated for 18s\n❯ \n";
        assert_eq!(
            question(screen).as_deref(),
            Some("Done. Needs a decision: install pytest here, or accept the stdlib run.")
        );
    }

    #[test]
    fn a_question_inside_a_paragraph_or_a_heading_does_not() {
        assert_eq!(asked_in("Is this a question?\nIt has an answer after."), None);
        assert_eq!(asked_in("## Why did it fail?\n\nThe test used the wrong port. Fixed it."), None);
        assert_eq!(asked_in("All tests pass."), None);
    }

    #[test]
    fn the_screen_question_is_the_one_set_apart() {
        let screen = "⏺ Before I change anything, I need your answer:\n\n  Should add() accept floats?\n\n  - Yes: ints and floats.\n\n  Once you answer, I'll make the change.\n\n✻ Crunched for 5s\n";
        assert_eq!(question(screen).as_deref(), Some("Should add() accept floats?"));
    }

    #[test]
    fn claude_codes_notice_after_a_refused_command_is_no_question() {
        let folded =
            "❯ Run date\n\n  Did not run 1 call\n  ⎿ $ date -u\n  ⎿ Interrupted · What should Claude do instead?\n";
        let open = "⏺ Bash(date -u)\n  ⎿  Interrupted · What should Claude do instead?\n";
        assert_eq!((question(folded), question(open)), (None, None));
    }
}
