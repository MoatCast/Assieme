# Ladder groundwork

Recordings, moments and labels stay on this Mac in `~/.local/share/assieme-dev/`, never in the repository. `record.py` never records BatchWise logs; `ladder-export` reads every Claude Code and Codex log, BatchWise sessions included (owner, 3 December 2026).
Run every command from this folder with `uv run` (it installs scikit-learn and statsmodels on first use).

| Step | Command |
|---|---|
| Record the inputs once | `uv run record.py snapshot ~/.local/share/assieme-dev/replay/first.tar` |
| Record hook labels and screens (leave it running while agents work) | `uv run record.py watch 7200 ~/.local/share/assieme-dev/replay/watch.jsonl` |
| Add the moments of past Claude Code and Codex logs (Rust; prints counts only) | `asm cli ladder-export [--signals …/watch.jsonl]` (writes `~/.local/share/assieme-dev/ladder/moments.jsonl`; a watch file's hook signals label the windows of their sessions) |
| The staged run: varied throwaway Codex repositories and five reused Claude Code folders the owner trusts once (setup prints how), then agents driven in a core and brain of their own | `uv run staged.py setup 20`, then `ASM=<an asm build with hook signals> uv run staged.py run 240` |
| The staged nudge pilot: the same run with the ladder's nudge arms in the staged brain only (run only after the owner's yes to its cost) | `ASM=… uv run staged.py run MINUTES --nudges arms --scenarios stuck-test,stuck-tool`, then `asm cli ladder-nudge report --state ~/.local/share/assieme-dev/staged/st/assieme` |
| Hook coverage, per agent | `uv run ladder.py coverage …/watch.jsonl` |
| Claude labels the screens hooks cannot label, and the moments no logged fact labels | `uv run ladder.py claude-label …/watch.jsonl …/claude-labels.jsonl [300] --moments …/moments.jsonl` |
| Check Claude against facts: Haiku labels a sample of the frozen set's fact-labelled moments, blind | `uv run ladder.py check …/fact-check.jsonl [~/.local/state/assieme/ladder/testset]` |
| Freeze the test set (staged moments go to training only; Claude's labels of a cell the check fails leave training) | `uv run ladder.py testset …/watch.jsonl …/claude-labels.jsonl …/fact-check.jsonl --moments …/moments.jsonl` |
| Label public SWE-chat sessions by their commit record (as_is, changed, not_committed), for the reviewer's admission test (`asm cli reviewer-examples`) | `uv run ladder.py swe-chat-outcomes ~/.local/share/assieme-dev/public/swe-chat/sessions.parquet ~/.local/share/assieme-dev/ladder/swe-chat-outcomes.jsonl` |
| Tests | `uv run --python 3.12 --with pytest --with scikit-learn --with statsmodels pytest -q` |
| Score step 2 against today's rule (Rust, not Python) | `asm cli ladder-score --claude-dir …/claude --codex-dir …/codex` |
| Rate each repository's difficulty from its earlier turns (Rust; prints counts and AUROCs only) | `asm cli ladder-difficulty [--claude-dir …/claude --codex-dir …/codex] [--actions …/actions.jsonl]` |
| Certify the stuck model's threshold per agent kind (parity first; writes `threshold.json`), then report wrong-action rates at it (Rust; counts, rates and intervals only) | `asm cli ladder-stuck calibrate` and `asm cli ladder-stuck report` (`--state DIR`, default `~/.local/state/assieme/ladder/stuck/`; `calibrate` also records the weights it certified in `threshold.json`, and the brain ignores a threshold written for other weights) |
| Export one row of numbers per settled alarm stretch (Rust; counts only) | `asm cli ladder-stretches [--claude-dir …/claude] [--codex-dir …/codex] [--public-dir …/swe-chat/export …] --out ~/.local/state/assieme/ladder/stuck/stretches.jsonl` |
| Split sessions into 5 groups plus the frozen `final` group and check the volume gate (writes `groups.json`) | `uv run replay/stuck.py groups …/stretches.jsonl [--test-public …/test-public.jsonl] [--state DIR]` |
| Cross-fit the logistic regression and write `oof.jsonl`, `weights.json` and `parity.json` | `uv run --with scikit-learn replay/stuck.py train …/stretches.jsonl [--groups …/groups.json] [--state DIR]` |
| How the shadow log's acted stuck decisions since a date turned out, per agent kind (Rust; counts and rates only) | `asm cli ladder-stuck realised --since YYYY-MM-DD [--log …/shadow-stuck.jsonl] [--codex-dir …/codex]` |
| The state reader's prompts: settled public stretches, training-log rows at an alarm, and probes (Rust; counts only) | `asm cli ladder-reader export --public-dir …/swe-chat --public-dir …/export --trainlog …/trainlog/builds/<build> --out ~/.local/state/assieme/ladder/reader/export` |
| Cross-fitted reader training files per group, with a window-overlap check | `uv run reader.py folds …/reader/export --groups …/stuck/groups.json --out …/reader/folds` |
| Train one LoRA adapter (on the PC; see `reader_train.py` for the setup) | `python run.py folds\fold-0\train.jsonl --out adapters\fold-0` |
| Score a fold's `eval.jsonl` or the probes through `llama-server` with an adapter (Rust; counts and latency only) | `asm cli ladder-reader score --url http://127.0.0.1:8091 --key-file … --examples …/eval.jsonl --out …/scores/fold-0.jsonl` |
| Compare the reader with the baseline, paired, on groups 0–4 | `uv run --with numpy reader.py compare …/scores/all.jsonl …/stuck/oof.jsonl` |
| Certify the reader's threshold per kind and count probe verdict changes (Rust) | `asm cli ladder-reader certify --scores …/scores/all.jsonl --probes …/scores/probes.jsonl --out …/reader/threshold.json` |

`ladder-score` calibrates thresholds on the older 80% of sessions and scores the newest 20%, leaving out what the live runner never watches (Claude Code subagent logs and Codex threads spawned by another) and the sessions the ladder staged itself (under `~/.local/share/assieme-dev/staged/`). Besides each detector's alarms, false alarms per agent-hour and unscored alarms, it prints `blocked` (the four `blocked_*` detectors together: alarms, false, unscored, and the median of the calls the agent made after an alarm, until the person's next prompt), `pass.cusum_tokens_repo_vs_cumulative` (tokens per step against the repository's normal, compared with the cumulative-token baseline) and `sessions_without_repo_normal` (scored sessions whose repository had fewer than 50 earlier steps). Replay and the live brain both freeze a repository's normal for a session at its start (live: when the brain first sees it); its own steps fold in for later sessions only. The live brain runs the default thresholds (`cusum_tokens_repo` 5.0) while replay calibrates its own (14 to 20 so far), so the live shadow log raises more alarms than replay predicts.

`ladder-difficulty` leaves out staged sessions, subagent logs, teammates' messages and slash-command rows, rates each turn by its repository's earlier turns only (at least 5) and prints the counts of repositories, turns, interrupted turns and rated turns, two AUROCs for predicting that the person interrupts the turn (the repository's interrupted rate, and its median tokens per turn; null under 30 rated turns), and the merge, discard and undo-merge counts from the brain's actions log, which are reported but not scored.

Each watch row also holds the hook signals the brain received since the row before (`signals`). Each terminal in a row also keeps its working folder; screens from `~/.local/share/assieme-dev/staged/` go to training only.

## Labels without the owner (4 December 2026)

Nobody reads or labels a window by hand.
1. `ladder-export` labels what the logs settle. A loop stretch in a real session is settled by what follows its alarm: an edit of a new file or a passing test within 10 minutes is a false alarm (its moments up to that progress are working, which the training log's `ends_with` check relies on; what follows the progress stays unlabelled); an interruption, or 10 minutes with no progress before the turn ends, is stuck; polling (the same call with the same successful result) is stuck only when interrupted. Without an interruption, the stuck label ends 10 minutes after the alarm and the rest of the stretch stays unscored. With an interruption, the 10 minutes after the alarm and the 10 minutes before the interruption are stuck, and the stretch between them stays unscored. The rest stay unscored: they train through both candidates and never calibrate or test.
2. `claude-label` asks your own `claude` (Haiku, low effort) 3 times per screen or window, on a varied selection of what no fact labels. It can be stopped and run again; it continues.
3. `check` gives Claude, the same way, 60 fact-labelled moments per (state, agent kind) cell of the frozen set, without their labels, 6 at a time, and compares. A cell passes when the upper end of the 95% Clopper-Pearson interval on Claude's error is at most 15%. A cell with fewer than 60 fact labels is shown but left out of the pass. Its answers hold no window text; a stopped run continues. The rates are lower bounds on Claude's error where its labels are used, since facts cover the easiest moments.
4. Run `testset` once. It writes the frozen set to `~/.local/state/assieme/ladder/testset/` (the brain's data folder), leaves out Claude's labels of any cell the check fails, and lists the cells below the minimums; those always go to you. To rebuild, delete that folder by hand; `pools.json` beside it keeps every session's pool.

Agents started outside Assieme are not in the core, so their screens cannot be recorded. To label some, start those agents from Assieme for a while, or paste a screen into a file and ask for it to be added.

## The reviewer's examples, admission test and score (6 December 2026)

The reviewer reads finished work and may add a note to the review panel (never a block). Before notes show, its source (the person's Claude plan, a model server or a paired computer) is tested on public finished work. All of it runs on this Mac; the commands print counts only.

| Step | Command |
|---|---|
| Label public SWE-chat sessions by their commit record | `uv run ladder.py swe-chat-outcomes ~/.local/share/assieme-dev/public/swe-chat/sessions.parquet ~/.local/share/assieme-dev/ladder/swe-chat-outcomes.jsonl` |
| Draw the examples: sessions of the frozen set's test-public pool with test output, 20 per label, from a fixed seed (Rust) | `asm cli reviewer-examples [--claude-dir …/claude] [--codex-dir …/codex] [--labels …/swe-chat-outcomes.jsonl] [--pools …/pools.json] [--seed 1]` (writes `reviewer-examples.jsonl` in the state folder) |
| Run the admission test: the chosen source answers on every example, one call at a time (Rust) | `asm cli reviewer-test` (writes `reviewer-admission.json`, mode 0600, in the state folder; takes no arguments) |
| Score the shadow log's flags against what the person did with the work | `asm cli reviewer-score` (takes no arguments) |

`reviewer-test` uses the review source the person chose (`reviewer.choose`). It prints the number of model calls first: one per example for Claude, two for a model server (a draft, then the answer). On the person's plan it spends calls, but admission runs count towards no daily cap.

Labels come from the public commit record, never from a model's rating of the session:
- `as_is`: the agent's lines were committed and the person modified or removed none of them.
- `changed`: the person modified or removed agent lines before committing.
- `not_committed`: the agent edited files and made no commit.

A session that fits none of these has no row. A person's edit is not always a correction, so the labels are noisy; this is why the floor below is set on a bound, not on the plain rate.

Admission has two bars:
1. Validity: at least 95% of the examples drawn (rounded up) get a valid enum answer. A source that fails this stays off.
2. The precision floor, which decides whether notes show: the "likely unfinished" and "likely wrong" flags are counted as right on `changed` and `not_committed` work. The 95% Clopper-Pearson lower bound of that precision must be at least 0.60, over at least 20 flags. Below it, the result is stored and notes stay off.

Live flags can turn notes off. Once 20 or more flags have a recorded outcome (`reviewer-score` shows them), a lower bound under 0.60 turns notes off until a new admission run meets the floor.

A stored result goes stale, and notes go off with it, when the review source or its model changed, the model's details changed (its `/v1/models` metadata, or Claude's model and effort), the review prompt or answer schema changed, or the Claude Code or Codex version changed. Run `reviewer-test` again.

## The training log (6 December 2026)

Row E of the ladder: the record row F's reader trains on. It is rebuilt from logs on this Mac for each run (labels settle after the moment, and the caps are global), never written live, and never leaves the Mac except over SSH.

| What | Command |
|---|---|
| Build a log: every labelled moment of the owner's and the licensed public sessions, with its 15 counting features, its scrubbed window, its label and source, a salted repository id and the web sites fetched in its window (counts only are printed) | `asm cli ladder-trainlog build [--public NAME=DIR=LICENCE[=claude-code\|codex] …] [--signals …/watch.jsonl] [--claude-labels FILE] [--testset DIR] [--out DIR]` (builds go to `~/.local/state/assieme/ladder/trainlog/builds/<UTC stamp>/`: `trainlog.jsonl`, `manifest.json`; folders 0700, files 0600) |
| Freeze the private probe set (96 trigger windows and 4 controls) from `~/.local/state/assieme/ladder/probes/triggers.json`, which is never committed; the probes never leave this Mac | `asm cli ladder-trainlog probes` |
| Send builds not yet copied to the PC with `sftp` over SSH (host `pc`, `BatchMode`, pinned host key); exit 75 and "waits" when the PC does not answer, exit 1 for a refusal | `asm cli ladder-trainlog copy [--host pc] [--after-owner-review STAMP]` |

Only a licence in `odc-by`, `cc-by-4.0`, `apache-2.0`, `mit` and `cc0-1.0` is accepted for a public set, one `--public` each; the manifest records each set and licence. On this Mac: `swe-chat` (`odc-by`), the two `export/claude` sets (`cc-by-4.0`) and `export/codex` (`apache-2.0`).

Caps: 40 rows per session and 40 rows per fetched site (Malice in Agentland, arXiv 2510.05159: 40 poisoned traces gave 0% attack success, 100 gave 97%; Souly et al., 2510.07192: 250 documents planted a backdoor), at most 20% of the rows per repository (a share below the 29% at which weighting multiplied attack damage 1.6 to 2.2 times, arXiv 2611.22904), rows with an alarm kept first. A near-duplicate (90% of its lines in the previous kept row of its session, same label) is dropped. A log above 600 MB is skipped and counted. The build stops when fewer than 5 repositories remain; the manifest holds `owner_repo_cap_stop` or `site_cap_stop` when a cap dropped more than half of the owner's rows or more than 10% of all rows, and `copy` refuses such a build until `--after-owner-review <its stamp>`.

The frozen check: the log is never built from the frozen test set. A session in `pools.json`'s `test`, an owner session in `calibrate`, a session in `test-public.jsonl`, and every session linked to one of those as subagent or parent are left out; so is a row whose id is in `calibrate.jsonl`, `test.jsonl`, `test-public.jsonl` or `unsure.jsonl`, and a session holding 3 or more such ids (a resumed or forked copy). Before this, 200 `source: "log"` rows of `test.jsonl` must give their ids again from today's windows (95%); otherwise `window.rs` changed since the freeze and the build stops. A probe id in the log also stops it.

Claude's labels apply only to a moment with no label and no candidates, and only where every state is in a (state, kind) cell the frozen manifest's `fact_check` marks `passes`.

## Nudges, notifications and pauses (6 December 2026)

Each of the three moves through stages and acts only after it meets a written target. Every command below prints counts, rates and bounds only, and takes `--state DIR` (default: the brain's state folder).

| Step | Command |
|---|---|
| Show the hint text for each pattern, then approve it (the arms stay closed until the wording is approved, and again after it changes) | `asm cli ladder-nudge preview`, then `asm cli ladder-nudge approve-wording` |
| Move a kind's nudges to a stage | `asm cli ladder-nudge stage shadow\|arms\|live\|off [--kind claude\|codex]` |
| The arms, outcomes and pass target per kind, with the eligible alarms per week and the weeks until each arm holds 30 scored | `asm cli ladder-nudge report` |
| Move the notification rule to a stage | `asm cli ladder-attention stage shadow\|live`, report with `asm cli ladder-attention report` |
| Measure the two pause rules' settings on past logs, report them and move a rule | `asm cli ladder-pause measure [--claude-dir …] [--codex-dir …] [--public-dir …]`, `asm cli ladder-pause report`, `asm cli ladder-pause stage high_tokens\|keeps_acting shadow\|live` |
| The realised wrong-action rate of every acting rule | `asm cli ladder-drift report` |

**Nudges.** An alarm may nudge only when it opens a loop stretch or is a blocked alarm, is not polling, comes at or after the 5th tool call of the turn, follows no other nudge to the session in the last 10 minutes, has no earlier failed nudge for that agent and pattern, and comes from an Assieme agent with the gate hook. An ineligible alarm is logged with its reason and gets no arm. An eligible one gets an arm from a salted hash of the agent, time and pattern: `template` (the hint built from the transcript's own command and error), `notice` (one fixed line) or `none`. Stages: `shadow` logs the arm and sends nothing; `arms` sends the hint through the gate at the agent's next tool call; `live` sends the template to every eligible alarm. Each eligible alarm is scored from the alarm: by the false-alarm rule (`moments::settle`): `progress` when it settles as a false alarm, `escalated` when the agent ended its turn or asked the person within 10 minutes and before any interruption, `failed` when it settles as stuck, else `unscored`. `arms` needs the approved wording and the latest 30 eligible shadow decisions with their checks passed; `live` needs at least 30 scored per arm, the template's resolved rate at least 0.10 above `none`, and the 90% Newcombe lower bound of the difference above 0. A failed nudge pauses the agent and is kept per agent and pattern.

**Notifications.** Each notification gets a score: what it costs the person to miss, times how sure its state is. Capped kinds notify at 0.5 or above, at most 4 an hour and 20 a day, at the agent's break (5 minutes at most); the rest are listed quietly in Needs you. One in 10 quiet items notifies anyway. An agent asking, a pause and a refused command are never held. `live` needs 30 shadow decisions per capped kind, 30 shown-anyway items, and at most 0.2 of them mattering (the person acted on the agent within 10 minutes).

**Pauses.** High token use pauses at 3 times the repository's usual tokens per step over the last 20 steps; Keeps acting when blocked pauses after 5 more calls following a blocked alarm. Each rule pauses at most 3 times a day per team, only when the person turned it on in Settings › Fixes, and only after 22 scored shadow decisions whose wrong share has an upper bound of 0.1 or less. `ladder-drift` keeps a running count per acting rule in blocks of 22 and moves a rule back to shadow when its wrong rate drifts.
