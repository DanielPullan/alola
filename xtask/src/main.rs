use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use xtask::corpus::{Corpus, DEFAULT, ThemeFiles};
use xtask::fetch::{Fetcher, Limits};
use xtask::known::parse_known;
use xtask::pico::{HttpPico, Versions};
use xtask::relay::{CONTAINER, Relay};
use xtask::site::SampleSite;
use xtask::themes::{check_default, parse_themes};
use xtask::{markdown_fuzz, theme_list, twig_cases, twig_fuzz};

/// Tools for working on Alola.
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compare Alola's pages with Pico's, for each theme in corpus/themes.txt
    ///
    /// Pico has to run in its container. corpus/README.md says how. The result
    /// goes to corpus/report.json, but only that of a whole run.
    Corpus(CorpusArgs),
    /// Compare Alola's Markdown with Pico's for random texts
    ///
    /// Pico has to run in its container. The first difference is cut down to a
    /// small text and printed.
    MarkdownFuzz(FuzzArgs),
    /// Write src/themes/list.txt, the themes that `alola theme` offers
    ///
    /// It takes those in docs/themes.md, with their credits, and their files at
    /// the commits in corpus/themes.txt and corpus/more-themes.txt. What isn't here
    /// yet is fetched.
    ThemeList,
    /// Write the templates of Alola's tests to corpus/twig/cases.json
    TwigCases,
    /// Compare Alola's templates with Twig's for random ones
    ///
    /// Pico has to run in its container. The shortest difference is printed.
    TwigFuzz(TwigFuzzArgs),
}

#[derive(Args)]
struct CorpusArgs {
    /// Only this theme
    #[arg(long, value_name = "NAME")]
    theme: Option<String>,
    /// Only fetch the themes and make the sites that the container shows
    #[arg(long, conflicts_with = "alola_only")]
    prepare: bool,
    /// Only make the pages with Alola and list their status. This is no score,
    /// and it fetches nothing
    #[arg(long)]
    alola_only: bool,
    /// The container was built with this version of PHP
    #[arg(long, value_name = "VERSION")]
    php: Option<String>,
    /// The container was built without PicoDeprecated
    #[arg(long)]
    without_pico_deprecated: bool,
    /// Ask this container, and not the one of corpus/docker-compose.yml. It has
    /// to show the same folders
    #[arg(long, value_name = "NAME")]
    container: Option<String>,
}

#[derive(Args)]
struct FuzzArgs {
    /// Where the random numbers start. The same seed gives the same texts
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// How many texts to try
    #[arg(long, default_value_t = 5000)]
    cases: usize,
    /// With Markdown Extra
    #[arg(long)]
    extra: bool,
    /// Also stop at a difference that Alola gives a warning for
    #[arg(long)]
    strict: bool,
    /// Ask the running container with this name, and not the one from
    /// corpus/docker-compose.yml
    #[arg(long, value_name = "NAME")]
    container: Option<String>,
}

