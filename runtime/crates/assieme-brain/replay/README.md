# Ladder groundwork

Recordings, moments and labels stay on this Mac in `~/.local/share/assieme-dev/`, never in the repository. `record.py` never records BatchWise logs; `ladder-export` reads every Claude Code and Codex log, BatchWise sessions included (owner, 3 December 2026).
Run every command from this folder with `uv run` (it installs scikit-learn and statsmodels on first use).

| Step | Command |
|---|---|
| Record the inputs once | `uv run record.py snapshot ~/.local/share/assieme-dev/replay/first.tar` |
| Record hook labels and screens (leave it running while agents work) | `uv run record.py watch 7200 ~/.local/share/assieme-dev/replay/watch.jsonl` |
| Add the moments of past Claude Code and Codex logs (Rust; prints counts only) | `asm cli ladder-export [--signals …/watch.jsonl]` (writes `~/.local/share/assieme-dev/ladder/moments.jsonl`; a watch file's hook signals label the windows of their sessions) |
| The staged run: varied throwaway Codex repositories and five reused Claude Code folders the owner trusts once (setup prints how), then agents driven in a core and brain of their own | `uv run staged.py setup 20`, then `ASM=<an asm build with hook signals> uv run staged.py run 240` |
| Hook coverage, per agent | `uv run ladder.py coverage …/watch.jsonl` |
| Claude labels the screens hooks cannot label, and the moments no logged fact labels | `uv run ladder.py claude-label …/watch.jsonl …/claude-labels.jsonl [300] --moments …/moments.jsonl` |
| The owner's blind check (`--moments` checks the moments' labels only) | `uv run ladder.py check …/claude-labels.jsonl …/check.jsonl` |
| Only if the check does not pass | `uv run ladder.py hand-label …/claude-labels.jsonl …/check.jsonl` |
| Freeze the test set (staged moments go to training only) | `uv run ladder.py testset …/watch.jsonl …/claude-labels.jsonl …/check.jsonl --moments …/moments.jsonl` |
| Tests | `uv run --python 3.12 --with pytest --with scikit-learn --with statsmodels pytest -q` |
| Score step 2 against today's rule (Rust, not Python) | `asm cli ladder-score --claude-dir …/claude --codex-dir …/codex` |

Each watch row also holds the hook signals the brain received since the row before (`signals`). Each terminal in a row also keeps its working folder; screens from `~/.local/share/assieme-dev/staged/` go to training only.

## The owner's check (20 to 30 minutes, any time, in pieces)

1. Run `claude-label` first. It asks your own `claude` 3 times per screen or window, on a varied selection of the screens no hook labelled in the 10 s after its event (every screen of a Gemini, OpenCode, Cursor or Antigravity agent, whose hooks are not timed), and uses your plan. It can be stopped and run again; it continues.
2. Run `check`. It shows one screen or window at a time without Claude's answer. Press one key and Enter: `w` working, `a` asking, `l` at a limit, `e` failed, `i` idle, `s` stuck or looping, `u` you cannot tell. `q` stops; your answers are kept and the next run continues.
3. At the end it reports Claude's error per agent kind with its 95% upper bound. If a bound is above 15%, run `hand-label` to label Claude's unsure screens yourself; otherwise no more labelling is needed. A kind with too few screens to train on (for example a Gemini agent run briefly) is shown but left out of the pass, because its screens always go to you.
4. Run `testset` once. It writes the frozen set to `~/.local/state/assieme/ladder/testset/` (the brain's data folder) and lists the cells below the minimums; those always go to you. To rebuild after part 1 lands, delete that folder by hand.

Agents started outside Assieme are not in the core, so their screens cannot be recorded. To label some, start those agents from Assieme for a while, or paste a screen into a file and ask for it to be added.
