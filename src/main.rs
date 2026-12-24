use std::convert::Infallible;
use std::io::Write;
#[cfg(feature = "server")]
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, bail};
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Parser, Subcommand};

/// Serves existing Pico 2.x sites, or turns them into plain files.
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
    /// For a public site, plain files from `alola build` are the safer choice.
    /// This has no HTTPS and no limits for slow or very many visitors. So if
    /// others can reach the address, a proxy such as nginx or Caddy must be in
    /// front.
    #[cfg(feature = "server")]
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
    /// Make a small blog that is ready to write in
    ///
    /// It has a theme, two posts that say how to go on, and settings with a word
    /// on each. `alola serve` and `alola build` work with it straight away.
    #[cfg(not(target_os = "wasi"))]
    New {
        /// The folder for the blog. It must be new or empty
        #[arg(value_name = "FOLDER", value_parser = folder)]
        folder: PathBuf,
    },
    /// Make the file for a new post
    ///
    /// It has the title and today's date at its top, and the template that the
    /// other posts have. Nothing that is there is changed.
    #[cfg(not(target_os = "wasi"))]
    Post {
        /// The title, in quotes
        #[arg(value_name = "TITLE")]
        title: String,
        /// The folder of the site
        #[arg(long, value_name = "DIR", default_value = ".", value_parser = folder)]
        root: PathBuf,
        /// The folder for the post, in the site's content/. Without this, it is
        /// blog, or else the only one that has pages with a date
        #[arg(long = "in", value_name = "FOLDER", value_parser = folder)]
        folder: Option<PathBuf>,
    },
    /// Look for what visitors would find wrong
    ///
    /// This finds links and pictures that lead nowhere, pictures without a
    /// description, pages without a title, dates that can't be read, and pages
    /// that can't be shown. It changes nothing, and doesn't try links to other
    /// websites. The exit status is 1 if there is something to look at.
    #[cfg(not(target_os = "wasi"))]
    Check {
        /// The folder of the site
        #[arg(long, value_name = "DIR", default_value = ".", value_parser = folder)]
        root: PathBuf,
        /// Also say what the strict setting of `alola_security` would stop, as if
        /// it were on
        #[arg(long)]
        strict: bool,
    },
    /// List themes, or get one and use it
    ///
    /// The files of a theme come from its place on GitHub, and are compared with
    /// those that were tried with Alola. Those that aren't made for Alola are
    /// other people's work, and can put scripts into your pages.
    #[cfg(not(target_os = "wasi"))]
    Theme {
        /// The theme to use. Without this, all are listed
        #[arg(value_name = "NAME")]
        name: Option<String>,
        /// The folder of the site
        #[arg(long, value_name = "DIR", default_value = ".", value_parser = folder)]
        root: PathBuf,
    },
    /// Replace this program with the newest release
    ///
    /// It comes from Alola's place on GitHub. Alola never looks for a new version
    /// by itself.
    #[cfg(not(target_os = "wasi"))]
    Update {
        /// Only say whether there is a newer one
        #[arg(long)]
        check: bool,
    },
    /// Write a site as plain files that any web host can send
    ///
    /// The export needs no server of its own: each page is a folder with an
    /// index.html. The site itself isn't changed.
    Build {
        /// The folder of the site
        #[arg(long, value_name = "DIR", default_value = ".", value_parser = folder)]
        root: PathBuf,
        /// The folder to write to. It must be new or empty
        #[arg(long, value_name = "DIR", value_parser = folder)]
        out: PathBuf,
        /// Where the export will be, such as https://example.com/notes/. Only
        /// places that need a whole address use it, such as those for search
        /// engines
        #[arg(long, value_name = "URL")]
        address: Option<String>,
        /// A file for what was made and what to look at, as JSON
        #[arg(long, value_name = "FILE")]
        report: Option<PathBuf>,
    },
    /// Copy a site without Pico and PHP, to go on with it in Alola
    ///
    /// The copy has the pages, settings, themes and files of the site. `alola
    /// serve` and `alola build` make the same pages from it, which is checked.
    /// The site itself isn't changed.
    #[cfg(not(target_os = "wasi"))]
    Convert {
        /// The folder of the site
        #[arg(long, value_name = "DIR", default_value = ".", value_parser = folder)]
        root: PathBuf,
        /// The folder for the copy. It must be new or empty
        #[arg(long, value_name = "DIR", value_parser = folder)]
        out: PathBuf,
    },
}