#[derive(Args)]
struct TwigFuzzArgs {
    /// Where the random numbers start. The same seed gives the same templates
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// How many templates to try
    #[arg(long, default_value_t = 1000)]
    cases: usize,
    /// Ask this container, and not the one of corpus/docker-compose.yml
    #[arg(long, value_name = "NAME")]
    container: Option<String>,
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Corpus(args) => corpus(&args),
        Command::MarkdownFuzz(args) => {
            let pico = markdown_fuzz::Pico::new(&root(), args.container.as_deref());
            markdown_fuzz::run(&pico, args.seed, args.cases, args.extra, args.strict)
        }
        Command::ThemeList => theme_list::write(&root(), &root().join("corpus").join(CACHE)),
        Command::TwigCases => twig_cases::write(&root()),
        Command::TwigFuzz(args) => {
            twig_fuzz::run(&root(), args.container.as_deref(), args.seed, args.cases)
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Below `corpus`. iCloud leaves folders with this ending alone. Elsewhere it
/// makes copies of files, which Pico and Alola would read.
const CACHE: &str = "cache.nosync";

/// The folder with Alola's `Cargo.toml`.
fn root() -> PathBuf {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.parent().unwrap_or(own).to_owned()
}

fn corpus(args: &CorpusArgs) -> Result<()> {
    let dir = root().join("corpus");
    let known = dir.join("known-differences.json");
    let known =
        parse_known(&fs::read_to_string(&known)?).with_context(|| known.display().to_string())?;
    let corpus = Corpus {
        site: SampleSite::load(&dir.join("sites/demo"))?,
        cache: dir.join(CACHE),
        known,
    };
    let is_wanted = |name: &str| args.theme.as_ref().is_none_or(|theme| theme == name);
    let own = own_themes(&corpus.site.dir.join("themes"))?;
    let mut themes = Vec::new();
    if args.alola_only {
        // Pico's default theme, from Alola's own tests.
        themes.push(ThemeFiles {
            name: DEFAULT.into(),
            dir: root().join("tests/fixtures/site_basic/themes/default"),
            commit: None,
            is_own: false,
            by_name: false,
            notes: Vec::new(),
        });
    } else {
        themes.extend(public_themes(&dir, is_wanted)?);
    }
    themes.extend(own);
    themes.retain(|theme| is_wanted(&theme.name));
    if themes.is_empty() {
        let place = if args.alola_only {
            "for this"
        } else {
            "in themes.txt"
        };
        bail!("there is no such theme {place}");
    }

    if args.alola_only {
        let (text, is_fine) = corpus.alola_only(&themes)?;
        print!("{text}");
        if !is_fine {
            bail!("some pages are not as pages.txt says");
        }
        return Ok(());
    }
    if args.prepare {
        corpus.prepare(&themes)?;
        println!(
            "{} themes are ready in {}",
            themes.len(),
            corpus.stage().display()
        );
        return Ok(());
    }

    let usual = Versions::default();
    let mut versions = usual.clone();
    if let Some(php) = &args.php {
        versions.php.clone_from(php);
    }
    if args.without_pico_deprecated {
        versions.pico_deprecated = None;
    }
    let is_whole = args.theme.is_none() && versions == usual;
    let relay = Relay::to_container(args.container.as_deref().unwrap_or(CONTAINER))?;
    let mut report = corpus.run(&themes, &HttpPico::new(relay.addr(), versions)?)?;
    report.only_theme.clone_from(&args.theme);
    print!("{}", report.table());
    // The shared report is about all themes, and about the usual versions.
    let path = match (is_whole, report.fault()) {
        (true, None) => dir.join("report.json"),
        _ => corpus.cache.join("last-report.json"),
    };
    fs::write(&path, serde_json::to_string_pretty(&report.json())? + "\n")?;
    println!("\nThe details are in {}", path.display());
    match report.fault() {
        Some(fault) => bail!("{fault}"),
        None => Ok(()),
    }
}

/// The themes in `themes.txt`, which are fetched if they aren't here yet.
fn public_themes(dir: &Path, is_wanted: impl Fn(&str) -> bool) -> Result<Vec<ThemeFiles>> {
    let fetcher = Fetcher {
        cache: dir.join(CACHE),
        protocol: "https",
        limits: Limits::default(),
    };
    let list = parse_themes(&fs::read_to_string(dir.join("themes.txt"))?)?;
    check_default(&list)?;
    let list = list.into_iter().filter(|theme| is_wanted(&theme.name));
    list.map(|theme| {
        let fetched = fetcher.fetch(&theme)?;
        for name in &fetched.left_out {
            println!("{}: left out {name}", theme.name);
        }
        Ok(ThemeFiles {
            name: theme.name,
            dir: fetched.dir,
            commit: Some(theme.commit),
            is_own: false,
            by_name: false,
            notes: fetched
                .left_out
                .iter()
                .map(|name| format!("left out {name}"))
                .collect(),
        })
    })
    .collect()
}

/// The themes that come with the sample site. Each is there a second time, for a
/// site whose pages are in the order of their names.
fn own_themes(dir: &Path) -> Result<Vec<ThemeFiles>> {
    let mut themes = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            for (name, by_name) in [(format!("{name}-by-name"), true), (name, false)] {
                themes.push(ThemeFiles {
                    name,
                    dir: entry.path(),
                    commit: None,
                    is_own: true,
                    by_name,
                    notes: Vec::new(),
                });
            }
        }
    }
    themes.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(themes)
}
