//! The `assieme` command (`asm cli …`).
//!
//! assieme            help
//! assieme status     one snapshot of team health
//! assieme team       start, list and stop a team from a preset
//! assieme quiet      quiet send: the asm stand-in on or off
//! assieme mcp        the MCP server for assistants and for agents in a team (stdio)
//! assieme serve      the brain as a background service
use crate::ladder::counting::Thresholds;
use crate::ladder::{certify, difficulty, moments, probes, reader, score, shadow, stretches, stuck, trainlog};
use crate::prelude::*;
use crate::serve::tracked;
use crate::server::{Handler, Loop};
use crate::{
    actions, activity, bridge, bringover, connect, live, machine, menubar, newteam, preset, preview, quiet, remote,
    review,
};
use crate::{schedule, scripts, serve, settings, setup, status, tasks, team, teammap};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use std::collections::BTreeMap;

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
            match score::run(&claude, &codex, shadow.as_deref(), labels.as_deref()) {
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
        Cmd::LadderDifficulty { claude_dir, codex_dir, actions } => {
            let (claude, codex) = (
                claude_dir.unwrap_or(home.join(".claude/projects")),
                codex_dir.unwrap_or(home.join(".codex/sessions")),
            );
            match difficulty::run(&claude, &codex, &actions.unwrap_or_else(crate::live::log_path)) {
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
                    let codex = codex_dir
                        .map(|d| vec![d])
                        .unwrap_or_else(|| vec![home.join(".codex/sessions"), home.join(".codex/archived_sessions")]);
                    let mut logs = vec![(claude_dir.unwrap_or(home.join(".claude/projects")), "claude-code", false)];
                    logs.extend(codex.into_iter().map(|d| (d, "codex", false)));
                    for d in public_dir {
                        logs.push((d.join("claude"), "claude-code", true));
                        logs.push((d.join("codex"), "codex", true));
                    }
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
        Cmd::LadderStuck { cmd, state } => {
            let dir = state.unwrap_or_else(certify::default_dir);
            let result = match cmd {
                StuckCmd::Calibrate => certify::calibrate(&dir),
                StuckCmd::Report => certify::report(&dir),
                StuckCmd::Realised { since, log, codex_dir } => {
                    let codex = codex_dir.map_or_else(
                        || vec![home.join(".codex/sessions"), home.join(".codex/archived_sessions")],
                        |d| vec![d],
                    );
                    format!("{since}T00:00:00Z")
                        .parse()
                        .map_err(|e| format!("--since {since}: {e}"))
                        .map(|since| stuck::realised_from(&log.unwrap_or_else(stuck::log_path), since, &codex))
                }
            };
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
        Cmd::LadderStretches { claude_dir, codex_dir, public_dir, out } => {
            let codex = codex_dir
                .map(|d| vec![d])
                .unwrap_or_else(|| vec![home.join(".codex/sessions"), home.join(".codex/archived_sessions")]);
            let mut logs = vec![(claude_dir.unwrap_or(home.join(".claude/projects")), "claude-code", false)];
            logs.extend(codex.into_iter().map(|d| (d, "codex", false)));
            for d in public_dir {
                logs.push((d.join("claude"), "claude-code", true));
                logs.push((d.join("codex"), "codex", true));
            }
            match stretches::export(&logs, &out) {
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
        Cmd::LadderTurns { claude_dir, codex_dir, public_dir, every, out } => {
            let codex = codex_dir
                .map(|d| vec![d])
                .unwrap_or_else(|| vec![home.join(".codex/sessions"), home.join(".codex/archived_sessions")]);
            let mut logs = vec![(claude_dir.unwrap_or(home.join(".claude/projects")), "claude-code", false)];
            logs.extend(codex.into_iter().map(|d| (d, "codex", false)));
            for d in public_dir {
                logs.push((d.join("claude"), "claude-code", true));
                logs.push((d.join("codex"), "codex", true));
            }
            match crate::ladder::turns::export(&logs, every.max(1), &out) {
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
        Cmd::LadderReader {
            cmd: ReaderCmd::Export { claude_dir, codex_dir, public_dir, trainlog, probes, turns, out },
        } => {
            let codex = codex_dir
                .map(|d| vec![d])
                .unwrap_or_else(|| vec![home.join(".codex/sessions"), home.join(".codex/archived_sessions")]);
            let mut logs = vec![(claude_dir.unwrap_or(home.join(".claude/projects")), "claude-code", false)];
            logs.extend(codex.into_iter().map(|d| (d, "codex", false)));
            for d in public_dir {
                logs.push((d.join("claude"), "claude-code", true));
                logs.push((d.join("codex"), "codex", true));
            }
            let probes = probes.unwrap_or_else(|| crate::quiet::state_dir().join("ladder/probes/probes.jsonl"));
            match reader::export(&logs, trainlog.as_deref(), &probes, turns, &out) {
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
        Cmd::LadderReader { cmd: ReaderCmd::Score { url, key_file, examples, out } } => {
            let key = std::fs::read_to_string(&key_file).map(|k| k.trim().to_string());
            match key
                .map_err(|e| format!("{}: {e}", key_file.display()))
                .and_then(|k| reader::score(&url, &k, &examples, &out))
            {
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
        Cmd::LadderReader { cmd: ReaderCmd::Certify { scores, probes, oof, groups, out } } => {
            let dir = certify::default_dir();
            let (oof, groups) = (oof.unwrap_or(dir.join("oof.jsonl")), groups.unwrap_or(dir.join("groups.json")));
            match reader::certify(&scores, probes.as_deref(), &oof, &groups, &out) {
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
        Cmd::LadderExport { claude_dir, codex_dir, days, signals, out } => {
            let codex = codex_dir
                .map(|d| vec![d])
                .unwrap_or_else(|| vec![home.join(".codex/sessions"), home.join(".codex/archived_sessions")]);
            let mut logs = vec![(claude_dir.unwrap_or(home.join(".claude/projects")), "claude-code")];
            logs.extend(codex.into_iter().map(|d| (d, "codex")));
            let out = out.unwrap_or_else(|| home.join(".local/share/assieme-dev/ladder/moments.jsonl"));
            let dir = crate::signals::file_path().parent().map(Path::to_path_buf).unwrap_or_default();
            let signals: Vec<PathBuf> = crate::signals::files(&dir).into_iter().chain(signals).collect();
            match moments::export(&logs, days, &signals, &out) {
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
            let codex = codex_dir
                .map_or_else(|| vec![home.join(".codex/sessions"), home.join(".codex/archived_sessions")], |d| vec![d]);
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
            for s in team::start(&tm, task.as_deref(), &rt, &ask, only.as_deref())? {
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

/// A handler that reads its params as `P`; a missing one is the reply's error.
fn typed<P: DeserializeOwned>(f: impl Fn(P) -> Result<Value, BrainError> + Send + Sync + 'static) -> Handler {
    Box::new(move |p, _| f(serde_json::from_value(p).map_err(|e| BrainError::new(e.to_string()))?))
}

#[derive(Deserialize)]
struct Origin {
    tool: String,
    label: String,
}

/// `team.start` and what comes with a team brought over (step 30): `scripts`, `allow_scripts`, `cards` and `origin`.
#[derive(Deserialize)]
struct StartTeam {
    project: String,
    task: String,
    roles: Vec<Value>,
    practices: Value,
    name: Option<String>,
    scripts: Option<BTreeMap<String, String>>,
    #[serde(default)]
    allow_scripts: Vec<String>,
    #[serde(default)]
    cards: Vec<Value>,
    origin: Option<Origin>,
}

/// The brain's methods and its 15-second loop, as `serve` ran them. `asm brain` takes these at the cutover.
pub fn brain() -> (Arc<Methods>, Loop, Loop) {
    let home = PathBuf::from(crate::rules::home());
    let (claude, codex) = (home.join(".claude/projects"), home.join(".codex/sessions"));
    let (rt, teams) = (Runtime::new("assieme", None), newteam::teams_dir());
    let scheduled = || schedule::load().iter().filter_map(|x| x["team"].as_str().map(String::from)).collect();
    let starter = Arc::new(Starter::new(rt.clone(), teams.clone(), Box::new(scheduled)));
    // the gate hook and the ladder's nudges: the Runner decides, the brain acts, the gate answers the hook
    let (gate, outbox) = (crate::gate::Gate::default(), Arc::new(crate::ladder::nudge::Outbox::default()));
    let brain = Arc::new(
        Brain::new(claude.clone(), codex.clone(), rt.clone(), starter.clone(), Arc::new(Answers::new()))
            .with_nudges(gate.clone(), outbox.clone()),
    );
    let reviews = Arc::new(review::Review::new(rt.clone(), teams));
    activity::register_merge(reviews.clone());
    let previews = Arc::new(preview::Previews::new(reviews.clone()));
    previews.stop_left_behind();
    let stopper = previews.clone();
    reviews.set_on_archive(Box::new(move |team, role| stopper.stop(team, role))); // archiving a review stops its preview
    let menu = Arc::new(menubar::Menubar::new(brain.clone(), reviews.clone()));
    let watching = {
        let menu = menu.clone();
        move || menu.app_watching(None)
    };
    let announce = {
        let watching = watching.clone();
        move |title: &str, body: &str| {
            if !watching() {
                live::notify(title, body)
            }
        }
    };
    let (start, records) = (starter.clone(), starter.clone());
    let sched = Arc::new(schedule::Scheduler::new(
        rt.clone(),
        Box::new(move |p, t, r, pr, n| start.start(p, t, r, pr, n, None, &[])),
        Box::new(move || records.records()),
        Some(Box::new(announce)),
    ));
    let tools = Arc::new(crate::mcptools::Tools::new(rt.clone(), brain.clone(), starter.clone(), Some(sched.clone())));
    let me = tools.clone();
    let board = Arc::new(tasks::Board::new(brain.clone(), reviews.clone(), Box::new(move |a| me.me(a).ok())));
    let remotes = Arc::new(remote::Remotes::new(rt.clone()));

    let mut table: Handlers = vec![];
    let snapshot = {
        let (rt, starter, tools, sched) = (rt.clone(), starter.clone(), tools.clone(), sched.clone());
        let (claude, codex) = (claude.clone(), codex.clone());
        move |_: Value, _: &_| {
            let now = status::now_utc();
            let mut out = serve::snapshot(&claude, &codex, now, &rt, starter.records())?;
            out["draft"] = json!(tools.draft_next());
            out["scheduled_teams"] = json!(sched.run_teams());
            Ok(out)
        }
    };
    table.push(("brain.snapshot", Box::new(snapshot)));
    let running = starter.clone();
    table.push((
        "project.check",
        typed(move |p: BTreeMap<String, String>| {
            let path = p.get("path").map_or("", String::as_str);
            let mut out = newteam::project_check(path);
            if out["ok"] == true {
                out["running_team"] = json!(running.running_in(path));
            }
            Ok(out)
        }),
    ));
    table.push(("team.presets", Box::new(|_, _| Ok(newteam::presets(None)))));
    let start_team = {
        let remember = previews.clone();
        typed(move |p: StartTeam| {
            let (mut roles, mut skipped) = (p.roles, vec![]);
            if let Some(o) = &p.origin {
                (roles, skipped) = bringover::not_running(&roles, &o.tool);
            }
            let scripts = p.scripts.unwrap_or_default();
            let mut got = starter.start(
                &p.project,
                &p.task,
                &newteam::one_lead(&roles),
                &p.practices,
                p.name.as_deref(),
                Some(&scripts),
                &p.allow_scripts,
            )?;
            let team_name = got["team"].as_str().unwrap_or("").to_string();
            tasks::fresh(&team_name, &p.task); // a new team, a new board; restarting a saved team keeps its cards
            if !p.task.trim().is_empty() {
                // its task as the first card, for its lead to move (start added one; the fresh board dropped it)
                let lead = roles
                    .iter()
                    .find(|r| r["parent"].as_str().is_none_or(str::is_empty))
                    .and_then(|r| r["name"].as_str());
                let _ = tasks::add_once(&team_name, p.task.trim(), lead);
            }
            if let Some(o) = &p.origin {
                let origin = json!({"tool": o.tool, "label": o.label});
                bringover::started(
                    got["team"].as_str().unwrap_or(""),
                    &p.project,
                    &roles,
                    &p.cards,
                    &scripts,
                    &origin,
                    &|a, b| remember.remember(a, b),
                );
            }
            if !skipped.is_empty() {
                got["skipped"] = skipped.into();
            }
            Ok(got)
        })
    };
    table.push(("team.start", start_team));
    table.push((
        "team.allow_script",
        typed(|p: BTreeMap<String, String>| {
            let get = |k: &str| p.get(k).map_or("", String::as_str);
            scripts::allow(get("team"), get("which"), get("line")).map(|()| Value::Null)
        }),
    ));
    table.push((
        "bringover.find",
        typed(|p: BTreeMap<String, Option<String>>| Ok(bringover::find(p.get("folder").and_then(|f| f.as_deref())))),
    ));
    table.push((
        "bringover.workspaces",
        typed(|p: BTreeMap<String, String>| bringover::workspaces(p.get("id").map_or("", String::as_str))),
    ));
    #[derive(Deserialize)]
    struct Suggest {
        project: String,
        size: Value,
        review: Value,
        budget: Value,
        #[serde(default)]
        task: String,
        models: Option<Value>,
    }
    table.push((
        "team.suggest",
        typed(|p: Suggest| {
            Ok(newteam::suggest(&p.project, &p.size, &p.review, &p.budget, &p.task, p.models.as_ref())?)
        }),
    ));
    table.push((
        "team.improve_brief",
        typed(|p: BTreeMap<String, Value>| {
            Ok(newteam::improve_brief(p["project"].as_str().unwrap_or(""), &p["role"])?)
        }),
    ));
    table.push((
        "team.edit_draft",
        typed(|p: BTreeMap<String, Value>| {
            let text = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("");
            let roles = p.get("roles").and_then(Value::as_array).cloned().unwrap_or_default();
            let agent = Some(text("agent")).filter(|a| !a.is_empty());
            Ok(newteam::edit_draft(text("project"), text("task"), &roles, text("words"), agent)?)
        }),
    ));
    table.push((
        "team.rule_draft",
        typed(|p: BTreeMap<String, String>| {
            Ok(newteam::rule_draft(
                p.get("project").map_or("", String::as_str),
                p.get("words").map_or("", String::as_str),
            )?)
        }),
    ));
    table.extend(teammap::Brain::handlers(brain.clone()));
    let note_reviews = reviews.clone();
    table.extend(review::Review::handlers(reviews));
    table.extend(crate::mcptools::Tools::handlers(tools));
    table.extend(tasks::Board::handlers(board));
    table.extend(schedule::Scheduler::handlers(sched.clone()));
    table.extend(connect::handlers());
    table.extend(menubar::Menubar::handlers(menu));
    table.extend(setup::handlers(rt.clone()));
    table.extend(preview::Previews::handlers(previews.clone()));
    table.extend(remote::Remotes::handlers(remotes.clone()));
    let mut table = remote::Remotes::wrap(remotes.clone(), table);
    table.extend(remote::remote_handlers()); // what a Mac's brain asks of this one
    // hook signals, never routed to another machine: `wrap` would look up the machines on every hook
    let signals =
        Arc::new(crate::signals::Signals::on_disk(crate::signals::file_path(), crate::signals::SIGNALS_FILE_MAX));
    table.extend(crate::signals::Signals::handlers(signals));
    // the gate hook, before each tool call: in memory only, and never routed either
    table.extend(crate::gate::Gate::handlers(gate.clone()));
    table.extend(crate::reviewer::sources::handlers(Arc::new(crate::reviewer::sources::Reviewer {
        reviews: note_reviews,
    })));

    // step 18a: assistants reach the same actions, routed the same way. The actions see the table without themselves.
    let shared: Vec<(&'static str, Arc<Handler>)> = table.into_iter().map(|(n, h)| (n, Arc::new(tracked(h)))).collect();
    let fill = |extra: Handlers| {
        let mut methods = crate::methods();
        for (name, h) in &shared {
            let h = h.clone();
            methods.insert(name, Box::new(move |p, c| h(p, c)));
        }
        extra.into_iter().for_each(|(name, h)| methods.insert(name, tracked(h)));
        Arc::new(methods)
    };
    let methods = fill(actions::handlers(fill(vec![])));
    bridge::start(methods.clone(), "127.0.0.1"); // container agents' team tools
    let _ = settings::migrate(None); // a settings problem must not stop the brain
    crate::panes::lost_answers(); // answers held when the brain last stopped never went

    let mut steps = Loop::default();
    let (shadow_claude, shadow_codex) = (claude.clone(), codex.clone());
    let (c, x, w) = (claude, codex, watching.clone());
    steps.step("watch", Box::new(move || notify_and_deliver(&c, &x, !w())));
    let (b, w) = (brain, watching.clone());
    steps.step("brain", Box::new(move || drop(b.tick(None, (!w()).then_some(&live::notify as &Notify)))));
    steps.step(
        "machine",
        Box::new(|| {
            let _ = machine::tick(status::now_utc(), None);
        }),
    );
    // The intelligence ladder acts on no agent, so it gets its own loop: its log reads and tree hashes never delay
    // notifications or the steps below.
    let shadow = shadow::Runner::with_nudges(Thresholds::default(), gate, outbox);
    let mut ladder = Loop::default();
    ladder.step(
        "shadow",
        Box::new(move || {
            let now = status::now_utc();
            drop(shadow.tick(&shadow::agents_now(&shadow_claude, &shadow_codex, now), now, None));
        }),
    );
    let s = sched;
    steps.step("schedule", Box::new(move || s.tick()));
    steps.step("briefs", Box::new(team::rearm)); // briefs a brain stopped before sending
    steps.step("previews", Box::new(move || previews.sweep()));
    let w = watching;
    steps.step("remotes", Box::new(move || remotes.tick(w())));
    let (r, awake) = (rt.clone(), Mutex::new(None));
    steps.step("awake", Box::new(move || keep_awake(&r, &awake)));
    steps.step(
        "tickets",
        Box::new(move || {
            // no core: nothing is running, and nothing is pruned until one answers
            if let Ok(rows) = team::status(&rt, None) {
                bridge::prune(
                    &rows
                        .iter()
                        .filter(|r| r["state"] == "live")
                        .filter_map(|r| r["address"].as_str().map(String::from))
                        .collect(),
                );
            }
        }),
    );
    (methods, steps, ladder)
}

/// Keep Mac awake (Settings › General): `caffeinate -i` while a team runs. `-w` ties it to the brain, so it never
/// outlives it.
fn keep_awake(rt: &Runtime, held: &Mutex<Option<std::process::Child>>) {
    let running = || team::status(rt, None).is_ok_and(|rows| rows.iter().any(|r| r["state"] == "live"));
    let want = settings::load(None)["keep_awake"] == true && running();
    let mut held = held.lock().unwrap_or_else(|e| e.into_inner());
    if held.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_some()) {
        *held = None; // it ended by itself
    }
    match (want, held.take()) {
        (true, None) => {
            *held = std::process::Command::new("/usr/bin/caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .spawn()
                .ok();
        }
        (false, Some(mut c)) => {
            let _ = c.kill();
            let _ = c.wait();
        }
        (_, keep) => *held = keep,
    }
}

/// One round of the serve tick: plain notifications (only when the app isn't showing its own) and held quiet notes.
fn notify_and_deliver(claude: &Path, codex: &Path, announcing: bool) {
    let now = status::now_utc();
    let agents = crate::ladder::not_staged(status::LIVE.get(claude, codex, now, std::time::Instant::now()).to_vec());
    let st = settings::load(None);
    let paused = crate::model::parse_ts(&st["notify_paused_until"]).is_some_and(|p| p > now);
    if announcing && !paused {
        live::announce(
            &status::owner_queue(&agents, now),
            &status::stalls(&agents, now),
            now,
            None,
            Some(&st["notify"]),
        );
    }
    quiet::deliver(
        &agents,
        None,
        Some(&move |notes: &[Value], why: &str| drop(live::record_delivery(notes, why, Some(now)))),
        Some(&move |notes: &[Value]| drop(live::record_given_up(notes, Some(now)))),
    );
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
