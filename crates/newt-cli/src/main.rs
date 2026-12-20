//! `newt`: NeWT's command-line tool.
//!
//! For now it only reports its version. Later specs add `newt import` and
//! `newt networth`.

use clap::Parser;

/// NeWT, the net worth tracker.
#[derive(Parser)]
#[command(name = "newt", version = newt_core::version(), about)]
struct Cli {}

fn main() {
    Cli::parse();
}
