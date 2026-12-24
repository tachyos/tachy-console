//! Local-only, read-only requests. No paths, device commands or remote I/O.
#![forbid(unsafe_code)]
mod cell;
mod gravity;
mod prepare;
mod scenario;
mod worker;

use serde_json::Value;
use std::io::{self, Read};
use std::process::ExitCode;
type Checked<T> = Result<T, &'static str>;

fn project() -> Checked<Value> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(8193)
        .read_to_end(&mut bytes)
        .map_err(|_| "input")?;
    if bytes.len() > 8192 || bytes.iter().find(|v| !v.is_ascii_whitespace()) != Some(&b'{') {
        return Err("input");
    }
    if let Ok(input) = serde_json::from_slice::<prepare::Request>(&bytes) {
        let raw = serde_json::from_slice::<Value>(&bytes).map_err(|_| "input")?;
        return input.run(&raw);
    }
    if let Ok(input) = serde_json::from_slice::<cell::stream::batch::Request>(&bytes) {
        let raw = serde_json::from_slice::<Value>(&bytes).map_err(|_| "input")?;
        if !raw["token_batch"]["case"].is_string() && !raw["token_expand"]["case"].is_string() {
            return Err("input");
        }
        return input.run();
    }
    if let Ok(input) = serde_json::from_slice::<cell::stream::Request>(&bytes) {
        // Serde also accepts a unit enum encoded as a one-key map.
        // The public case name must be a string in a named input object.
        let raw = serde_json::from_slice::<Value>(&bytes).map_err(|_| "input")?;
        if !raw["token_stream"]["case"].is_string() {
            return Err("input");
        }
        return input.run();
    }
    if let Ok(input) = serde_json::from_slice::<cell::ready::Request>(&bytes) {
        if !serde_json::from_slice::<Value>(&bytes).map_err(|_| "input")?["token_ready"].is_object()
        {
            return Err("input");
        }
        return input.run();
    }
    if let Ok(input) = serde_json::from_slice::<cell::window::Request>(&bytes) {
        if !serde_json::from_slice::<Value>(&bytes).map_err(|_| "input")?["token_window"]
            .is_object()
        {
            return Err("input");
        }
        return input.run();
    }
    if let Ok(input) = serde_json::from_slice::<gravity::Request>(&bytes) {
        // Derived structs can also accept positional arrays. Check the
        // original bytes first so duplicate names never collapse into a map.
        if !serde_json::from_slice::<Value>(&bytes).map_err(|_| "input")?["token_gravity"]
            .is_object()
        {
            return Err("input");
        }
        return input.run();
    }
    if let Ok(input) = serde_json::from_slice::<cell::Request>(&bytes) {
        if !serde_json::from_slice::<Value>(&bytes).map_err(|_| "input")?["token_cell"].is_string()
        {
            return Err("input");
        }
        return input.run();
    }
    Err("input")
}

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() == 1 && args[0] == "--cell-worker" {
        return if worker::run().is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    if !args.is_empty() {
        return ExitCode::from(2);
    }
    match project() {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err("input") => ExitCode::from(2),
        Err(reason) => {
            eprintln!("Local Cell check failed ({reason})");
            ExitCode::FAILURE
        }
    }
}
