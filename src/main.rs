use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::error::{ContextKind, ContextValue, ErrorKind};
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

/// For someone who gives the folder without `--root`.
fn with_hint(mut error: clap::Error) -> clap::Error {
    if error.kind() == ErrorKind::UnknownArgument
        && let Some(ContextValue::String(given)) = error.get(ContextKind::InvalidArg)
        && !given.starts_with('-')
    {
        // As one word for a shell, whatever is in it.
        let given = given.replace('\'', r"'\''");
        let hint = format!("to serve the site in this folder, use --root '{given}'");
        let hint = ContextValue::StyledStrs(vec![hint.into()]);
        error.insert(ContextKind::Suggested, hint);
    }
    error
}

fn main() -> ExitCode {
    let cli = Cli::try_parse().unwrap_or_else(|e| with_hint(e).exit());
    let Command::Serve { root, listen } = cli.command;
    match alola::server::run(&root, listen) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("alola: {e:#}");
            ExitCode::FAILURE
        }
    }
}
