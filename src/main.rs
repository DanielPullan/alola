use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// Serves existing Pico 2.x sites.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve a site over HTTP
    ///
    /// Slow visitors and the number of connections are not limited. So if others
    /// can reach the address, a proxy such as nginx or Caddy must be in front.
    Serve {
        /// The folder of the site
        // As text first, as clap refuses an empty path.
        #[arg(long, value_name = "DIR", default_value = ".", value_parser = folder)]
        root: PathBuf,
        /// The address and port to listen on. Any but a loopback address, such
        /// as 127.0.0.1, needs a proxy in front
        #[arg(long, value_name = "ADDR", default_value = "127.0.0.1:8080")]
        listen: SocketAddr,
    },
}

fn folder(name: &str) -> Result<PathBuf, Infallible> {
    Ok(if name.is_empty() { "." } else { name }.into())
}

fn main() -> ExitCode {
    let Command::Serve { root, listen } = Cli::parse().command;
    match alola::server::run(&root, listen) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("alola: {e:#}");
            ExitCode::FAILURE
        }
    }
}
