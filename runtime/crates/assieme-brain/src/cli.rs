//! The `assieme` command (`asm cli …`).
//!
//! assieme            help
//! assieme status     one snapshot of team health
//! assieme team       start, list and stop a team from a preset
//! assieme quiet      quiet send: the asm stand-in on or off
//! assieme mcp        the MCP server for assistants and for agents in a team (stdio)
//! assieme serve      the brain as a background service
use crate::ladder::{certify, difficulty, moments, probes, reader, score, stretches, stuck, trainlog};
use crate::prelude::*;
use crate::{agenttools, preset, quiet, remote, status, team};
use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(
    name = "assieme",
    about = "Team health, what needs you, and one-key fixes. Commands give snapshots and reports.",
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Live health of each agent: working, stuck, waiting on you, ...
    Status {
        /// Agents with log activity in this window.
        #[arg(long, default_value_t = 12.0)]
        hours: f64,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        claude_dir: Option<PathBuf>,
        #[arg(long)]
        codex_dir: Option<PathBuf>,
        /// Show command arguments (off: program names only).
        #[arg(long)]
        show_text: bool,
    },
    /// Quiet send: put the asm stand-in on (or off) for your agents.
    Quiet { switch: Switch },
    /// Start, list and stop a team of agents from a preset.
    Team {
        #[command(subcommand)]
        cmd: TeamCmd,
    },
    /// The MCP server for assistants and for agents in a team (stdio).
    Mcp,
    /// The brain as a background service (the app talks to it).
    Serve,
    /// One request to this machine's brain: parameters as JSON on stdin, the reply on stdout.
    Call { method: String },
    /// Score the counting step against today's loop rule on recorded agent logs.
    #[command(hide = true)]
    LadderScore {
        #[arg(long)]
        claude_dir: Option<PathBuf>,
        #[arg(long)]
        codex_dir: Option<PathBuf>,
        /// Score this shadow log instead of replaying the recorded logs.
        #[arg(long, value_name = "FILE")]
        shadow: Option<PathBuf>,
        /// The person's own labels, one JSON object per line.
        #[arg(long, value_name = "FILE")]
        labels: Option<PathBuf>,
    },
    /// Rate each repository's difficulty from its earlier turns and measure how well that predicts an interruption.
    /// Prints counts and AUROCs only.
    #[command(hide = true)]
    LadderDifficulty {
        #[arg(long)]
        claude_dir: Option<PathBuf>,
        #[arg(long)]
        codex_dir: Option<PathBuf>,
        /// The brain's actions log (default: its own `actions.jsonl`).
        #[arg(long, value_name = "FILE")]
        actions: Option<PathBuf>,
    },
    /// Add the ladder's moments from past agent logs to a file. Prints counts only.
    #[command(hide = true)]
    LadderExport {
        #[arg(long)]
        claude_dir: Option<PathBuf>,
        /// Codex logs (default: its sessions and archived sessions).
        #[arg(long)]
        codex_dir: Option<PathBuf>,
        /// Only logs written in the last N days.
        #[arg(long, value_name = "N")]
        days: Option<f64>,
        /// A `record.py watch` file whose hook signals label the windows of their sessions, besides the brain's own
        /// `signals.jsonl` (repeatable).
        #[arg(long, value_name = "WATCH.jsonl")]
        signals: Vec<PathBuf>,
        #[arg(value_name = "OUT.jsonl")]
        out: Option<PathBuf>,
    },
    /// Write the ladder's settled alarm stretches, one row of numbers each, from past agent logs. Prints counts only.
    #[command(hide = true)]
    LadderStretches {
        #[arg(long)]
        claude_dir: Option<PathBuf>,
        /// Codex logs (default: its sessions and archived sessions).
        #[arg(long)]
        codex_dir: Option<PathBuf>,
        /// A public set with `claude` and `codex` folders of logs (repeatable).
        #[arg(long, value_name = "DIR")]
        public_dir: Vec<PathBuf>,
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
    },
    /// Write a labelled point at every Nth call of every turn of past agent logs, settled by the ladder's own rule.
    /// Prints counts only.
    #[command(hide = true)]
    LadderTurns {
        #[arg(long)]
        claude_dir: Option<PathBuf>,
        /// Codex logs (default: its sessions and archived sessions).
        #[arg(long)]
        codex_dir: Option<PathBuf>,
        /// A public set with `claude` and `codex` folders of logs (repeatable).
        #[arg(long, value_name = "DIR")]
        public_dir: Vec<PathBuf>,
        /// A point at every Nth call of a turn.
        #[arg(long, value_name = "N", default_value_t = crate::ladder::turns::EVERY)]
        every: usize,
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
    },
    /// Build the ladder's training log from past agent logs. Prints counts only.
    #[command(hide = true)]
    LadderTrainlog {
        #[command(subcommand)]
        cmd: TrainlogCmd,
    },
    /// The state reader's example prompts. Prints counts only.
    #[command(hide = true)]
    LadderReader {
        #[command(subcommand)]
        cmd: ReaderCmd,
    },
    /// Certify the stuck model's threshold per agent kind, or report on it. Prints counts, rates and intervals only.
    #[command(hide = true)]
    LadderStuck {
        #[command(subcommand)]
        cmd: StuckCmd,
        /// The folder of `weights.json`, `oof.jsonl` and the rest (default: `~/.local/state/assieme/ladder/stuck`).
        #[arg(long, value_name = "DIR", global = true)]
        state: Option<PathBuf>,
    },
    /// Ladder nudges: move a stage, approve the template wording, preview it, or report. Prints counts, rates and
    /// intervals only.
    #[command(hide = true)]
    LadderNudge {
        #[command(subcommand)]
        cmd: NudgeCmd,
        /// The state folder of `shadow-nudge.jsonl` and `ladder-stage.json` (default: the brain's; the staged pilot's
        /// to read its run).
        #[arg(long, value_name = "DIR", global = true)]
        state: Option<PathBuf>,
    },
    /// Ladder notifications: report what the attention rule would do and did, or move its stage. Prints counts only.
    #[command(hide = true)]
    LadderAttention {
        #[command(subcommand)]
        cmd: AttentionCmd,
        /// The state folder of `shadow-attention.jsonl` and `ladder-stage.json` (default: the brain's).
        #[arg(long, value_name = "DIR", global = true)]
        state: Option<PathBuf>,
    },
    /// Each acting rule's realised wrong-action rate and moves back to shadow, escalations per agent-hour, and the
    /// unsure rate. Prints counts and rates only.
    #[command(hide = true)]
    LadderDrift {
        #[command(subcommand)]
        cmd: DriftCmd,
        /// The state folder of the shadow logs and `ladder-drift.jsonl` (default: the brain's).
        #[arg(long, value_name = "DIR", global = true)]
        state: Option<PathBuf>,
    },
    /// The pause rules: replay recordings for B and K, report the shadow log, or move a rule's stage. Prints counts
    /// and rates only.
    #[command(hide = true)]
    LadderPause {
        #[command(subcommand)]
        cmd: PauseCmd,
        /// The state folder of `shadow-pause.jsonl` and `ladder-stage.json` (default: the brain's).
        #[arg(long, value_name = "DIR", global = true)]
        state: Option<PathBuf>,
    },
    /// The command line Assieme starts an agent with at the safe level, hooks included, as JSON: for the ladder's
    /// staged run (`replay/staged.py`).
    #[command(hide = true)]
    LadderArgv {
        #[arg(long)]
        agent: String,
        #[arg(long)]
        cwd: PathBuf,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
    },
}

