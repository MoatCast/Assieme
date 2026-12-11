//! The crate's integration tests as one program: one build and one link instead of one per file. nextest runs
//! each test in its own process, so tests that set the environment or the working folder stay apart.
mod app_calls;
mod brain_server;
mod common;
mod dispatch;
mod hook;
mod supervise;
