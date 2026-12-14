# Recorded prompts

What a viewer receives first when it opens an agent's terminal (`Viewer::attach`), at 100 x 30. `prompt.rs` reads them.
Recorded on 14 December 2026 with Claude Code 2.1.346 (Haiku 5.5, low effort) and Codex 0.174.0 (`gpt-6-luna`, low effort), on a dark theme.

The text is invented. Paths, the plan name, a status line and temporary file names were replaced by text of the same width.

- Agents of a scratch Assieme team, except Codex's `hint`, `permission_dialog`, `question_dialog`, `external_editor`,
  `transcript_view`, `find_mode`, `history_search` and the two `tall_` cases: that Codex ran with Assieme's label, hooks and command line, but a person approves instead of Codex's
  own reviewer, and `EDITOR=vim`.
- `transcript_view`: Claude Code's Ctrl+O; Codex's "Browsing transcript", Esc twice on an empty prompt. Codex has no separate screen.
- `trust_question` comes before the first message, so no old message is on its screen; nor is one in `external_editor` or
  Claude Code's `transcript_view`.

## What tells a prompt apart

- The hint is dim in every character, the one under the cursor too. Neither program draws its cursor in inverse.
- Claude Code: a ruled line directly above and below the prompt, and around no dialog's menu or old message.
- Codex draws no line. The mark of an old message is dim, and so is the prompt's own mark in "Browsing transcript". The
  chosen row of a trust or permission menu starts with the same bold `›` as a prompt, but the text after it is bold too.
- Below its prompt Codex draws a blank row, then one to four rows of status that end on the screen's last row. It leaves
  them out below a tall draft (17 rows here, 5 in a terminal of 10 rows), so a blank row there can be the draft's own:
  `tall_blank_lines_first` and `tall_to_the_last_row`.
- Codex's last status row starts dim in Find mode (F3, a search, Enter) and in a history search (Ctrl+R), and in normal
  weight otherwise. A message sent in Find mode stayed unsent in the prompt; in a history search it became the search. In a
  window 30 columns wide Codex leaves out the dim word "Find", so the two look alike there.
- A message sent to an empty prompt in shell mode (`!`) ran as a shell command, so `shell_mode_empty` is not an empty prompt.

## Seconds from Enter

| | Values |
|---|---|
| Claude Code idle: the message is gone and the text set aside with Ctrl+S is back, in one redraw | 0.080 0.030 0.030 0.016 0.026 0.027 0.029 0.026 0.028 0.026 |
| Claude Code, 34 s into a turn: the message is gone | 0.021 0.020 0.020 0.018 0.041 0.020 0.020 0.041 0.009 0.010 |
| The same sends: the text set aside is back | 0.093 0.092 0.099 0.090 0.167 0.095 0.089 0.159 0.075 0.086 |
| Codex idle: the message is gone (nine) | 0.009 0.010 0.013 0.013 0.009 0.012 0.012 0.012 0.011 |
| Codex during a turn: the message is gone | 0.012 0.009 0.011 0.008 0.014 0.013 0.009 0.012 0.010 0.012 |

The text returns right after Enter, not when the turn ends (0.9 to 1.3 s after Enter when idle, 2 to 3 s in the long turns).

## Status reports (OSC 7501), in order

"Own" is the program's (`app=claude-code`, `app=codex`), "hook" is Assieme's (`app=agent`).

| | Claude Code | Codex |
|---|---|---|
| Start | own idle, hook idle | own idle |
| First turn | as below | own working, hook idle, hook working, hook idle, own done |
| A turn | own working, hook working, hook idle, own done | own working, hook working, hook idle, own done |
| Trust question | own blocked (permission); answered: own clear, own idle | own blocked (permission) with `id=startup/trust` only; answered: that record clears |
| Permission asked | own blocked (permission), hook blocked | hook blocked, own blocked (permission) |
| Permission given | own working at once, before the turn goes on | own working at once |
| Permission refused | own working, own idle | own working, own idle |
| Question asked | own blocked (question), hook blocked (permission) | own blocked (question) |
| Question answered | own working | own working |

`blocked` ends with the answer, by the program's own report. The hook sends no report then.
