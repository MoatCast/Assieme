//! Reads from the screen whether an agent's prompt holds text. Recordings: `tests/data/prompts`.

use crate::terminals::Terminal;
use ghostty_vt::Cell;
use std::path::Path;

/// Set by Assieme on the terminals it starts: the agent that runs there.
pub const KIND_LABEL: &str = "assieme.kind";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Agent {
    Claude,
    Codex,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Prompt {
    Empty,
    /// What is not dim, without the prompt's mark.
    Text(String),
    Unreadable,
}

/// The agent a terminal runs: by Assieme's label, else the program's name, else its own reports.
pub(crate) fn agent(t: &Terminal) -> Option<Agent> {
    let known = |name: &str| match name {
        "claude" | "claude-code" => Some(Agent::Claude),
        "codex" => Some(Agent::Codex),
        _ => None,
    };
    if let Some(kind) = t.labels.get(KIND_LABEL) {
        return known(kind);
    }
    let program = t.argv.first().and_then(|a| Path::new(a).file_name()?.to_str());
    program.and_then(known).or_else(|| known(&t.status.as_ref()?.app))
}

pub(crate) fn read(agent: Agent, rows: &[Vec<Cell>]) -> Prompt {
    let first = |y: usize| rows[y].first().map_or(' ', |c| c.ch);
    let blank = |y: usize| rows[y].iter().all(|c| c.ch.is_whitespace());
    let Some(top) = (0..rows.len()).rfind(|y| matches!(first(*y), '❯' | '›' | '!')) else {
        return Prompt::Unreadable;
    };
    // `whole`: no text can lie below `end`. In Codex: one row, a blank one, then the status down to the screen's last row.
    let (end, whole) = match agent {
        // Between two ruled lines.
        Agent::Claude => {
            let ruled = |y: &usize| first(*y) == '─';
            match (top + 1..rows.len()).find(ruled) {
                Some(end) if top > 0 && ruled(&(top - 1)) => (end, true),
                _ => return Prompt::Unreadable,
            }
        }
        // Old messages and the view that browses them have a dim mark; a menu's chosen row is bold after its mark.
        Agent::Codex if rows[top][0].faint || rows[top].get(2).is_some_and(|c| c.bold) => return Prompt::Unreadable,
        // Down to the blank row above the status lines, which Codex leaves out below a tall prompt.
        Agent::Codex => {
            let last = (top..rows.len()).rfind(|y| !blank(*y)).unwrap_or(top);
            let end = (top + 1..last).rfind(|y| blank(*y)).unwrap_or(last + 1);
            // In Find mode and in a history search the last row starts dim, and a message would not be sent.
            let searching = rows[last].get(2).is_some_and(|c| c.faint);
            (end, end == top + 1 && last > end && last + 1 == rows.len() && !searching)
        }
    };
    let lines: Vec<&[Cell]> = rows[top..end].iter().enumerate().map(|(i, r)| &r[usize::from(i == 0)..]).collect();
    let drawn: Vec<&Cell> = lines.iter().flat_map(|l| l.iter()).filter(|c| !c.ch.is_whitespace()).collect();
    let typed: Vec<&&Cell> = drawn.iter().filter(|c| !c.faint).collect();
    // A cursor drawn in inverse hides that the hint's character under it is dim.
    let cursor_on_hint = drawn.len() > 1 && typed.len() == 1 && typed[0].inverse;
    if typed.is_empty() || cursor_on_hint {
        // In shell mode (`!`) a message would run as a command.
        return if whole && first(top) != '!' { Prompt::Empty } else { Prompt::Unreadable };
    }
    let line =
        |l: &&[Cell]| l.iter().map(|c| if c.faint { ' ' } else { c.ch }).collect::<String>().trim_end().to_string();
    Prompt::Text(lines.iter().map(line).collect::<Vec<_>>().join("\n").trim().to_string())
}

/// Whether Ctrl+S in Claude Code would set `rows`' prompt aside without losing another text: it keeps only one.
/// Else the reason why not.
pub(crate) fn can_set_aside(rows: &[Vec<Cell>]) -> Result<(), &'static str> {
    let line = |y: usize| rows[y].iter().map(|c| c.ch).collect::<String>();
    let top = (0..rows.len()).rfind(|y| matches!(rows[*y].first(), Some(c) if matches!(c.ch, '❯' | '›' | '!')));
    let (Some(top), Prompt::Text(text)) = (top.filter(|y| *y >= 2), read(Agent::Claude, rows)) else {
        return Err(STAYS);
    };
    // Its sign is on the row above the prompt's upper line.
    if line(top - 2).contains("draft stashed") {
        return Err(ASIDE);
    }
    // A completion menu hides that sign.
    let menu =
        rows[top][0].ch == '!' || text.starts_with('!') || text.split_whitespace().any(|w| w.starts_with(['/', '@']));
    if menu { Err(STAYS) } else { Ok(()) }
}

