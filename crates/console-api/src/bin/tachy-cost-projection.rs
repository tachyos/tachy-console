//! Local C42 adapter. Accept exactly one bounded JSON object on stdin.
//! Stdout contains only a complete successful report. Invalid input exits 2.
#![forbid(unsafe_code)]

use std::io::{self, Read, Write};
use std::process::ExitCode;
use tachy_console_api::cost::project_json;
use tachy_console_contracts::cost::{CostError, MAX_REQUEST_BYTES};

fn run() -> Result<(), CostError> {
    if std::env::args_os().len() != 1 {
        return Err(CostError::InvalidRequest);
    }
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut input)
        .map_err(|_| CostError::IoError)?;
    let mut report = project_json(&input)?;
    report.push(b'\n');
    io::stdout()
        .lock()
        .write_all(&report)
        .map_err(|_| CostError::IoError)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "{}", error.diagnostic());
            ExitCode::from(2)
        }
    }
}
