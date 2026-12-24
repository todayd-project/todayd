//! The program `todayd-mcp`: the library's server (`todayd_mcp::serve`).

use std::process::ExitCode;

fn main() -> ExitCode {
    todayd_mcp::serve(std::env::args().skip(1))
}
