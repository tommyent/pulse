//! `pulse usage [--json] [--all] [provider ...]`: reads Pulse's saved data; makes no network calls.

use pulse_core::{storage, time::SystemClock, usage_command};
use std::io::Write;
use std::time::SystemTime;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = storage::data_dir();
    let version = concat!("pulse ", env!("CARGO_PKG_VERSION"));
    let cx = usage_command::Context { data_dir: dir.as_deref(), now: SystemTime::now(), version, clock: &SystemClock };
    let out = usage_command::run(&args, &cx);
    // A closed pipe (`pulse usage | head -1`) is not an error worth a panic.
    let _ = std::io::stdout().write_all(out.stdout.as_bytes());
    let _ = std::io::stderr().write_all(out.stderr.as_bytes());
    std::process::exit(out.exit_code);
}
