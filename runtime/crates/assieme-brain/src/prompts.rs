//! Prompts and questions an agent shows, recognised from its screen text.
//!
//! Claude Code's folder-trust prompt defaults to "No, exit", so it is never answered with a bare Enter.
//! Codex's hook review is never answered by Assieme: the user reviews hooks themselves.
use crate::prelude::*;
use crate::util::lines;
use regex::Regex;

const META: [&str; 2] = ["Type something.", "Chat about this"]; // Claude's own extras: Reply covers them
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
static BOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([❯›]|─{3,})").unwrap());

fn strip(s: &str) -> &str {
    s.trim_matches(char::is_whitespace)
}

/// The keys that answer "yes" to a folder-trust prompt on screen, or None.
pub fn trust_keys(screen: &str) -> Option<Vec<&'static str>> {
    if screen.contains("Yes, I trust this folder") {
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

pub fn hook_review(screen: &str) -> bool {
    screen.contains("Hooks need review")
}

/// Claude Code asks how to resume a large conversation: the person's choice, as it spends their limits. Only at the
/// bottom of the screen: one answered earlier is over.
/// shortcut: matched by the option's words in Claude Code 2.1.346, never seen live; recheck when it is.
pub fn resume_question(screen: &str) -> bool {
    tail(screen).iter().rev().take(8).any(|l| strip(l).ends_with("Resume full session as-is"))
}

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

/// Codex's tool approval, whose last option can be below the fold.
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
        let codex = items.iter().all(|(n, l)| CODEX_TOOL_APPROVAL.get(*n as usize - 1) == Some(&l.as_str()));
        for n in shown + 1..=of {
            let known = CODEX_TOOL_APPROVAL.get(n as usize - 1).filter(|_| codex);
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

/// What a menu asks, from the text above it: its last line that is a question, else its last line (Codex sets a
/// detail such as "App: Assieme" under its question).
pub fn menu_question(about: &str) -> &str {
    about.lines().rev().find(|l| l.ends_with('?')).or_else(|| about.lines().last()).unwrap_or("")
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
    above[above.len().saturating_sub(8)..].join("\n")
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
        if BOX.is_match(l) || (!strip(l).is_empty() && !l.starts_with(char::is_whitespace)) {
            break;
        }
        body.push(strip(l).to_string());
    }
    asked_in(&body.join("\n")).map(|q| q.chars().take(300).collect())
}

/// The question a reply ends its turn on: its last paragraph when that ends in "?", else the last paragraph that is
/// one line ending in "?" (a question set apart, then its options or reasons). A question with more text in the same
/// paragraph is not one. Headings don't count; markdown emphasis around the question is dropped. Without a question,
/// the last paragraph that leaves a decision to the person counts.
pub fn asked_in(text: &str) -> Option<String> {
    let paragraphs: Vec<&str> = text.split("\n\n").filter(|p| !strip(p).is_empty()).collect();
    let flat = |p: &str| p.split_whitespace().collect::<Vec<_>>().join(" ");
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
            let i = paragraphs.iter().rposition(|p| DECIDE.is_match(&flat(p)))?;
            // the question it asked beats a line that only leaves the decision (bug 47): that paragraph's, else the one above
            let asked = [Some(i), i.checked_sub(1)].into_iter().flatten().find_map(|k| question_in(paragraphs[k]));
            Some(asked.unwrap_or_else(|| bare(&flat(paragraphs[i]))))
        })
}

/// The last question of a paragraph, with the questions asked just before it, even with more text after it; none in
/// code. A `?` must end a sentence (not `parse(s)?;` or a link's `?q=`), and a sentence starts only at a capital,
/// never after an abbreviation ("e.g. Redis", "Redis vs. Postgres" go on).
fn question_in(p: &str) -> Option<String> {
    const ABBREVIATIONS: [&str; 4] = ["e.g.", "i.e.", "vs.", "etc."];
    if p.contains("```") || p.lines().all(|l| l.starts_with("    ") || l.starts_with('\t')) {
        return None;
    }
    let p = p.split_whitespace().collect::<Vec<_>>().join(" ");
    let ends = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || matches!(c, '*' | '_' | ')' | '"'));
    let end = p.match_indices('?').map(|(at, _)| at).rfind(|&at| ends(p[at + 1..].chars().next()))?;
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
}