fn folder(name: &str) -> Result<PathBuf, Infallible> {
    Ok(if name.is_empty() { "." } else { name }.into())
}

/// One word for the shell of this system.
fn quoted(name: &str) -> String {
    if cfg!(windows) {
        return alola::quoted_for_windows(name);
    }
    format!("'{}'", name.replace('\'', r"'\''"))
}

/// For someone who gives the folder without `--root`, or a title without quotes.
fn with_hint(mut error: clap::Error) -> clap::Error {
    if error.kind() == ErrorKind::UnknownArgument
        && let Some(ContextValue::String(given)) = error.get(ContextKind::InvalidArg)
        && !given.starts_with('-')
    {
        // As one word for a shell, whatever is in it.
        let is_post = std::env::args_os()
            .nth(1)
            .is_some_and(|word| word == "post");
        let hint = match is_post {
            true => "put quotes around the title: alola post \"My new post\"".to_owned(),
            false => format!("for the site in this folder, use --root {}", quoted(given)),
        };
        let hint = ContextValue::StyledStrs(vec![hint.into()]);
        error.insert(ContextKind::Suggested, hint);
    }
    error
}

fn main() -> ExitCode {
    let cli = Cli::try_parse().unwrap_or_else(|e| with_hint(e).exit());
    let result = match cli.command {
        #[cfg(feature = "server")]
        Command::Serve { root, listen } => alola::server::run(&root, listen),
        Command::Build {
            root,
            out,
            address,
            report,
        } => build(&root, &out, address.as_deref(), report.as_deref()),
        #[cfg(not(target_os = "wasi"))]
        Command::New { folder } => new(&folder),
        #[cfg(not(target_os = "wasi"))]
        Command::Convert { root, out } => convert(&root, &out),
        #[cfg(not(target_os = "wasi"))]
        Command::Post {
            title,
            root,
            folder,
        } => post(&root, folder.as_deref(), &title),
        #[cfg(not(target_os = "wasi"))]
        Command::Check { root, strict } => return check(&root, strict),
        #[cfg(not(target_os = "wasi"))]
        Command::Theme { name, root } => match name {
            Some(name) => theme(&root, &name),
            None => themes(&root),
        },
        #[cfg(not(target_os = "wasi"))]
        Command::Update { check } => update(check),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => failed(&e),
    }
}

fn failed(error: &anyhow::Error) -> ExitCode {
    eprintln!("alola: {error:#}");
    ExitCode::FAILURE
}

/// Its status also says whether something was found, for scripts.
#[cfg(not(target_os = "wasi"))]
fn check(root: &Path, strict: bool) -> ExitCode {
    match alola::export::check_with(root, &alola::site::Instead::default(), strict) {
        Ok(checked) => {
            print!("{checked}");
            match checked.is_clean() {
                true => ExitCode::SUCCESS,
                false => ExitCode::FAILURE,
            }
        }
        Err(e) => failed(&e),
    }
}

/// How to start this program again: as it was started this time.
#[cfg(not(target_os = "wasi"))]
fn program() -> String {
    const NAME: &str = "alola";
    let Some(typed) = std::env::args_os().next().map(PathBuf::from) else {
        return NAME.into();
    };
    // A name alone was looked up in PATH.
    let Some(folder) = typed.parent().filter(|folder| *folder != Path::new("")) else {
        return NAME.into();
    };
    // PowerShell gives the whole path, whatever was typed.
    if cfg!(windows) {
        let path = std::env::var_os("PATH").unwrap_or_default();
        if std::env::split_paths(&path).any(|known| known == folder) {
            return NAME.into();
        }
        if std::env::current_dir().is_ok_and(|here| here == folder)
            && let Some(file) = typed.file_name()
        {
            return format!(r".\{}", file.display());
        }
    }
    let typed = typed.display().to_string();
    let is_plain = |c: char| c.is_alphanumeric() || r"/\:._-+".contains(c);
    match typed.chars().all(is_plain) {
        true => typed,
        // PowerShell only starts a word in quotes after a `&`.
        false if cfg!(windows) => format!("& {}", quoted(&typed)),
        false => quoted(&typed),
    }
}