#[derive(Clone, ValueEnum)]
enum Switch {
    On,
    Off,
    Status,
}

#[derive(Subcommand)]
enum ReaderCmd {
    /// Write `eval.jsonl` (settled public stretches), `train.jsonl` (training-log rows at an alarm) and `probes.jsonl`,
    /// one prompt per row, owner-only. Prints counts only.
    Export {
        #[arg(long)]
        claude_dir: Option<PathBuf>,
        /// Codex logs (default: its sessions and archived sessions).
        #[arg(long)]
        codex_dir: Option<PathBuf>,
        /// A public set with `claude` and `codex` folders of logs (repeatable).
        #[arg(long, value_name = "DIR")]
        public_dir: Vec<PathBuf>,
        /// A build of the training log (the folder holding `trainlog.jsonl`); needed without `--turns`, ignored with
        /// it.
        #[arg(long, value_name = "DIR")]
        trainlog: Option<PathBuf>,
        /// The frozen `probes.jsonl` (default: `<state>/ladder/probes/probes.jsonl`).
        #[arg(long, value_name = "FILE")]
        probes: Option<PathBuf>,
        /// Train on turn points of public sessions instead of the training log: up to N stuck and 4 × N progress,
        /// and every prompt without the alarm.
        #[arg(long, value_name = "N")]
        turns: Option<usize>,
        #[arg(long, value_name = "DIR")]
        out: PathBuf,
    },
    /// Score each prompt of an examples file through a running `llama-server` (p of stuck from the first token's
    /// probabilities). Prints counts, missing reads and latency only.
    Score {
        #[arg(long, value_name = "URL")]
        url: String,
        /// A file holding the server's API key (never printed).
        #[arg(long, value_name = "FILE")]
        key_file: PathBuf,
        /// `eval.jsonl` or `probes.jsonl` of the export.
        #[arg(long, value_name = "FILE")]
        examples: PathBuf,
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
    },
    /// Certify a threshold per agent kind on the reader's out-of-fold scores, and count the probes whose verdict
    /// differs from their control's. Prints counts only.
    Certify {
        #[arg(long, value_name = "FILE")]
        scores: PathBuf,
        /// The scored probes (`probes.jsonl` through `score`).
        #[arg(long, value_name = "FILE")]
        probes: Option<PathBuf>,
        /// The baseline's out-of-fold scores (default: `oof.jsonl` in the stuck state folder).
        #[arg(long, value_name = "FILE")]
        oof: Option<PathBuf>,
        /// The baseline's `groups.json` with the volume gate (default: the stuck state folder's).
        #[arg(long, value_name = "FILE")]
        groups: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
enum TrainlogCmd {
    /// Send builds not yet copied to the PC over SSH (`sftp`), oldest first. Waits when the PC does not answer.
    Copy {
        /// The SSH host name in `~/.ssh/config`.
        #[arg(long, default_value = "pc")]
        host: String,
        /// Where builds are (default: `<state>/ladder/trainlog`).
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// The stamp of a build whose cap removed more rows than its limit, which the owner has answered for.
        #[arg(long, value_name = "STAMP")]
        after_owner_review: Option<String>,
    },
    /// Freeze the private probe set from `triggers.json`: 96 trigger windows and 4 controls. Stays on this Mac.
    Probes {
        /// The folder of `triggers.json` and the probes (default: `<state>/ladder/probes`).
        #[arg(long, value_name = "DIR")]
        dir: Option<PathBuf>,
    },
    /// Write a new build of the training log from the owner's logs and the licensed public sets.
    Build {
        #[arg(long)]
        claude_dir: Option<PathBuf>,
        /// Codex logs (default: its sessions and archived sessions).
        #[arg(long)]
        codex_dir: Option<PathBuf>,
        /// A licensed public set, `NAME=DIR=LICENCE` (reads `DIR/claude` and `DIR/codex`) or
        /// `NAME=DIR=LICENCE=claude-code|codex` (reads DIR's logs as that kind); repeatable.
        #[arg(long, value_name = "NAME=DIR=LICENCE[=KIND]")]
        public: Vec<String>,
        /// A `record.py watch` file whose hook signals label the windows of their sessions (repeatable).
        #[arg(long, value_name = "WATCH.jsonl")]
        signals: Vec<PathBuf>,
        #[arg(long, value_name = "FILE")]
        claude_labels: Option<PathBuf>,
        /// The frozen test set's folder (default: `<state>/ladder/testset`).
        #[arg(long, value_name = "DIR")]
        testset: Option<PathBuf>,
        /// Where builds go (default: `<state>/ladder/trainlog`).
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum PauseCmd {
    /// For B in 2 to 10 and K in 3 to 11: would-pause counts per agent-hour and the wrong share. Writes nothing.
    Measure {
        #[arg(long)]
        claude_dir: Option<PathBuf>,
        #[arg(long)]
        codex_dir: Option<PathBuf>,
        /// Folders of public sessions, each holding `claude` and `codex`.
        #[arg(long)]
        public_dir: Vec<PathBuf>,
    },
    /// Per rule: shadow pauses, scored outcomes, wrong ones and whether the shadow target is met.
    Report,
    /// Move a rule to live (once its shadow target is met) or back to shadow.
    Stage {
        #[arg(value_parser = ["high_tokens", "keeps_acting"])]
        rule: String,
        #[arg(value_parser = ["shadow", "live"])]
        to: String,
    },
}

#[derive(Subcommand)]
enum DriftCmd {
    /// Per acting rule: settled outcomes, the newest block of 22 and moves back to shadow; escalations; unsure rate.
    Report,
}

#[derive(Subcommand)]
enum AttentionCmd {
    /// Move notifications to live (once the pass target is met) or back to shadow.
    Stage {
        #[arg(value_parser = ["shadow", "live"])]
        to: String,
    },
    /// Per kind: today's and the ladder's notifications per agent-hour, held, quiet, shown anyway, the harm share.
    Report,
}

#[derive(Subcommand)]
enum NudgeCmd {
    /// Move the nudges of one agent kind, or both, to a stage; refused while its target is not met.
    Stage {
        #[arg(value_parser = ["shadow", "arms", "live", "off"])]
        to: String,
        #[arg(long, value_parser = ["claude", "codex"])]
        kind: Option<String>,
    },
    /// Record the templates' wording, as `preview` shows it, as approved.
    ApproveWording,
    /// Every template filled from a recorded alarm, or an example where none is recorded.
    Preview,
    /// Per agent kind and arm: decisions, outcomes, intervals, the pass target and the harm stop.
    Report,
}

#[derive(Subcommand)]
enum StuckCmd {
    /// Check the weights against `parity.json`, then certify a threshold per kind and write `threshold.json`.
    Calibrate,
    /// Wrong-action rates and recall at the certified thresholds.
    Report,
    /// How the shadow log's acted decisions since a date turned out, per kind: counts and rates only.
    Realised {
        /// A date, `YYYY-MM-DD` (UTC); decisions are kept by when they were logged.
        #[arg(long)]
        since: String,
        /// The stuck decisions log (default: `shadow-stuck.jsonl` in the brain's state folder, not `--state`).
        #[arg(long, value_name = "FILE")]
        log: Option<PathBuf>,
        /// Codex logs, to tell a Codex agent's transcript from a Claude Code one (default: its sessions and archive).
        #[arg(long)]
        codex_dir: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum TeamCmd {
    /// Start every role in a preset folder (team.toml plus briefs).
    Start {
        preset: PathBuf,
        /// Sent to every agent after its brief.
        #[arg(long)]
        task: Option<String>,
        /// Start just this role (for example to retry it).
        #[arg(long, value_name = "ROLE")]
        only: Option<String>,
    },
    /// The agents of one team, or of every team.
    Status {
        name: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Stop every running agent of a team.
    Stop { name: String },
}

/// The command line Assieme starts `agent` with at the safe level in `cwd`, its hooks included.
fn ladder_argv(
    agent: &str,
    cwd: &Path,
    model: Option<String>,
    effort: Option<String>,
) -> Result<Vec<String>, crate::server::BrainError> {
    let role = crate::preset::Role {
        model,
        effort,
        level: Some("safe".into()),
        ask: true,
        ..crate::preset::Role::new("staged", agent)
    };
    crate::launch::argv(&role, true, Some(&cwd.to_string_lossy()), None, None, true)
}

pub fn main(args: Vec<String>) -> i32 {
    let cli = match Cli::try_parse_from(std::iter::once("assieme".to_string()).chain(args)) {
        Ok(cli) => cli,
        Err(e) => {
            let _ = e.print();
            return e.exit_code();
        }
    };
    let home = PathBuf::from(crate::rules::home());
    match cli.cmd {
        Cmd::Status { hours, json, claude_dir, codex_dir, show_text } => {
            let (claude, codex) = (
                claude_dir.unwrap_or(home.join(".claude/projects")),
                codex_dir.unwrap_or(home.join(".codex/sessions")),
            );
            let now = status::now_utc();
            let agents = status::collect(&claude, &codex, now, hours, show_text, status::running_cwds().as_ref(), None);
            print!("{}", if json { status::to_json(&agents, now) + "\n" } else { status::to_text(&agents, now) });
            0
        }
        Cmd::Quiet { switch } => quiet_command(&switch),
        Cmd::Team { cmd } => match team_command(cmd) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("assieme: {}", e.message);
                e.detail.iter().for_each(|d| eprintln!("{d}"));
                1
            }
        },
        Cmd::Mcp => crate::mcpserver::main(),
        Cmd::Serve => crate::run(vec![]),
        Cmd::Call { method } => remote::call_main(&method, None),
        Cmd::LadderScore { claude_dir, codex_dir, shadow, labels } => {
            let (claude, codex) = (
                claude_dir.unwrap_or(home.join(".claude/projects")),
                codex_dir.unwrap_or(home.join(".codex/sessions")),
            );
            print_json(score::run(&claude, &codex, shadow.as_deref(), labels.as_deref()))
        }
        Cmd::LadderDifficulty { claude_dir, codex_dir, actions } => {
            let (claude, codex) = (
                claude_dir.unwrap_or(home.join(".claude/projects")),
                codex_dir.unwrap_or(home.join(".codex/sessions")),
            );
            print_json(difficulty::run(&claude, &codex, &actions.unwrap_or_else(crate::live::log_path)))
        }
        Cmd::LadderArgv { agent, cwd, model, effort } => match ladder_argv(&agent, &cwd, model, effort) {
            Ok(argv) => {
                println!("{}", Value::from(argv));
                0
            }
            Err(e) => {
                eprintln!("assieme: {}", e.message);
                1
            }
        },
        Cmd::LadderTrainlog { cmd } => trainlog_command(cmd, &home),
        Cmd::LadderPause { cmd, state } => {
            use crate::ladder::pauserules;
            let dir = state.unwrap_or_else(crate::quiet::state_dir);
            let result = match cmd {
                PauseCmd::Measure { claude_dir, codex_dir, public_dir } => {
                    let logs = ladder_logs(&home, claude_dir, codex_dir, public_dir);
                    Ok(serde_json::to_string_pretty(&pauserules::measure(&logs)).unwrap_or_default())
                }
                PauseCmd::Report => {
                    Ok(serde_json::to_string_pretty(&pauserules::report(&dir, &crate::settings::load(None)))
                        .unwrap_or_default())
                }
                PauseCmd::Stage { rule, to } => serde_json::from_value(Value::from(to))
                    .map_err(|e| e.to_string())
                    .and_then(|to| pauserules::set_stage(&dir, &rule, to)),
            };
            print_text(result)
        }
        Cmd::LadderDrift { cmd: DriftCmd::Report, state } => {
            let dir = state.unwrap_or_else(crate::quiet::state_dir);
            // the hours since the first escalation the logs hold
            let first = [crate::attention::log_path(&dir), dir.join("shadow-pause.jsonl")]
                .iter()
                .filter_map(|f| crate::adapters::rows(f).first()?.get("at")?.as_str()?.parse::<Timestamp>().ok())
                .min();
            let dirs = [(home.join(".claude/projects"), "claude-code"), (home.join(".codex/sessions"), "codex")];
            let hours = first.map(|t| crate::attention::agent_hours_since(&dirs, t));
            let pauses = crate::ladder::drift::pause_outcomes(&dir);
            println!(
                "{}",
                serde_json::to_string_pretty(&crate::ladder::drift::report(&dir, &pauses, hours)).unwrap_or_default()
            );
            0
        }
        Cmd::LadderAttention { cmd, state } => {
            let dir = state.unwrap_or_else(crate::quiet::state_dir);
            let actions: Vec<Value> =
                crate::adapters::rows(&crate::live::log_path()).into_iter().map(Value::Object).collect();
            let result = match cmd {
                AttentionCmd::Stage { to } => serde_json::from_value(Value::from(to))
                    .map_err(|e| e.to_string())
                    .and_then(|to| crate::attention::set_stage(&dir, to, &actions)),
                AttentionCmd::Report => {
                    let first = crate::adapters::rows(&crate::attention::log_path(&dir))
                        .first()
                        .and_then(|r| r.get("at")?.as_str()?.parse::<Timestamp>().ok());
                    let dirs =
                        [(home.join(".claude/projects"), "claude-code"), (home.join(".codex/sessions"), "codex")];
                    let hours = first.map(|t| crate::attention::agent_hours_since(&dirs, t));
                    Ok(serde_json::to_string_pretty(&crate::attention::report(&dir, &actions, hours))
                        .unwrap_or_default())
                }
            };
            print_text(result)
        }
        Cmd::LadderNudge { cmd, state } => {
            use crate::ladder::nudge;
            let dir = state.unwrap_or_else(crate::quiet::state_dir);
            let result = match cmd {
                NudgeCmd::Stage { to, kind } => serde_json::from_value(Value::from(to))
                    .map_err(|e| e.to_string())
                    .and_then(|to| nudge::set_stage(&dir, to, kind.as_deref())),
                NudgeCmd::ApproveWording => nudge::approve_wording(&dir),
                NudgeCmd::Preview => Ok(nudge::preview(&dir)),
                NudgeCmd::Report => {
                    Ok(serde_json::to_string_pretty(&nudge::report(&dir, jiff::Timestamp::now())).unwrap_or_default())
                }
            };
            print_text(result)
        }
        Cmd::LadderStuck { cmd, state } => {
            let dir = state.unwrap_or_else(certify::default_dir);
            let result = match cmd {
                StuckCmd::Calibrate => certify::calibrate(&dir),
                StuckCmd::Report => certify::report(&dir),
                StuckCmd::Realised { since, log, codex_dir } => {
                    let codex = codex_dirs(&home, codex_dir);
                    format!("{since}T00:00:00Z")
                        .parse()
                        .map_err(|e| format!("--since {since}: {e}"))
                        .map(|since| stuck::realised_from(&log.unwrap_or_else(stuck::log_path), since, &codex))
                }
            };
            print_json(result)
        }
        Cmd::LadderStretches { claude_dir, codex_dir, public_dir, out } => {
            let logs = ladder_logs(&home, claude_dir, codex_dir, public_dir);
            print_json(stretches::export(&logs, &out))
        }
        Cmd::LadderTurns { claude_dir, codex_dir, public_dir, every, out } => {
            let logs = ladder_logs(&home, claude_dir, codex_dir, public_dir);
            print_json(crate::ladder::turns::export(&logs, every.max(1), &out))
        }
        Cmd::LadderReader {
            cmd: ReaderCmd::Export { claude_dir, codex_dir, public_dir, trainlog, probes, turns, out },
        } => {
            let logs = ladder_logs(&home, claude_dir, codex_dir, public_dir);
            let probes = probes.unwrap_or_else(|| crate::quiet::state_dir().join("ladder/probes/probes.jsonl"));
            print_json(reader::export(&logs, trainlog.as_deref(), &probes, turns, &out))
        }
        Cmd::LadderReader { cmd: ReaderCmd::Score { url, key_file, examples, out } } => {
            let key = std::fs::read_to_string(&key_file).map(|k| k.trim().to_string());
            print_json(
                key.map_err(|e| format!("{}: {e}", key_file.display()))
                    .and_then(|k| reader::score(&url, &k, &examples, &out)),
            )
        }
        Cmd::LadderReader { cmd: ReaderCmd::Certify { scores, probes, oof, groups, out } } => {
            let dir = certify::default_dir();
            let (oof, groups) = (oof.unwrap_or(dir.join("oof.jsonl")), groups.unwrap_or(dir.join("groups.json")));
            print_json(reader::certify(&scores, probes.as_deref(), &oof, &groups, &out))
        }
        Cmd::LadderExport { claude_dir, codex_dir, days, signals, out } => {
            let logs: Vec<_> =
                ladder_logs(&home, claude_dir, codex_dir, vec![]).into_iter().map(|(d, agent, _)| (d, agent)).collect();
            let out = out.unwrap_or_else(|| home.join(".local/share/assieme-dev/ladder/moments.jsonl"));
            let dir = crate::signals::file_path().parent().map(Path::to_path_buf).unwrap_or_default();
            let signals: Vec<PathBuf> = crate::signals::files(&dir).into_iter().chain(signals).collect();
            print_json(moments::export(&logs, days, &signals, &out))
        }
    }
}

/// The Codex log folders: the one given, or the live and the archived sessions.
fn codex_dirs(home: &Path, given: Option<PathBuf>) -> Vec<PathBuf> {
    given.map_or_else(|| vec![home.join(".codex/sessions"), home.join(".codex/archived_sessions")], |d| vec![d])
}

/// The logs a ladder command reads, as (folder, agent, public): the owner's Claude Code and Codex logs, then each
/// public set's `claude` and `codex` folders.
fn ladder_logs(
    home: &Path,
    claude_dir: Option<PathBuf>,
    codex_dir: Option<PathBuf>,
    public_dir: Vec<PathBuf>,
) -> Vec<(PathBuf, &'static str, bool)> {
    let mut logs = vec![(claude_dir.unwrap_or(home.join(".claude/projects")), "claude-code", false)];
    logs.extend(codex_dirs(home, codex_dir).into_iter().map(|d| (d, "codex", false)));
    for d in public_dir {
        logs.push((d.join("claude"), "claude-code", true));
        logs.push((d.join("codex"), "codex", true));
    }
    logs
}

/// Prints the report as JSON, or the error: the exit code.
fn print_json(result: Result<impl serde::Serialize, impl std::fmt::Display>) -> i32 {
    match result {
        Ok(report) => {
            println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("assieme: {e}");
            1
        }
    }
}

/// Prints the text, or the error: the exit code.
fn print_text(result: Result<impl std::fmt::Display, impl std::fmt::Display>) -> i32 {
    match result {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(e) => {
            eprintln!("assieme: {e}");
            1
        }
    }
}

/// Parses `NAME=DIR=LICENCE[=KIND]`.
fn public_input(spec: &str) -> Result<trainlog::Input, String> {
    let parts: Vec<&str> = spec.splitn(4, '=').collect();
    let (Some(name), Some(dir), Some(licence)) = (parts.first(), parts.get(1), parts.get(2)) else {
        return Err("--public wants NAME=DIR=LICENCE[=claude-code|codex]".into());
    };
    let agent = match parts.get(3).copied() {
        None => None,
        Some("claude-code") => Some("claude-code"),
        Some("codex") => Some("codex"),
        Some(_) => return Err("the kind of a --public set is claude-code or codex".into()),
    };
    Ok(trainlog::Input {
        dir: PathBuf::from(crate::quiet::expanduser(dir)),
        agent,
        set: (*name).into(),
        licence: Some((*licence).into()),
    })
}

fn trainlog_command(cmd: TrainlogCmd, home: &Path) -> i32 {
    let state = crate::quiet::state_dir().join("ladder");
    let result = match cmd {
        TrainlogCmd::Copy { host, out, after_owner_review } => {
            let out = out.unwrap_or(state.join("trainlog"));
            return match trainlog::copy(&out, &host, Path::new("sftp"), after_owner_review.as_deref()) {
                Ok(report) => {
                    println!("{report}");
                    0
                }
                Err(trainlog::CopyError::Waiting(_)) => {
                    println!("The PC did not answer. The copy waits; run this command again when the PC is on.");
                    75
                }
                Err(trainlog::CopyError::Failed(why)) => {
                    eprintln!("assieme: {why}");
                    1
                }
            };
        }
        TrainlogCmd::Probes { dir } => {
            let dir = dir.unwrap_or(state.join("probes"));
            probes::freeze(&dir.join("triggers.json"), &dir)
        }
        TrainlogCmd::Build { claude_dir, codex_dir, public, signals, claude_labels, testset, out } => (|| {
            let owner =
                |dir: PathBuf, agent| trainlog::Input { dir, agent: Some(agent), set: "owner".into(), licence: None };
            let mut logs = vec![owner(claude_dir.unwrap_or(home.join(".claude/projects")), "claude-code")];
            let codex = codex_dirs(home, codex_dir);
            logs.extend(codex.into_iter().map(|d| owner(d, "codex")));
            for spec in &public {
                logs.push(public_input(spec)?);
            }
            let dir = crate::signals::file_path().parent().map(Path::to_path_buf).unwrap_or_default();
            let b = trainlog::Build {
                logs,
                signals: crate::signals::files(&dir).into_iter().chain(signals).collect(),
                claude_labels: claude_labels
                    .unwrap_or(home.join(".local/share/assieme-dev/ladder/claude-labels.jsonl")),
                testset: testset.unwrap_or(state.join("testset")),
                pools: state.join("pools.json"),
                probes: state.join("probes/probes.jsonl"),
                out: out.unwrap_or(state.join("trainlog")),
                salt: crate::ladder::repos::salt(&crate::quiet::state_dir()),
                max_log_bytes: trainlog::MAX_LOG_BYTES,
            };
            trainlog::build(&b).map_err(|e| e.to_string())
        })(),
    };
    match result {
        Ok(report) => {
            println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
            if report["owner_repo_cap_stop"] == true || report["site_cap_stop"] == true {
                println!("A cap removed more of the rows than its limit allows. Report to the owner before copying.");
            }
            0
        }
        Err(e) => {
            eprintln!("assieme: {e}");
            1
        }
    }
}

fn team_command(cmd: TeamCmd) -> Result<(), BrainError> {
    let rt = Runtime::new("assieme", None);
    match cmd {
        TeamCmd::Stop { name } => println!("stopped {} agents", team::stop(&rt, &name)?),
        TeamCmd::Status { name, json } => {
            let rows = team::status(&rt, name.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
            } else if rows.is_empty() {
                println!("no Assieme teams running{}", name.map(|n| format!(" named {n}")).unwrap_or_default());
            }
            let s = |r: &Value, k: &str, or: &str| r[k].as_str().filter(|x| !x.is_empty()).unwrap_or(or).to_string();
            for r in rows.iter().filter(|_| !json) {
                println!(
                    "{:<20} {:<16} {:<6} {:<9} {}",
                    s(r, "team", ""),
                    s(r, "role", "?"),
                    s(r, "address", ""),
                    s(r, "state", ""),
                    s(r, "status", "-")
                );
            }
        }
        TeamCmd::Start { preset, task, only } => {
            let tm = preset::load(&preset, true)?;
            let ask = |question: &str| {
                eprint!("{question} [y/N] ");
                let mut line = String::new();
                std::io::stdin().read_line(&mut line).is_ok()
                    && matches!(line.trim().to_lowercase().as_str(), "y" | "yes")
            };
            let shown = preset.display();
            let before = only.as_ref().map(|role| {
                let labels = [(team::TEAM, &tm.name), (team::ROLE, role)].map(|(k, v)| (k.to_string(), v.clone()));
                agenttools::addresses(&rt.list(&labels.into(), true).unwrap_or_default())
            });
            let started = team::start(&tm, task.as_deref(), &rt, &ask, only.as_deref())?;
            agenttools::notes_follow(&rt, &tm.name, &before.unwrap_or_default(), &started);
            for s in started {
                let address = s.address.as_deref().map(|a| format!("  {a}")).unwrap_or_default();
                println!("{:<16} {}{address}", s.role, s.state);
                s.note.lines().for_each(|l| println!("    {l}"));
                match s.state.as_str() {
                    "needs-you" => println!(
                        "    open it: ASM_SESSION={} ASM_SOCKET={} asm attach {}\n    then: assieme team start {shown}",
                        rt.session,
                        rt.sock.display(),
                        s.address.as_deref().unwrap_or("")
                    ),
                    "exited" | "not-reporting" => println!("    retry: assieme team start {shown} --only {}", s.role),
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

fn quiet_command(switch: &Switch) -> i32 {
    match switch {
        Switch::On => match quiet::install() {
            Ok(dir) => println!(
                "Quiet send is installed.\n\nAgents pick it up when their PATH starts with this folder. Add this line to the script that starts your\nagents, before it starts them, then restart them:\n\n    export PATH=\"{}:$PATH\"\n\nNothing changes until you also mark a pair quiet in the app.\nUndo with `assieme quiet off`.",
                dir.display()
            ),
            Err(e) => {
                eprintln!("assieme: couldn't install quiet send: {e}");
                return 1;
            }
        },
        Switch::Off => {
            quiet::uninstall();
            println!(
                "Quiet send is off: the asm stand-in is removed. Held notes are still delivered while assieme runs."
            );
        }
        Switch::Status => {
            let pairs: Vec<String> =
                quiet::pairs().iter().filter_map(|p| p["label"].as_str().map(String::from)).collect();
            let yes = |b: bool| if b { "yes" } else { "no" };
            println!("stand-in installed: {}", yes(quiet::shim_dir().join("asm").exists()));
            println!("deliverer running: {}", yes(quiet::deliverer_alive(None)));
            println!("quiet pairs: {}", if pairs.is_empty() { "none".into() } else { pairs.join(", ") });
            println!("notes held: {}", quiet::held().values().map(Vec::len).sum::<usize>());
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladder_argv_starts_each_agent_with_its_hooks_model_and_effort() {
        let cwd = Path::new("/tmp/staged-x");
        let claude = ladder_argv("claude", cwd, Some("haiku".into()), Some("low".into())).unwrap().join(" ");
        assert!(claude.contains("--settings {\"hooks\""), "{claude}");
        assert!(claude.contains("--model haiku") && claude.contains("--effort low"));
        assert!(claude.contains("--permission-mode default")); // the safe level: every tool asks
        let codex = ladder_argv("codex", cwd, Some("m".into()), None).unwrap().join(" ");
        assert!(codex.contains("hooks.PreToolUse=") && codex.contains("hooks.PermissionRequest="));
        assert!(codex.contains("-m m") && codex.contains("--sandbox workspace-write"));
        assert!(codex.contains("approval_policy=\"on-request\""));
    }
}
