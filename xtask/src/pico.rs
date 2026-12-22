//! Where Pico's pages come from: the container, or files in the tests.

use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::relay::CONTAINER;

/// The site's address, for Pico and Alola alike. It is in every link. Nothing
/// listens there: `relay` leads to the container.
pub const HOST: &str = "127.0.0.1:8421";

/// What can be chosen when the container is built. All the rest is fixed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Versions {
    pub php: String,
    /// Pico's plugin for old themes and plugins. `None` if it is left out.
    pub pico_deprecated: Option<String>,
}

/// These are what the scores are about.
impl Default for Versions {
    fn default() -> Versions {
        Versions {
            php: "7.4.33".into(),
            pico_deprecated: Some("2.1.4".into()),
        }
    }
}

impl Versions {
    /// `about` is what the container says of itself.
    fn check(&self, about: &Value) -> Result<()> {
        let wanted = json!({
            "pico": "2.1.4",
            "twig": "1.44.8",
            "php": self.php,
            "pico_deprecated": self.pico_deprecated,
            "url_rewriting": true,
            "timezone": "UTC",
        });
        for (name, wanted) in wanted.as_object().into_iter().flatten() {
            // A name that is missing is wrong too, also if null is wanted.
            if about.get(name) != Some(wanted) {
                bail!(
                    "the container has {name} {}, not {wanted}; see corpus/README.md",
                    about[name]
                );
            }
        }
        Ok(())
    }
}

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

/// The container of `corpus/docker-compose.yml`, at the address of a `Relay`.
pub struct HttpPico {
    addr: SocketAddr,
    versions: Versions,
    agent: ureq::Agent,
}

impl HttpPico {
    pub fn new(addr: SocketAddr, versions: Versions) -> Result<HttpPico> {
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
            versions,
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
        // Some other program could answer too.
        let sender = response.headers().get("X-Corpus");
        let is_fault = sender.is_some_and(|sender| sender == "fault");
        if !is_fault && sender.is_none_or(|sender| sender != part) {
            bail!("something else than Pico answered, with the status {status}");
        }
        let body = response.body_mut().with_config().limit(PAGE_LIMIT);
        let body = String::from_utf8(body.read_to_vec()?).context("the page is not UTF-8")?;
        if is_fault {
            let body: String = body.chars().filter(|c| !c.is_control()).take(500).collect();
            bail!("the router in the container failed, and not Pico: {body}");
        }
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
                        "Pico doesn't answer; see its log, with docker logs {CONTAINER}"
                    )));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(250)),
            }
        };
        let about: Value = serde_json::from_str(&answer.body)?;
        self.versions.check(&about)?;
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