/// Why a message that was to go in with the text set aside did not.
pub(crate) const STAYS: &str = "The prompt could not be cleared.";
pub const ASIDE: &str = "Text is already set aside there.";

#[cfg(test)]
mod tests {
    use super::Agent::{Claude, Codex};
    use super::*;
    use crate::terminals::{NewTerminal, Registry};

    enum Want {
        Empty,
        /// Text in normal weight that holds these words.
        Text(&'static str),
        Unreadable,
    }
    use Want::{Empty, Text, Unreadable};

    const OLD_LIST: Want = Text("Please delete the old list");

    /// Recorded in both agents, 100 x 30.
    const BOTH: &[(&str, Want)] = &[
        ("hint", Empty),
        ("cleared_ctrl_u", Empty),
        ("cleared_ctrl_w", Empty),
        ("cleared_ctrl_a_ctrl_k", Empty),
        ("cleared_ctrl_c", Empty),
        ("sent", Empty),
        ("working", Empty),
        ("one_letter", Text("T")),
        ("esc_once", OLD_LIST),
        ("two_lines_ctrl_u", Text("Do not delete")),
        ("ctrl_u_ctrl_y", OLD_LIST),
        ("ctrl_c_up", OLD_LIST),
        ("wrapped", Text("have ripe fruit on the lower branches")),
        ("blank_line_inside", Text("alpha\n\n  beta")),
        ("two_blank_lines_first", Text("beta")),
        ("shell_mode", Text("ls plants")),
        ("slash_menu_open", Text("/co")),
        ("working_with_text", OLD_LIST),
        // A message typed here would run as a shell command.
        ("shell_mode_empty", Unreadable),
        ("transcript_view", Unreadable),
        ("external_editor", Unreadable),
        ("trust_question", Unreadable),
        ("permission_dialog", Unreadable),
        ("question_dialog", Unreadable),
    ];
    /// Where the two agents differ.
    const CLAUDE: &[(&str, Want)] = &[
        ("pasted_24_lines", Text("[Pasted text #2 +23 lines]")),
        ("esc_twice", Empty),
        ("ctrl_s", Empty),
        ("backslash_enter", Text("Please delete")),
    ];
    const CODEX: &[(&str, Want)] = &[
        ("pasted_24_lines", Text("tomato row 24")),
        ("esc_twice", OLD_LIST),
        ("ctrl_s", OLD_LIST),
        ("backslash_enter", Empty),
        // A message typed here stays unsent in the prompt, or becomes the search.
        ("find_mode", Unreadable),
        ("history_search", Unreadable),
        // Blank lines, then text: so tall that Codex leaves out its status lines.
        ("tall_blank_lines_first", Unreadable),
        ("tall_to_the_last_row", Unreadable),
    ];

