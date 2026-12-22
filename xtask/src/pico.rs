//! Where Pico's pages come from: the container, or answers recorded earlier.

use std::cell::RefCell;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

/// The site's address, for Pico and Alola alike. It is in every link, so it
/// stays the same wherever the container really is.
pub const HOST: &str = "127.0.0.1:8421";

/// The version of Pico that the scores are about.
const VERSION: &str = "2.1.4";

/// The largest page taken, in bytes.
const PAGE_LIMIT: u64 = 16 << 20;

/// How long the container may take to start.
const START: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    /// The page, or the reason if the status is 500 or more.
    pub body: String,
}

/// Something that knows how Pico answers.
pub trait PicoPages {
    /// The versions of Pico and what it runs on.
    fn about(&self) -> Result<Value>;
    fn page(&self, theme: &str, url: &str) -> Result<Answer>;
}

/// The container of `corpus/docker-compose.yml`.
pub struct HttpPico {
    addr: SocketAddr,
    agent: ureq::Agent,
}

impl HttpPico {
    pub fn new(addr: SocketAddr) -> Result<HttpPico> {
        if !addr.ip().is_loopback() {
            bail!("{addr} is not on this machine");
        }
        let config = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(40)))
            .build();
        Ok(HttpPico {
            addr,
            agent: config.into(),
        })
    }

    /// Asks the router in the container for a page, or for its versions.
    fn ask(&self, url: &str, part: &str, theme: &str) -> Result<Answer> {
        let mut request = self
            .agent
            .get(format!("http://{}{url}", self.addr))
            .header("Host", HOST)
            .header("X-Corpus-Part", part);
        if !theme.is_empty() {
            request = request.header("X-Corpus-Theme", theme);
        }
        let mut response = request.call()?;
        let status = response.status().as_u16();
        // The gate in front of it, or some other program, could answer too.
        let sender = response.headers().get("X-Corpus");
        if sender.is_none_or(|sender| sender != part) {
            bail!("something else than Pico answered, with the status {status}");
        }
        let body = response.body_mut().with_config().limit(PAGE_LIMIT);
        let body = String::from_utf8(body.read_to_vec()?).context("the page is not UTF-8")?;
        Ok(Answer { status, body })
    }
}

impl PicoPages for HttpPico {
    fn about(&self) -> Result<Value> {
        let start = Instant::now();
        let answer = loop {
            match self.ask("/", "about", "") {
                Ok(answer) => break answer,
                Err(e) if start.elapsed() > START => {
                    return Err(e.context(format!(
                        "no Pico at {}; see corpus/README.md for how to start it",
                        self.addr
                    )));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(250)),
            }
        };
        let about: Value = serde_json::from_str(&answer.body)?;
        if about["pico"] != VERSION {
            bail!("the container has Pico {}, not {VERSION}", about["pico"]);
        }
        Ok(about)
    }

    fn page(&self, theme: &str, url: &str) -> Result<Answer> {
        self.ask(url, "page", theme)
            .with_context(|| format!("asking Pico for {url} with the theme {theme}"))
    }
}

/// Answers from files: `about.json`, and one for each theme, which has them by
/// their URL.
pub struct RecordedPico {
    pub dir: PathBuf,
}

impl RecordedPico {
    fn read(&self, name: &str) -> Result<Value> {
        let path = self.dir.join(format!("{name}.json"));
        let text = fs::read_to_string(&path);
        let text = text.with_context(|| format!("cannot read {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| path.display().to_string())
    }
}

impl PicoPages for RecordedPico {
    fn about(&self) -> Result<Value> {
        self.read("about")
    }

    fn page(&self, theme: &str, url: &str) -> Result<Answer> {
        let pages = self.read(theme)?;
        let page = &pages[url];
        match (page["status"].as_u64(), page["body"].as_str()) {
            (Some(status), Some(body)) => Ok(Answer {
                status: status.try_into()?,
                body: body.to_owned(),
            }),
            _ => bail!("no answer for {url} was recorded with the theme {theme}"),
        }
    }
}

/// Keeps what another source answers, to use it again as [`RecordedPico`].
pub struct Recorder<'a> {
    from: &'a dyn PicoPages,
    dir: PathBuf,
    files: RefCell<Map<String, Value>>,
}

impl<'a> Recorder<'a> {
    pub fn new(from: &'a dyn PicoPages, dir: &Path) -> Recorder<'a> {
        Recorder {
            from,
            dir: dir.to_owned(),
            files: RefCell::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        for (name, value) in &*self.files.borrow() {
            let text = serde_json::to_string_pretty(value)? + "\n";
            fs::write(self.dir.join(format!("{name}.json")), text)?;
        }
        Ok(())
    }
}

impl PicoPages for Recorder<'_> {
    fn about(&self) -> Result<Value> {
        let about = self.from.about()?;
        self.files
            .borrow_mut()
            .insert("about".into(), about.clone());
        Ok(about)
    }

    fn page(&self, theme: &str, url: &str) -> Result<Answer> {
        let answer = self.from.page(theme, url)?;
        self.files.borrow_mut().entry(theme).or_insert(json!({}))[url] =
            json!({"status": answer.status, "body": answer.body});
        Ok(answer)
    }
}
