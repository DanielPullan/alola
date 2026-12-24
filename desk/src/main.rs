use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use alola::fetch::system_program;
use alola_desk::NAME;
use alola_desk::api::Servers;
use alola_desk::state::State;
use alola_desk::trouble::Trouble;
use clap::Parser;

/// How long to wait for what is being written once the program is told to stop.
const GRACE: Duration = Duration::from_secs(5);

/// Write on your own computer and publish the finished site.
#[derive(Parser)]
#[command(name = "alola-desk", version)]
struct Cli {
    /// The folder of a site to open
    #[arg(long, value_name = "DIR")]
    folder: Option<PathBuf>,
    /// Only show the address, and don't open the browser
    #[arg(long)]
    no_browser: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("alola-desk: can't start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let ended = runtime.block_on(run(&cli));
    // A preview can't be stopped half way, so don't wait for it.
    runtime.shutdown_background();
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(trouble) => {
            eprintln!("alola-desk: {} {}", trouble.error, trouble.hint);
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: &Cli) -> Result<(), Trouble> {
    let servers = Servers::new(State::usual()?).await?;
    let app = servers.app.clone();
    if let Some(folder) = &cli.folder {
        app.open(&whole(folder)?)?;
    }
    let address = app.address();
    println!(
        "{NAME} is running. Its page is only for you:\n\n    {address}\n\n\
         Leave this window open while you write. Ctrl-C ends the app."
    );
    if !cli.no_browser
        && let Err(e) = open_browser(&address)
    {
        println!("The browser didn't open ({e:#}). Copy the address into it.");
    }
    tokio::select! {
        ended = servers.run() => ended.map_err(|e| {
            Trouble::new(500, format!("The app's server has stopped: {e}"), "Start it again.")
        })?,
        () = told_to_stop() => {}
    }
    let finish = tokio::task::spawn_blocking(move || app.finish());
    let _ = tokio::time::timeout(GRACE, finish).await;
    Ok(())
}

fn whole(folder: &Path) -> Result<String, Trouble> {
    let whole = std::path::absolute(folder).map_err(|e| Trouble::io("open", folder, &e))?;
    let whole = whole.to_str().map(str::to_owned);
    whole.ok_or_else(|| Trouble::new(422, "The name of this folder can't be read.", ""))
}

#[cfg(unix)]
async fn told_to_stop() {
    use tokio::signal::unix::{SignalKind, signal};
    let kinds = [
        SignalKind::interrupt(),
        SignalKind::terminate(),
        SignalKind::hangup(),
    ];
    let [Ok(mut a), Ok(mut b), Ok(mut c)] = kinds.map(signal) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = a.recv() => {}
        _ = b.recv() => {}
        _ = c.recv() => {}
    }
}

/// Also when the window is closed.
#[cfg(windows)]
async fn told_to_stop() {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};
    let (Ok(mut a), Ok(mut b), Ok(mut c)) = (ctrl_c(), ctrl_break(), ctrl_close()) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = a.recv() => {}
        _ = b.recv() => {}
        _ = c.recv() => {}
    }
}

/// With the system's own program for it. No shell reads the address.
fn open_browser(address: &str) -> anyhow::Result<()> {
    let (program, first): (_, &[&str]) = if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let mut command = Command::new(system_program(program)?);
    command.args(first).arg(address);
    command.stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = command.spawn()?;
    // Some end only with the browser.
    std::thread::spawn(move || child.wait());
    Ok(())
}