#[cfg(not(target_os = "wasi"))]
fn new(folder: &Path) -> anyhow::Result<()> {
    alola::starter::make(folder)?;
    let name = quoted(&folder.display().to_string());
    let alola = program();
    println!(
        "Made a blog in {}. Its name and menu are in config/config.yml, and its posts in content/blog/.\n\n\
         To see it while you write:\n    {alola} serve --root {name}\n\
         Then open http://127.0.0.1:8080/ in a browser. Ctrl-C stops it.\n\n\
         To make plain files for a web host, into a new folder:\n    \
         {alola} build --root {name} --out FOLDER --address https://example.com/",
        folder.display()
    );
    Ok(())
}

#[cfg(not(target_os = "wasi"))]
fn post(root: &Path, folder: Option<&Path>, title: &str) -> anyhow::Result<()> {
    let made = alola::post::make(root, folder, title)?;
    println!("Made {}", made.file);
    match made.address {
        Some(address) => println!("Its address on the site: {address}"),
        None => println!("Nobody sees it on the site while it is in this folder"),
    }
    Ok(())
}

#[cfg(not(target_os = "wasi"))]
fn themes(root: &Path) -> anyhow::Result<()> {
    let text = format!(
        "{}\nTo use one: {} theme NAME\nPictures of them: https://github.com/DanielPullan/alola/blob/main/docs/themes.md\n",
        alola::themes::overview(root, &alola::themes::all()),
        program()
    );
    // Whoever reads it may have seen enough, such as `head`.
    match std::io::stdout().write_all(text.as_bytes()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(e.into()),
        _ => Ok(()),
    }
}

#[cfg(not(target_os = "wasi"))]
fn theme(root: &Path, name: &str) -> anyhow::Result<()> {
    #[cfg(feature = "server")]
    alola::fetch::stop_in_order();
    let themes = alola::themes::all();
    let done = alola::themes::set(root, name, &themes, &alola::fetch::Curl)?;
    let (name, before) = (&done.name, &done.before);
    match name == before {
        true => println!("The site has the theme {name} already"),
        false => println!("The site now has the theme {name}"),
    }
    if let Some(theme) = done.theme {
        println!("By: {}", theme.author);
        if let Some(original) = theme.original {
            println!("Original design: {original}");
        }
        match theme.licence {
            Some(licence) => println!("Licence: {licence}"),
            None => println!(
                "Licence: none stated, so ask the author before you use it for more than a look"
            ),
        }
        println!("Its page: {}", theme.page());
        if !theme.is_made_for_alola {
            println!(
                "\nMany Pico themes want settings of their own, such as links for the menu. If its \
                 author wrote about them, it is on that page."
            );
        }
    }
    if !done.lacks.is_empty() {
        println!(
            "\nIt has no {}, which some of your pages ask for. They are shown as ordinary pages, so \
             lists of posts or tags may be missing.",
            done.lacks.join(", ")
        );
    }
    if name != before {
        match done.can_go_back {
            true => {
                let place = match root == Path::new(".") {
                    true => String::new(),
                    false => format!(" --root {}", quoted(&root.display().to_string())),
                };
                println!(
                    "\nTo go back: {} theme {}{place}",
                    program(),
                    quoted(before)
                );
            }
            false => println!("\nTo go back, change the setting to `theme: {before}`"),
        }
    }
    Ok(())
}

