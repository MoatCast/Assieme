//! The crate's integration tests as one program: one build and one link instead of one per file. nextest runs
//! each test in its own process, so tests that set the environment or the working folder stay apart.
mod agent_path;
mod agent_start;
mod board;
mod bridge_and_sampler;
mod budget;
mod budget_empty_panes;
mod budget_midnight;
mod budget_restart;
mod budget_resume_fail;
mod comeback;
mod container_logs;
mod declared;
mod draft_notes;
mod held_senders;
mod hooks;
mod log_readers;
mod model;
mod nudges;
mod pause;
mod quiet;
mod quiet_send;
mod remote;
mod rules;
mod runtime;
mod runtime_start;
mod schedule_open;
mod screen_readers;
mod server;
mod set_role;
mod settings;
#[path = "../testkit/mod.rs"]
mod testkit;
mod testkit_check;
mod tools;
mod util;
mod waiting_agents;
