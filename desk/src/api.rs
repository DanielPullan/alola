//! The server of the app: its page, and the calls that the page makes.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use alola::export::check;
use alola::fetch::Curl;
use alola::themes;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{Request, State as Of};
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::Response;
use percent_encoding::percent_decode_str;
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::guard::{Guard, Secret, only};
use crate::pictures::{self, Cleaned};
use crate::preview::Previews;
use crate::sites::{self, Open};
use crate::state::State;
use crate::trouble::{Trouble, odd_request};
use crate::{offers, pages, publishing, settings};

/// Names the site that a call is about, as two windows can have two of them.
pub const SITE: &str = "x-alola-site";

const MB: usize = 1024 * 1024;

/// The most that a call can send, in bytes, and that a picture can have.
const LARGEST: usize = 2 * MB;
const LARGEST_PICTURE: usize = 50 * MB;

const JSON: &str = "application/json";

/// The page itself. Nothing in it is private.
const FILES: [(&str, &str, &str); 4] = [
    (
        "/",
        "text/html; charset=utf-8",
        include_str!("../ui/index.html"),
    ),
    (
        "/app.css",
        "text/css; charset=utf-8",
        include_str!("../ui/app.css"),
    ),
    (
        "/app.js",
        "text/javascript; charset=utf-8",
        include_str!("../ui/app.js"),
    ),
    (
        "/words.js",
        "text/javascript; charset=utf-8",
        include_str!("../ui/words.js"),
    ),
];

#[derive(Debug)]
pub struct App {
    pub guard: Guard,
    pub previews: Arc<Previews>,
    state: State,
    sites: RwLock<HashMap<String, Arc<Open>>>,
    /// The one that was opened last.
    last: Mutex<Option<String>>,
    /// Pictures take much memory, so only one call at a time has any.
    pictures: Arc<Semaphore>,
}

/// Both servers, which don't answer yet.
pub struct Servers {
    pub app: Arc<App>,
    listeners: [TcpListener; 2],
}

impl Servers {
    /// On this computer only, on ports that the system picks.
    pub async fn new(state: State) -> Result<Servers, Trouble> {
        let cannot = |e: std::io::Error| {
            let error = format!("The app can't start its server: {e}");
            Trouble::new(500, error, "Start the computer again.")
        };
        let bind = || TcpListener::bind((Ipv4Addr::LOCALHOST, 0));
        let listeners = [bind().await.map_err(cannot)?, bind().await.map_err(cannot)?];
        let [own, preview] = &listeners;
        let guard = Guard {
            host: own.local_addr().map_err(cannot)?.to_string(),
            secret: Secret::new()?,
        };
        let origin = format!("http://{}", guard.host);
        let preview = preview.local_addr().map_err(cannot)?.to_string();
        let app = Arc::new(App {
            guard,
            previews: Arc::new(Previews::new(preview, origin, Secret::new()?)),
            state,
            sites: RwLock::default(),
            last: Mutex::default(),
            pictures: Arc::new(Semaphore::new(1)),
        });
        Ok(Servers { app, listeners })
    }

    /// Answers until one of the two fails.
    pub async fn run(self) -> std::io::Result<()> {
        let [own, preview] = self.listeners;
        let router = Router::new().fallback(answer).with_state(self.app.clone());
        let previews = self.app.previews.clone().router();
        tokio::select! {
            ended = async { axum::serve(own, router).await } => ended,
            ended = async { axum::serve(preview, previews).await } => ended,
        }
    }
}

