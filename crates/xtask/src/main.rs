//! `cargo xtask` — repository gates that are easier to express in Rust than in shell.
//!
//! Exit codes: `0` the gate passed, `1` the gate found violations, `2` the gate could not run
//! (missing file, unparsable config, git failure, bad arguments). A `2` is never a pass.
//!
//! Output goes through explicit `std::io::Write` handles: success summaries to stdout, failure
//! listings and errors to stderr.

use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};

mod ci_decider;
mod ci_jobs;
mod ci_left_out;
mod ci_parity;
mod ci_publish;
mod ci_steps;
mod ratchet;
mod repo;
mod report;

use report::Report;

#[derive(Debug, Parser)]
#[command(name = "xtask", about = "Repository gates: ratchets and CI parity.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Forward-only ratchets: the tree may get better, never worse.
    #[command(subcommand)]
    Ratchet(Ratchet),
    /// Fail if `.github/workflows/ci.yaml` and `[tasks.ci].depends` run different gates, a gated job
    /// is outside the `ci` job's `needs` or its result loop, a step may fail or be skipped, or a workflow is where
    /// GitHub or the linters do not look.
    CiParity,
}

#[derive(Debug, Clone, Copy, Subcommand)]
enum Ratchet {
    /// Line cap per source file, plus a NUL-byte check. `docs/ratchets.md` has the caps.
    Lines,
    /// Cognitive complexity caps (arborist), per function and summed per file. `docs/ratchets.md`
    /// has them.
    Complexity,
    /// Lint-suppression escape hatches may only decrease.
    Suppressions,
    /// Toolchain, image and supply-chain pins must agree across every file that repeats them.
    Pins,
    /// Runtime strings may become SQL in named files only.
    Sql,
    /// A test waits for what it waits for, not for an amount of time.
    Waits,
}

fn run_gate(command: &Command, root: &Path) -> Result<Report> {
    match command {
        Command::Ratchet(Ratchet::Lines) => ratchet::lines::run(root),
        Command::Ratchet(Ratchet::Complexity) => ratchet::complexity::run(root),
        Command::Ratchet(Ratchet::Suppressions) => ratchet::suppressions::run(root),
        Command::Ratchet(Ratchet::Pins) => ratchet::pins::run(root),
        Command::Ratchet(Ratchet::Sql) => ratchet::sql::run(root),
        Command::Ratchet(Ratchet::Waits) => ratchet::waits::run(root),
        Command::CiParity => ci_parity::run(root),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let outcome = repo::root().and_then(|root| run_gate(&cli.command, &root));
    match outcome {
        Ok(report) if report.ok() => {
            let _ = std::io::stdout().write_all(report.render_ok().as_bytes());
            ExitCode::SUCCESS
        }
        Ok(report) => {
            let _ = std::io::stderr().write_all(report.render_failure().as_bytes());
            ExitCode::from(1)
        }
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "xtask: error: {err:#}");
            ExitCode::from(2)
        }
    }
}
