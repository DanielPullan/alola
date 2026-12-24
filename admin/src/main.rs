use std::path::{Path, PathBuf};
use std::pin::pin;
use std::process::{Child, Command, ExitCode};
use std::time::Duration;

use alola::fetch::system_program;
use alola_admin::NAME;
use alola_admin::api::Servers;
use alola_admin::reveal::start;
use alola_admin::running::{self, Running};
use alola_admin::state::State;
use alola_admin::trouble::Trouble;
use alola_admin::updating::{Message, SETTLED, Updates};
use clap::Parser;

/// How long to wait for what is being written once the program is told to stop.
const GRACE: Duration = Duration::from_secs(5);

/// Write on your own computer and publish the finished site.
#[derive(Parser)]
#[command(name = "alola-admin", version)]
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
            eprintln!("alola-admin: can't start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let ended = runtime.block_on(run(&cli));
    // A preview can't be stopped half way, so don't wait for it.
    runtime.shutdown_background();
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(trouble) => {
            eprintln!("alola-admin: {} {}", trouble.error, trouble.hint);
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: &Cli) -> Result<(), Trouble> {
    let state = State::usual()?;
    let folder = cli.folder.as_deref().map(whole).transpose()?;
    // An older version may have just made room for this one.
    let before = Message::take(&state);
    let updates = Updates::usual()?;
    // One that is running can be older without an update, if the person got this one by hand.
    let mut older = None;
    if before.is_none()
        && let Some(address) = running::ask(&state, folder.as_deref())?
    {
        older = running::take_over(&state, &address, updates.version);
    }
    if before.is_none()
        && older.is_none()
        // The folder is open by now, and the first address is used up.
        && let Some(address) = running::ask(&state, None)?
    {
        println!(
            "{NAME} is running already. Its page works once, for a minute:\n\n    {address}\n"
        );
        if !cli.no_browser
            && let Err(e) = open_browser(&address)
        {
            println!("The browser didn't open ({e:#}). Copy the address into it.");
        }
        return Ok(());
    }
    let goes_from = before.as_ref().or(older.as_ref());
    let mut servers = Servers::with(state.clone(), updates, goes_from).await?;
    let app = servers.app.clone();
    let goes_on = before.is_some();
    if let Some(before) = before {
        // The system may ask the person about a folder first, and the old version waits only
        // until this one answers.
        let app = app.clone();
        tokio::spawn(async move {
            for site in before.sites {
                let its = app.clone();
                // Whatever goes wrong with a site, the page gets an answer in the end.
                let _ = tokio::task::spawn_blocking(move || its.open(&site)).await;
            }
            app.open_up();
        });
    } else if let Some(older) = older {
        for site in older.sites {
            // The page says what is wrong with it.
            let _ = app.open(&site);
        }
        app.open_up();
    } else if let Some(folder) = &folder {
        app.open(folder)?;
    } else {
        // The page begins where the person was, or shows how to choose a site.
        app.open_last();
    }
    // Without the file, a second start only gets a page of its own.
    let mut here = Running::say(&state, &app.guard.host, &app.again).ok();
    let address = app.address();
    let text = format!(
        "{NAME} is running. Its page is only for you:\n\n    {address}\n\n\
         Leave this window open while you write. Ctrl-C ends the app,\n\
         and so does \"Quit Alola\" in its page."
    );
    say(&text, goes_on);
    // Its page is there already if it goes on for another version.
    if !(cli.no_browser || goes_on)
        && let Err(e) = open_browser(&app.address_once()?)
    {
        println!("The browser didn't open ({e:#}). Copy the address into it.");
    }
    let looking = app.clone();
    tokio::spawn(async move {
        // Later, as there is more to do at the start.
        tokio::time::sleep(SETTLED).await;
        let app = looking.clone();
        let _ = tokio::task::spawn_blocking(move || app.clear()).await;
        loop {
            let app = looking.clone();
            let _ = tokio::task::spawn_blocking(move || app.look_if_due()).await;
            tokio::time::sleep(Duration::from_secs(60 * 60)).await;
        }
    });
    let mut stop = pin!(told_to_stop());
    loop {
        tokio::select! {
            ended = servers.run() => ended.map_err(|e| {
                Trouble::new(500, format!("The app's server has stopped: {e}"), "Start it again.")
            })?,
            () = &mut stop => break,
            () = app.told_to_end() => {}
        }
        drop(here.take());
        let old = app.clone();
        match tokio::task::spawn_blocking(move || old.hand_over()).await {
            Ok(Ok(None)) => break,
            Ok(Ok(Some(new))) => return follow(new, stop).await,
            // The new version doesn't start, so this one goes on.
            _ => {
                servers = match Servers::again(app.clone()).await {
                    Ok(servers) => servers,
                    // Somebody else has the address, so it begins anew with another page.
                    Err(_) => return Box::pin(run(cli)).await,
                };
                here = Running::say(&state, &app.guard.host, &app.again).ok();
                app.open_up();
            }
        }
    }
    drop(here);
    let finish = tokio::task::spawn_blocking(move || app.finish());
    let _ = tokio::time::timeout(GRACE, finish).await;
    Ok(())
}

/// Waits for the newer version, which has the same terminal, and passes on that it is to stop.
async fn follow(mut new: Child, stop: impl Future<Output = ()>) -> Result<(), Trouble> {
    #[cfg(unix)]
    let id = new.id().cast_signed();
    let mut ended = tokio::task::spawn_blocking(move || new.wait());
    tokio::select! {
        _ = &mut ended => return Ok(()),
        () = stop => {}
    }
    #[cfg(unix)]
    // SAFETY: it only sends a signal, to a program that this one has started and waits for.
    unsafe {
        libc::kill(id, libc::SIGTERM);
    }
    let _ = ended.await;
    Ok(())
}

/// Prints it. After an update on Windows, the output goes nowhere, and there is a new window.
fn say(text: &str, is_updated: bool) {
    #[cfg(windows)]
    if is_updated && let Ok(mut window) = std::fs::OpenOptions::new().write(true).open("CONOUT$") {
        let _ = std::io::Write::write_all(&mut window, text.as_bytes());
        return;
    }
    let _ = is_updated;
    println!("{text}");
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
    Ok(start(command)?)
}
