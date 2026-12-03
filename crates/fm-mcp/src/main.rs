//! `fm-mcp` serves the scouting tool surface to an MCP client over stdio. With a command
//! (`doctor`, `setup`) it checks or installs the game bridge instead; see `fm-mcp --help`.

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = fm_mcp::setup::cli(&args) {
        return code;
    }
    match fm_mcp::serve(io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fm-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}
