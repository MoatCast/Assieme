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
| Check Claude against facts: Haiku labels a sample of the frozen set's fact-labelled moments, blind | `uv run ladder.py check …/fact-check.jsonl [~/.local/state/assieme/ladder/testset]` |
| Freeze the test set (staged moments go to training only; Claude's labels of a cell the check fails leave training) | `uv run ladder.py testset …/watch.jsonl …/claude-labels.jsonl …/fact-check.jsonl --moments …/moments.jsonl` |
| Tests | `uv run --python 3.12 --with pytest --with scikit-learn --with statsmodels pytest -q` |
| Score step 2 against today's rule (Rust, not Python) | `asm cli ladder-score --claude-dir …/claude --codex-dir …/codex` |
| Rate each repository's difficulty from its earlier turns (Rust; prints counts and AUROCs only) | `asm cli ladder-difficulty [--claude-dir …/claude --codex-dir …/codex] [--actions …/actions.jsonl]` |
| Certify the stuck model's threshold per agent kind (parity first; writes `threshold.json`), then report wrong-action rates at it (Rust; counts, rates and intervals only) | `asm cli ladder-stuck calibrate` and `asm cli ladder-stuck report` (`--state DIR`, default `~/.local/state/assieme/ladder/stuck/`; `calibrate` also records the weights it certified in `threshold.json`, and the brain ignores a threshold written for other weights) |
| Export one row of numbers per settled alarm stretch (Rust; counts only) | `asm cli ladder-stretches [--claude-dir …/claude] [--codex-dir …/codex] [--public-dir …/swe-chat/export …] --out ~/.local/state/assieme/ladder/stuck/stretches.jsonl` |
| Split sessions into 5 groups plus the frozen `final` group and check the volume gate (writes `groups.json`) | `uv run replay/stuck.py groups …/stretches.jsonl [--test-public …/test-public.jsonl] [--state DIR]` |
| Cross-fit the logistic regression and write `oof.jsonl`, `weights.json` and `parity.json` | `uv run --with scikit-learn replay/stuck.py train …/stretches.jsonl [--groups …/groups.json] [--state DIR]` |
| How the shadow log's acted stuck decisions since a date turned out, per agent kind (Rust; counts and rates only) | `asm cli ladder-stuck realised --since YYYY-MM-DD [--log …/shadow-stuck.jsonl] [--codex-dir …/codex]` |

`ladder-score` calibrates thresholds on the older 80% of sessions and scores the newest 20%, leaving out what the live runner never watches (Claude Code subagent logs and Codex threads spawned by another) and the sessions the ladder staged itself (under `~/.local/share/assieme-dev/staged/`). Besides each detector's alarms, false alarms per agent-hour and unscored alarms, it prints `blocked` (the four `blocked_*` detectors together: alarms, false, unscored, and the median of the calls the agent made after an alarm, until the person's next prompt), `pass.cusum_tokens_repo_vs_cumulative` (tokens per step against the repository's normal, compared with the cumulative-token baseline) and `sessions_without_repo_normal` (scored sessions whose repository had fewer than 50 earlier steps). Replay and the live brain both freeze a repository's normal for a session at its start (live: when the brain first sees it); its own steps fold in for later sessions only. The live brain runs the default thresholds (`cusum_tokens_repo` 5.0) while replay calibrates its own (14 to 20 so far), so the live shadow log raises more alarms than replay predicts.

`ladder-difficulty` leaves out staged sessions, subagent logs, teammates' messages and slash-command rows, rates each turn by its repository's earlier turns only (at least 5) and prints the counts of repositories, turns, interrupted turns and rated turns, two AUROCs for predicting that the person interrupts the turn (the repository's interrupted rate, and its median tokens per turn; null under 30 rated turns), and the merge, discard and undo-merge counts from the brain's actions log, which are reported but not scored.

Each watch row also holds the hook signals the brain received since the row before (`signals`). Each terminal in a row also keeps its working folder; screens from `~/.local/share/assieme-dev/staged/` go to training only.

## Labels without the owner (4 December 2026)

Nobody reads or labels a window by hand.
1. `ladder-export` labels what the logs settle. A loop stretch in a real session is settled by what follows its alarm: an edit of a new file or a passing test within 10 minutes is a false alarm (its working labels stay); an interruption, or 10 minutes with no progress before the turn ends, is stuck; polling (the same call with the same successful result) is stuck only when interrupted. Without an interruption, the stuck label ends 10 minutes after the alarm and the rest of the stretch stays unscored. With an interruption, the 10 minutes after the alarm and the 10 minutes before the interruption are stuck, and the stretch between them stays unscored. The rest stay unscored: they train through both candidates and never calibrate or test.
2. `claude-label` asks your own `claude` (Haiku, low effort) 3 times per screen or window, on a varied selection of what no fact labels. It can be stopped and run again; it continues.
3. `check` gives Claude, the same way, 60 fact-labelled moments per (state, agent kind) cell of the frozen set, without their labels, 6 at a time, and compares. A cell passes when the upper end of the 95% Clopper-Pearson interval on Claude's error is at most 15%. A cell with fewer than 60 fact labels is shown but left out of the pass. Its answers hold no window text; a stopped run continues. The rates are lower bounds on Claude's error where its labels are used, since facts cover the easiest moments.
4. Run `testset` once. It writes the frozen set to `~/.local/state/assieme/ladder/testset/` (the brain's data folder), leaves out Claude's labels of any cell the check fails, and lists the cells below the minimums; those always go to you. To rebuild, delete that folder by hand; `pools.json` beside it keeps every session's pool.

Agents started outside Assieme are not in the core, so their screens cannot be recorded. To label some, start those agents from Assieme for a while, or paste a screen into a file and ask for it to be added.
