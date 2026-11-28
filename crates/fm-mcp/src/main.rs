//! `fm-mcp` serves the scouting tool surface to an MCP client over stdio.

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    match fm_mcp::serve(io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fm-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}
