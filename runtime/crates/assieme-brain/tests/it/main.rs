//! The crate's integration tests as one program: one build and one link instead of one per file. nextest runs
//! each test in its own process, so tests that set the environment or the working folder stay apart.
mod agent_path;
mod agent_start;
mod board;
mod budget;
mod budget_empty_panes;
mod budget_restart;
mod budget_resume_fail;
mod declared;
mod e2;
mod hooks;
mod model;
mod nudges;
mod pause;
mod quiet;
mod quiet_send;
mod readers_a;
mod rules;
mod runtime;
mod runtime_start;
mod schedule_open;
mod server;
mod settings;
mod shapes;
#[path = "../testkit/mod.rs"]
mod testkit;
mod testkit_check;
mod tools;
mod util;
mod window_b;