async fn answer(Of(app): Of<Arc<App>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path();
    let mut response = match app.guard.check(&parts.headers, path) {
        Err(trouble) => failed(&trouble),
        Ok(()) if path.starts_with("/api") => match called(app.clone(), &parts, body).await {
            Ok(value) => sent(StatusCode::OK, JSON, value.to_string()),
            Err(trouble) => failed(&trouble),
        },
        Ok(()) => match FILES.iter().find(|(name, _, _)| *name == path) {
            Some((_, kind, text)) if parts.method == Method::GET => {
                sent(StatusCode::OK, kind, *text)
            }
            Some(_) => failed(&Trouble::new(405, "This can only be read.", "")),
            None => failed(&Trouble::new(404, "There is nothing here.", "")),
        },
    };
    let policy = format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; \
         connect-src 'self'; frame-src {}; form-action 'none'; base-uri 'none'; \
         frame-ancestors 'none'",
        app.previews.origin()
    );
    let headers = response.headers_mut();
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        headers.insert("content-security-policy", policy);
    }
    for (name, value) in [
        ("cache-control", "no-store"),
        ("cross-origin-opener-policy", "same-origin"),
        ("cross-origin-resource-policy", "same-origin"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
    ] {
        let name = HeaderName::from_static(name);
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

fn sent(status: StatusCode, kind: &'static str, body: impl Into<Body>) -> Response {
    let mut response = Response::new(body.into());
    *response.status_mut() = status;
    let kind = HeaderValue::from_static(kind);
    response.headers_mut().insert(CONTENT_TYPE, kind);
    response
}

fn failed(trouble: &Trouble) -> Response {
    let status = StatusCode::from_u16(trouble.status);
    let status = status.unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    sent(status, JSON, trouble.to_json().to_string())
}

async fn called(app: Arc<App>, parts: &Parts, body: Body) -> Result<Value, Trouble> {
    let path = parts.uri.path();
    // Before the picture is read, so that not two of them are in memory.
    let turn = match path.starts_with("/api/pictures") {
        true => app.pictures.clone().acquire_owned().await.ok(),
        false => None,
    };
    let is_picture = parts.method == Method::POST && path == "/api/pictures";
    let limit = if is_picture { LARGEST_PICTURE } else { LARGEST };
    let bytes = read(&parts.headers, body, limit).await?;
    let json = match is_picture || bytes.is_empty() {
        true => Value::Null,
        false => serde_json::from_slice(&bytes).map_err(|_| odd_request("it isn't JSON"))?,
    };
    let call = Call {
        method: parts.method.clone(),
        path: path.to_owned(),
        query: read_query(parts.uri.query().unwrap_or("")),
        site: only(&parts.headers, SITE).map(str::to_owned),
        picture: if is_picture { bytes } else { Vec::new() },
        body: json,
    };
    let work = move || {
        let _turn = turn;
        app.call(&call)
    };
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|_| {
        let error = "Something went wrong in the app itself.";
        let hint = "Your text is still here. Try it again.";
        Err(Trouble::new(500, error, hint))
    })
}

/// What a call sends, up to `limit` bytes.
async fn read(headers: &HeaderMap, body: Body, limit: usize) -> Result<Vec<u8>, Trouble> {
    let too_large = || {
        let error = format!("This is larger than {} MB.", limit / MB);
        Trouble::new(413, error, "Make it smaller, or split it.")
    };
    let length = only(headers, CONTENT_LENGTH).and_then(|length| length.parse::<usize>().ok());
    if length.is_some_and(|length| length > limit) {
        return Err(too_large());
    }
    // It only fails if there is more, or if nobody waits for the answer any more.
    let bytes = to_bytes(body, limit).await.map_err(|_| too_large())?;
    Ok(bytes.to_vec())
}

fn read_query(query: &str) -> HashMap<String, String> {
    let decoded = |text: &str| {
        let text = text.replace('+', " ");
        percent_decode_str(&text).decode_utf8_lossy().into_owned()
    };
    let pairs = query.split('&').filter_map(|pair| pair.split_once('='));
    pairs
        .map(|(name, value)| (decoded(name), decoded(value)))
        .collect()
}

/// What the page asks for.
struct Call {
    method: Method,
    path: String,
    query: HashMap<String, String>,
    site: Option<String>,
    picture: Vec<u8>,
    body: Value,
}

impl Call {
    fn asked(&self, name: &str) -> Result<&str, Trouble> {
        let value = self.query.get(name).map(String::as_str);
        value.ok_or_else(|| odd_request(format!("the address has no {name}")))
    }

    fn text(&self, name: &str) -> Result<&str, Trouble> {
        let value = self.body[name].as_str();
        value.ok_or_else(|| odd_request(format!("it has no {name}")))
    }

    fn maybe(&self, name: &str) -> Result<Option<&str>, Trouble> {
        match &self.body[name] {
            Value::Null => Ok(None),
            Value::String(text) => Ok(Some(text)),
            _ => Err(odd_request(format!("{name} has to be text"))),
        }
    }

    /// `false` if it isn't there.
    fn is(&self, name: &str) -> Result<bool, Trouble> {
        match &self.body[name] {
            Value::Null => Ok(false),
            Value::Bool(is) => Ok(*is),
            _ => Err(odd_request(format!("{name} is true or false"))),
        }
    }

    fn map(&self, name: &str) -> Result<&Map<String, Value>, Trouble> {
        let value = self.body[name].as_object();
        value.ok_or_else(|| odd_request(format!("it has no {name}")))
    }

    fn texts(&self, name: &str) -> Result<Vec<String>, Trouble> {
        let all = self.body[name].as_array().into_iter().flatten();
        let all: Option<Vec<String>> = all.map(|text| Some(text.as_str()?.to_owned())).collect();
        let all = all.filter(|all| !all.is_empty());
        all.ok_or_else(|| odd_request(format!("it has no {name}")))
    }
}

impl App {
    /// The address to open, with the secret.
    pub fn address(&self) -> String {
        format!("http://{}/#{}", self.guard.host, self.guard.secret.text())
    }

    pub fn open(&self, folder: &str) -> Result<Value, Trouble> {
        self.add(Open::open(&self.state, folder)?)
    }

    fn add(&self, site: Open) -> Result<Value, Trouble> {
        let mut sites = self.sites.write().unwrap_or_else(PoisonError::into_inner);
        // The one that is open has the locks, so it stays.
        let site = sites.entry(site.id.clone()).or_insert(Arc::new(site));
        let site = site.clone();
        drop(sites);
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(site.id.clone());
        Ok(site.to_json())
    }

    fn find(&self, id: &str) -> Option<Arc<Open>> {
        let sites = self.sites.read().unwrap_or_else(PoisonError::into_inner);
        sites.get(id).cloned()
    }

    /// Waits for what is being written. Nothing can be written afterwards, so the program
    /// has to end.
    pub fn finish(&self) {
        let sites = self.sites.read().unwrap_or_else(PoisonError::into_inner);
        for site in sites.values() {
            std::mem::forget(site.changes_settings());
            std::mem::forget(site.changes_pages());
        }
    }

    fn call(&self, call: &Call) -> Result<Value, Trouble> {
        match (call.method.as_str(), &*call.path) {
            ("GET", "/api/start") => {
                let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
                let last = last.clone().and_then(|id| self.find(&id));
                return Ok(json!({
                    "name": crate::NAME,
                    "version": env!("CARGO_PKG_VERSION"),
                    "recent": self.state.recent(),
                    "site": last.map(|site| site.to_json()),
                }));
            }
            ("GET", "/api/folders") => {
                let inside = call.query.get("in").map_or("", String::as_str);
                return sites::folders(inside);
            }
            ("POST", "/api/open") => return self.open(call.text("folder")?),
            ("POST", "/api/new") => {
                let title = call.maybe("title")?.unwrap_or("");
                return self.add(Open::make(&self.state, call.text("folder")?, title)?);
            }
            _ => {}
        }
        let site = call.site.as_deref().and_then(|id| self.find(id));
        let site = &site.ok_or_else(|| {
            let error = "This site isn't open any more.";
            Trouble::new(410, error, "Open it again. Text that wasn't saved is kept.")
        })?;
        let seen = call.maybe("seen");
        match (call.method.as_str(), &*call.path) {
            ("GET", "/api/pages") => pages::list(site),
            ("GET", "/api/page") => pages::get(site, call.asked("file")?),
            ("PUT", "/api/page") => {
                pages::save(site, call.text("file")?, call.text("text")?, seen?)
            }
            ("POST", "/api/page/fields") => {
                pages::change_fields(site, call.text("text")?, call.map("set")?)
            }
            ("POST", "/api/page/new") => {
                let (folder, title) = (call.text("folder")?, call.text("title")?);
                pages::make(site, folder, title, call.maybe("template")?)
            }
            ("POST", "/api/page/state") => {
                let (file, to) = (call.text("file")?, call.text("to")?);
                pages::change_state(site, file, seen?, to, call.maybe("date")?)
            }
            ("POST", "/api/page/rename") => {
                pages::rename(site, call.text("file")?, seen?, call.text("name")?)
            }
            ("POST", "/api/page/bin") => pages::throw(site, call.text("file")?, seen?),
            ("GET", "/api/bin") => Ok(pages::thrown(site)),
            ("POST", "/api/bin/back") => pages::put_back(site, call.text("id")?),
            ("PUT", "/api/safety") => {
                pages::keep_safety(site, call.text("file")?, call.text("text")?, seen?)
            }
            ("DELETE", "/api/safety") => pages::drop_safety(site, call.asked("file")?),
            ("PUT", "/api/preview") => self.previews.put(site, &call.body),
            ("GET", "/api/themes") => theme_list(site),
            ("POST", "/api/theme") => use_theme(site, call.text("name")?),
            ("GET", "/api/theme/offers") => theme_offers(site, call.asked("name")?),
            ("GET", "/api/settings") => settings::get(site),
            ("PUT", "/api/settings") => settings::put(site, &call.body),
            ("GET", "/api/pictures") => picture_list(site),
            ("POST", "/api/pictures") => add_picture(site, call),
            ("POST", "/api/pictures/clean") => clean_pictures(site, &call.texts("files")?),
            ("GET", "/api/check") => look_over(site),
            ("GET", "/api/publish") => publishing::get(site),
            ("PUT", "/api/publish") => publishing::put(site, &call.body),
            ("POST", "/api/publish/test") => publishing::test(site),
            ("POST", "/api/publish/accept") => {
                publishing::accept(site, call.text("fingerprint")?, call.is("changed")?)
            }
            ("POST", "/api/publish/pages-file") => publishing::pages_file(site, call.is("daily")?),
            ("POST", "/api/publish/plan") => publishing::plan(site),
            ("POST", "/api/publish/go") => {
                publishing::go(site, call.text("id")?, call.text("hand")?)
            }
            ("GET", "/api/publish/progress") => Ok(publishing::progress(site)),
            _ => Err(Trouble::new(404, "The app has no such call.", "")),
        }
    }
}

fn theme_list(site: &Open) -> Result<Value, Trouble> {
    let current = pages::Content::of(site)?.config.theme;
    let own = themes::folders(&site.root.join("themes"));
    let known = themes::all();
    let listed = known.iter().map(|theme| {
        json!({
            "name": theme.name,
            "author": theme.author,
            "original": theme.original,
            "licence": theme.licence,
            "page": theme.page(),
            "is_made_for_alola": theme.is_made_for_alola,
            "is_listed": true,
            "is_there": own.iter().any(|name| name == theme.name),
            "in_use": theme.name == current,
        })
    });
    let others = own
        .iter()
        .filter(|name| !known.iter().any(|theme| theme.name == **name));
    let others = others.map(|name| {
        json!({ "name": name, "is_listed": false, "is_there": true, "in_use": *name == current })
    });
    let all: Vec<Value> = listed.chain(others).collect();
    Ok(json!({ "current": current, "themes": all }))
}

/// Gets the theme if the site doesn't have it, and changes the setting.
fn use_theme(site: &Open, name: &str) -> Result<Value, Trouble> {
    let _changes = site.changes_settings();
    let known = themes::all();
    let done = themes::set(&site.root, name, &known, &Curl)?;
    Ok(json!({
        "name": done.name,
        "before": done.before,
        "can_go_back": done.can_go_back,
        "lacks": done.lacks,
    }))
}

fn theme_offers(site: &Open, name: &str) -> Result<Value, Trouble> {
    let place = site.root.join("themes");
    let is_there = themes::folders(&place).iter().any(|own| own == name);
    if !is_there && offers::listed(name).is_none() {
        let error = format!("There is no theme \"{name}\".");
        return Err(Trouble::new(404, error, "Load the list again."));
    }
    Ok(offers::to_json(&offers::offers(name, &place.join(name))))
}

fn picture_list(site: &Open) -> Result<Value, Trouble> {
    let found = pictures::look(&site.root)?.into_iter().map(|picture| {
        json!({
            "file": picture.file,
            "size": picture.size,
            "dimensions": picture.dimensions,
            "holds": picture.holds,
            "too_large": picture.too_large,
        })
    });
    Ok(json!({ "pictures": found.collect::<Vec<_>>() }))
}

fn cleaned_json(cleaned: &Cleaned) -> Map<String, Value> {
    let all = [
        ("before", json!(cleaned.before)),
        ("after", json!(cleaned.after)),
        ("size_before", json!(cleaned.size_before)),
        ("size_after", json!(cleaned.size_after)),
        ("removed", json!(cleaned.removed)),
        ("note", json!(cleaned.note)),
    ];
    let all = all.into_iter();
    all.map(|(name, value)| (name.to_owned(), value)).collect()
}

fn add_picture(site: &Open, call: &Call) -> Result<Value, Trouble> {
    let name = call.asked("name")?;
    let keep_size = call
        .query
        .get("keep_size")
        .is_some_and(|keep| keep == "true");
    let cleaned = pictures::clean(&call.picture, keep_size)?;
    let placed = pictures::place(&site.root, name, &cleaned.bytes)?;
    let mut all = cleaned_json(&cleaned);
    all.insert("file".into(), placed.file.into());
    all.insert("was_there".into(), placed.was_there.into());
    Ok(all.into())
}

/// One that can't be cleaned doesn't stop the others.
fn clean_pictures(site: &Open, files: &[String]) -> Result<Value, Trouble> {
    let done = pictures::clean_in_place(&site.root, files, &site.state.originals())?;
    let done = done.into_iter().map(|done| {
        let mut all = match done.cleaned {
            Ok(cleaned) => cleaned_json(&cleaned).into(),
            Err(trouble) => Trouble::from(trouble).to_json(),
        };
        all["file"] = done.file.into();
        all
    });
    Ok(json!({ "pictures": done.collect::<Vec<Value>>() }))
}

fn look_over(site: &Open) -> Result<Value, Trouble> {
    let checked = check(&site.root)?;
    let groups = checked.groups().iter();
    let groups = groups.map(|(name, faults)| json!({ "name": name, "faults": faults }));
    Ok(json!({ "pages": checked.pages(), "groups": groups.collect::<Vec<_>>() }))
}
