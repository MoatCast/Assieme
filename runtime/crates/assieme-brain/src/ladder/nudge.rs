//! Ladder nudges (row C, step 4): what the gate hook hands an agent at its next tool call when a fixed rule saw it
//! loop or keep hitting a blocker. The text lives only in memory and in Activity; the logs hold no text.
use crate::prelude::*;
use regex::Regex;

/// One line, secrets scrubbed, links replaced by `<link>`, backticks removed, at most `max` characters.
pub fn clean(slot: &str, max: usize) -> String {
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").expect("a fixed pattern"));
    let line = slot.trim_start().lines().next().unwrap_or("");
    let scrubbed = super::window::scrub_secrets(line);
    let text = LINK.replace_all(&scrubbed, "<link>").replace('`', "");
    text.trim().chars().take(max).collect()
}

/// The form both an alarm's evidence command and the gate's `tool_input.command` pass through, so a deny matches the
/// command it names: the shell commands in it (`detect::commands_of`), whitespace collapsed, then [`clean`] to 120.
pub fn normalise(command: &str) -> String {
    let commands = crate::detect::commands_of(Some(command));
    let joined = commands.iter().map(|c| crate::util::words(c).join(" ")).collect::<Vec<_>>().join(" && ");
    clean(&joined, 120)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalise_matches_a_command_with_extra_spaces_or_a_trailing_newline() {
        assert_eq!(normalise("cargo   test  -p x\n"), "cargo test -p x");
        assert_eq!(normalise("  cargo test -p x"), normalise("cargo test -p x"));
    }
}
