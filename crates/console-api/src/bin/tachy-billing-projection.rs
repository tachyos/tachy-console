//! Bounded C46 stdin adapter. The only successful output is one synthetic report.
#![forbid(unsafe_code)]

use std::io::{self, Read, Write};
use std::process::ExitCode;
use tachy_console_api::billing::project_json;
use tachy_console_contracts::billing::{BillingError, MAX_REQUEST_BYTES};

fn run() -> Result<(), BillingError> {
    if std::env::args_os().len() != 1 {
        return Err(BillingError::InvalidRequest);
    }
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut input)
        .map_err(|_| BillingError::IoError)?;
    let mut report = project_json(&input)?;
    report.push(b'\n');
    io::stdout()
        .lock()
        .write_all(&report)
        .map_err(|_| BillingError::IoError)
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
