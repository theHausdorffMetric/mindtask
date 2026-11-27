//! mindtask CLI binary.

use std::process::ExitCode;

mod cli;

/// Exit status: 0 success, 1 runtime error, 2 usage error (from clap),
/// 3 a check failed (`validate`).
fn main() -> ExitCode {
    match cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Error: {err:?}");
            ExitCode::from(cli::exit_code(&err))
        }
    }
}