    #[test]
    fn every_recorded_prompt_reads_as_expected() {
        for (agent, dir, own) in [(Claude, "claude", CLAUDE), (Codex, "codex", CODEX)] {
            let dir = format!("{}/tests/data/prompts/{dir}", env!("CARGO_MANIFEST_DIR"));
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), BOTH.len() + own.len(), "a recording has no case");
            for (case, want) in BOTH.iter().chain(own) {
                let mut screen = ghostty_vt::Terminal::new(100, 30, 0);
                screen.write(&std::fs::read(format!("{dir}/{case}.vt")).unwrap());
                let got = read(agent, &screen.cells());
                let right = match (want, &got) {
                    (Empty, Prompt::Empty) | (Unreadable, Prompt::Unreadable) => true,
                    (Text(words), Prompt::Text(text)) => text.contains(words),
                    _ => false,
                };
                assert!(right, "{dir}/{case}: {got:?}\n{}", screen.plain_text());
            }
        }
    }

    /// Rows where `[x]` is a cell in inverse and text after `~` is dim.
    fn rows(lines: &[&str]) -> Vec<Vec<Cell>> {
        let row = |line: &&str| {
            let (mut faint, mut inverse, mut row) = (false, false, Vec::new());
            for ch in line.chars() {
                match ch {
                    '~' => faint = true,
                    '[' | ']' => inverse = ch == '[',
                    _ => row.push(Cell { ch, faint: faint && !inverse, inverse, bold: false }),
                }
            }
            row
        };
        lines.iter().map(row).collect()
    }

    #[test]
    fn a_hint_under_the_cursor_is_empty() {
        let hint = rows(&["────", "❯ ~[T]ry a task", "────"]);
        assert_eq!(read(Claude, &hint), Prompt::Empty);
        let one_letter = rows(&["────", "❯ [T]", "────"]);
        assert_eq!(read(Claude, &one_letter), Prompt::Text("T".into()));
        let completed = rows(&["────", "❯ T~ry a task", "────"]);
        assert_eq!(read(Claude, &completed), Prompt::Text("T".into()));
    }

    #[test]
    fn codex_is_empty_only_above_its_status_lines() {
        let status = rows(&["› ~Ask", "", "  model", "  shortcuts"]);
        assert_eq!(read(Codex, &status), Prompt::Empty);
        // A draft so tall that the status lines, or all but the last one, are left out, with blank lines where it shows.
        let drafts = [
            &["› ~     ↑", "", "", ""][..],
            &["› ", "", "  please delete it", ""],
            &["› ~     ↑", "", "", "  8 warnings"],
        ];
        for draft in drafts {
            assert_eq!(read(Codex, &rows(draft)), Prompt::Unreadable, "{draft:?}");
        }
    }

    #[test]
    fn an_old_message_is_not_the_prompt() {
        let dialog = rows(&["❯ hello", "", "────", " Do you want to proceed?", "   Yes"]);
        assert_eq!(read(Claude, &dialog), Prompt::Unreadable);
    }

    fn terminal(kind: Option<&str>, argv: &[&str], app: Option<&str>) -> Terminal {
        let mut r = Registry::default();
        let labels = kind.map(|k| (KIND_LABEL.into(), k.into())).into_iter().collect();
        let argv = argv.iter().map(|a| (*a).into()).collect();
        let id = r.create(NewTerminal { argv, labels, cwd: "/".into(), ..Default::default() }, 0).unwrap();
        let mut t = r.terminals.remove(&id).unwrap();
        t.status = app.map(|app| crate::status::Status {
            state: "idle".into(),
            kind: None,
            progress: None,
            app: app.into(),
            title: String::new(),
            msg: String::new(),
            source: None,
        });
        t
    }

    #[test]
    fn the_agent_is_known_by_assiemes_label() {
        assert_eq!(agent(&terminal(Some("claude"), &["node"], Some("agent"))), Some(Claude));
        assert_eq!(agent(&terminal(Some("codex"), &["node"], Some("agent"))), Some(Codex));
    }

    #[test]
    fn an_agent_started_by_hand_is_known_too() {
        assert_eq!(agent(&terminal(None, &["/opt/bin/codex"], None)), Some(Codex));
        assert_eq!(agent(&terminal(None, &["zsh"], Some("claude-code"))), Some(Claude));
    }

    #[test]
    fn other_programs_have_no_reader() {
        assert_eq!(agent(&terminal(None, &["zsh"], None)), None);
        assert_eq!(agent(&terminal(Some("antigravity"), &["codex"], None)), None);
    }
}
