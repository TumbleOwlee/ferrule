//! Parsers and models shared by the ferrule subcommands. Subcommands never
//! re-parse a workflow file on their own. They go through these modules.
//!
//! This crate holds the workflow's rules. The `ferrule` binary crate parses
//! arguments, calls into these modules and prints what they answer.
//!
//! # Modules
//!
//! State and files of a run:
//!
//! - [`store`]: the `SQLite` database, its migrations and transactions
//! - [`card`]: the board's cards and their event log
//! - [`artifacts`]: the files agents write into a run's directory
//! - [`project`]: where the project, its runs and its worktrees live
//! - [`config`]: the project's settings, `.ferrule/ferrule.toml`
//!
//! Rules of a command group:
//!
//! - [`run`]: a run's life, with its gates, stages, gauntlet and CI
//! - [`prompt`]: the messages the user approves
//! - [`issue`] and [`pr`]: filing, publishing and review feedback
//! - [`hook`]: the guards on an agent's shell commands
//! - [`install`]: the files ferrule sets up in a project
//! - [`guide`]: the workflow's instructions
//! - [`spec`]: the spec's entries and a run's spec diff
//!
//! Shared by several groups:
//!
//! - [`body`] and [`stage_list`]: issue and pull request bodies
//! - [`remote`]: the issue trackers and code hosts
//! - [`git`]: `git` as a subprocess
//! - [`markdown`] and [`term`]: reading and styling markdown
//! - [`refusal`]: the one shape of a refused command
//!
//! # Refusals and errors
//!
//! A refusal is an answer: the rules said no, and the hint names the fix.
//! A failure is an error: the database, git, a host or the filesystem
//! broke. The command line exits with a different code for each.

#![warn(missing_docs)]

pub mod artifacts;
pub mod body;
pub mod card;
pub mod config;
pub mod git;
pub mod guide;
pub mod hook;
pub mod install;
pub mod issue;
pub mod markdown;
pub mod pr;
pub mod project;
pub mod prompt;
pub mod refusal;
pub mod remote;
pub mod run;
pub mod spec;
pub mod stage_list;
pub mod store;
pub mod term;