#[cfg(not(target_os = "wasi"))]
fn update(only_check: bool) -> anyhow::Result<()> {
    use alola::fetch::Curl;
    use alola::update::{Version, newest, update};

    let current = Version::read(env!("CARGO_PKG_VERSION")).context("this has an odd version")?;
    if only_check {
        let newest = newest(&Curl)?;
        match newest > current {
            true => println!(
                "Version {newest} is out, and this is {current}. What is new: {}\nTo get it: {} update",
                newest.notes(),
                program()
            ),
            false => println!("This is {current}, and there is no newer version"),
        }
        return Ok(());
    }
    #[cfg(feature = "server")]
    alola::fetch::stop_in_order();
    let program = std::env::current_exe().context("can't find out where this program is")?;
    match update(&program, current, &Curl)? {
        Some(new) => println!(
            "Alola is now {new}, and was {current}. What is new: {}\nIf `alola serve` runs, stop \
             it and start it again.",
            new.notes()
        ),
        None => println!("This is {current}, and there is no newer version"),
    }
    Ok(())
}

#[cfg(not(target_os = "wasi"))]
fn convert(root: &Path, out: &Path) -> anyhow::Result<()> {
    let made = alola::export::convert(root, out)?;
    for note in made.notes.into_iter().chain(alola::htaccess_above(root)) {
        eprintln!("note: {note}");
    }
    let count = |count: usize, what: &str| match count {
        1 => format!("1 {what}"),
        _ => format!("{count} {what}s"),
    };
    let mut result = String::new();
    if made.failed > 0 {
        result += &format!(
            " {} can't be made, neither from the site nor from the copy.",
            count(made.failed, "page")
        );
    }
    if made.unsteady > 0 {
        result += &format!(" {} couldn't be compared.", count(made.unsteady, "page"));
    }
    let left = made.pages.saturating_sub(made.failed + made.unsteady);
    let same = match (left, result.is_empty()) {
        (0, _) => "",
        (_, true) => " The pages are the same as before, and need neither Pico nor PHP",
        (1, _) => " The other one is the same as before, and needs neither Pico nor PHP",
        _ => " All others are the same as before, and need neither Pico nor PHP",
    };
    println!(
        "Copied the site to {}: {} and {}.{result}{same}",
        out.display(),
        count(made.pages, "page"),
        count(made.files, "other file")
    );
    Ok(())
}

fn build(
    root: &Path,
    out: &Path,
    address: Option<&str>,
    report_file: Option<&Path>,
) -> anyhow::Result<()> {
    let cannot = |file: &Path| format!("cannot write {}", file.display());
    if let Some(file) = report_file.filter(|file| alola::export::is_inside(file, out)) {
        bail!(
            "{}: the report can't be in the folder of the export, which others are going to see \
             (hint: --report needs a file elsewhere)",
            file.display()
        );
    }
    // Before anything is made, as an export without its report is half a one.
    // What is in the file stays until there is something to put in its place.
    let report_file = report_file
        .map(|file| {
            let mut options = std::fs::File::options();
            let options = options.write(true).create(true).truncate(false);
            let opened = options.open(file).with_context(|| cannot(file))?;
            anyhow::Ok((file, opened))
        })
        .transpose()?;
    let report = alola::export::build(root, out, address);
    let written = report_file.map_or(Ok(()), |(file, mut opened)| {
        opened
            .set_len(0)
            .and_then(|()| opened.write_all(report.to_json().as_bytes()))
            .with_context(|| cannot(file))
    });
    if let Some(error) = report.error {
        bail!("{error}");
    }
    let place = |file: &Option<String>, line: Option<usize>| match (file, line) {
        (Some(file), Some(line)) => format!("{file}:{line}: "),
        (Some(file), None) => format!("{file}: "),
        _ => String::new(),
    };
    for page in &report.skipped {
        eprintln!(
            "skipped: {}: {}{}",
            page.what,
            place(&page.file, page.line),
            page.text
        );
    }
    for note in &report.notes {
        eprintln!("note: {}{}", place(&note.file, note.line), note.text);
    }
    println!(
        "Made {} pages and {} other files in {}",
        report.pages.len(),
        report.assets,
        out.display()
    );
    println!(
        "Everything in the folder has been converted. Look through it and take out what shouldn't \
         be public before you upload it."
    );
    written
}
