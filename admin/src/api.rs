//! The server of the app: its page, and the calls that the page makes.

use std::collections::HashMap;
use std::future::poll_fn;
use std::net::Ipv4Addr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes, HttpBody, to_bytes};
use axum::extract::{Request, State as Of};
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::Response;
use percent_encoding::percent_decode_str;
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, Semaphore};

use crate::guard::{Code, Guard, Secret, is_call, only};
use crate::preview::Previews;
use crate::serve::serve;
use crate::sites::{self, Open};
use crate::state::State;
use crate::trouble::{Trouble, odd_request};
use crate::{
    embedded, faults, library, pages, pictures, publishing, reveal, running, security, settings,
    themes,
};

/// Names the site that a call is about, as two windows can have two of them.
pub const SITE: &str = "x-alola-site";

/// Tells one window from another, as two can have the same page.
const WINDOW: &str = "x-alola-window";

/// Has the code that the browser was opened with.
const CODE: &str = "x-alola-code";

const MB: usize = 1024 * 1024;

/// The most that a call can send, in bytes, and that a picture can have. A page that can be
/// opened can be sent back, also if each letter of it needs six in JSON.
const LARGEST: usize = 6 * pages::LARGEST as usize + MB;
const LARGEST_PICTURE: usize = crate::pictures::LARGEST;

const JSON: &str = "application/json";

#[derive(Debug)]
pub struct App {
    pub guard: Guard,
    pub previews: Arc<Previews>,
    state: State,
    sites: RwLock<HashMap<String, Arc<Open>>>,
    /// The one that was opened last.
    last: Mutex<Option<String>>,
    /// For the browser that the program opens.
    code: Mutex<Option<Code>>,
    /// For a second start of the program. See `running`.
    pub again: Secret,
    /// Told when the page has ended the program.
    quit: Notify,
    /// Nothing new begins any more.
    is_ending: AtomicBool,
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
            code: Mutex::default(),
            again: Secret::new()?,
            quit: Notify::new(),
            is_ending: AtomicBool::new(false),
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
            ended = async { serve(own, router).await } => ended,
            ended = async { serve(preview, previews).await } => ended,
        }
    }
}

async fn answer(Of(app): Of<Arc<App>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path();
    let mut response = match app.guard.check(&parts.headers, path) {
        Err(trouble) => failed(&trouble),
        Ok(()) if is_call(path) => match called(app.clone(), &parts, body).await {
            Ok(Reply::Json(value)) => sent(StatusCode::OK, JSON, value.to_string()),
            Ok(Reply::Picture(kind, bytes)) => sent(StatusCode::OK, kind, bytes),
            Err(trouble) => failed(&trouble),
        },
        Ok(()) if path == "/proof" && parts.method == Method::GET => {
            let query = read_query(parts.uri.query().unwrap_or(""));
            let number = query.get("n").map_or("", String::as_str);
            sent(
                StatusCode::OK,
                "text/plain",
                app.guard.secret.proof(&app.guard.host, number),
            )
        }
        Ok(()) if path == "/code" && parts.method == Method::POST => {
            match app.swap(only(&parts.headers, CODE).unwrap_or("")) {
                Ok(secret) => sent(StatusCode::OK, "text/plain", secret),
                Err(trouble) => failed(&trouble),
            }
        }
        Ok(()) if path == "/again" && parts.method == Method::POST => {
            let given = only(&parts.headers, running::HEADER)
                .unwrap_or("")
                .to_owned();
            come_again(app.clone(), parts.uri.query().unwrap_or(""), given, body).await
        }
        // Nothing in the page itself is private.
        Ok(()) => match embedded::page(path) {
            Some((kind, bytes)) if parts.method == Method::GET => sent(StatusCode::OK, kind, bytes),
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
        // The preview is on the same computer, and shares no process with this.
        ("origin-agent-cluster", "?1"),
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

enum Reply {
    Json(Value),
    Picture(&'static str, Vec<u8>),
}

/// An address for a second start, which has to show that it knows the key. The answer
/// shows the same of this program.
async fn come_again(app: Arc<App>, query: &str, given: String, body: Body) -> Response {
    let number = read_query(query).remove("n").unwrap_or_default();
    let is_ending = app.is_ending.load(Ordering::SeqCst);
    if is_ending || !running::is_shown(&app.again, &app.guard.host, &number, &given) {
        let error = "This request doesn't come from the app.";
        return failed(&Trouble::new(403, error, ""));
    }
    let proof = running::sign(&app.again, &app.guard.host, &number);
    let folder = to_bytes(body, 64 * 1024).await.unwrap_or_default();
    let work = move || match std::str::from_utf8(&folder) {
        Ok("") => app.address_once(),
        Ok(folder) => app.open(folder).and_then(|_| app.address_once()),
        Err(_) => Err(odd_request("the folder isn't text")),
    };
    let mut response = match tokio::task::spawn_blocking(work).await {
        Ok(Ok(address)) => sent(StatusCode::OK, "text/plain", address),
        Ok(Err(trouble)) => failed(&trouble),
        Err(_) => failed(&Trouble::new(
            500,
            "Something went wrong in the app itself.",
            "",
        )),
    };
    if let Ok(proof) = HeaderValue::from_str(&proof) {
        response.headers_mut().insert(running::HEADER, proof);
    }
    response
}

/// How long the page has to hear that the program ends.
const LAST_WORDS: Duration = Duration::from_millis(300);

async fn called(app: Arc<App>, parts: &Parts, body: Body) -> Result<Reply, Trouble> {
    let path = parts.uri.path();
    // Before the picture is read, so that not two of them are in memory.
    let turn = match path.starts_with("/api/pictures") && parts.method == Method::POST {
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
        window: only(&parts.headers, WINDOW).map(str::to_owned),
        picture: if is_picture { bytes } else { Vec::new() },
        body: json,
    };
    let ends = parts.method == Method::POST && path == "/api/quit";
    let its = app.clone();
    let work = move || {
        let _turn = turn;
        its.call(&call)
    };
    let done = tokio::task::spawn_blocking(work).await;
    if ends && matches!(done, Ok(Ok(_))) {
        tokio::spawn(async move {
            tokio::time::sleep(LAST_WORDS).await;
            app.quit.notify_one();
        });
    }
    done.unwrap_or_else(|_| {
        let error = "Something went wrong in the app itself.";
        let hint = "Your text is still here. Try it again.";
        Err(Trouble::new(500, error, hint))
    })
}

/// After a refusal for its size, this much of a call is still read and thrown away. If the
/// app closed at once, the browser would lose the answer while it is sending.
const MOST_THROWN_AWAY: usize = 1024 * MB;
/// How long that may take, in all and without anything new.
const THROWING_AWAY: Duration = Duration::from_secs(30);
const SILENCE: Duration = Duration::from_secs(1);

/// The next part of what is sent, or nothing at its end. It fails if the sender goes away.
async fn next_part(body: &mut Body) -> Result<Option<Bytes>, axum::Error> {
    loop {
        let part = poll_fn(|context| Pin::new(&mut *body).poll_frame(context)).await;
        let Some(part) = part.transpose()? else {
            return Ok(None);
        };
        // Something else than data can only come after all of it.
        if let Ok(data) = part.into_data() {
            return Ok(Some(data));
        }
    }
}

/// What a call sends, up to `limit` bytes.
async fn read(headers: &HeaderMap, mut body: Body, limit: usize) -> Result<Vec<u8>, Trouble> {
    let length = only(headers, CONTENT_LENGTH).and_then(|length| length.parse::<usize>().ok());
    let mut is_too_large = length.is_some_and(|length| length > limit);
    let mut all = Vec::new();
    while !is_too_large {
        // A half of something is never used.
        let part = next_part(&mut body).await;
        match part.map_err(|_| odd_request("it broke off"))? {
            Some(part) if all.len() + part.len() > limit => is_too_large = true,
            Some(part) => all.extend_from_slice(&part),
            None => return Ok(all),
        }
    }
    drop(all);
    let throw_away = async {
        let mut thrown = 0;
        while let Ok(Ok(Some(part))) = tokio::time::timeout(SILENCE, next_part(&mut body)).await {
            thrown += part.len();
            if thrown > MOST_THROWN_AWAY {
                break;
            }
        }
    };
    let _ = tokio::time::timeout(THROWING_AWAY, throw_away).await;
    let error = format!("This is larger than {} MB.", limit / MB);
    Err(Trouble::new(413, error, "Make it smaller, or split it."))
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
    window: Option<String>,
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

    /// The address for the browser that the program opens. It works once, and for a minute.
    pub fn address_once(&self) -> Result<String, Trouble> {
        let code = Code::new()?;
        let address = format!("http://{}/#once-{}", self.guard.host, code.text());
        *self.code.lock().unwrap_or_else(PoisonError::into_inner) = Some(code);
        Ok(address)
    }

    /// Gives the secret for the code, which is used up by that.
    fn swap(&self, given: &str) -> Result<String, Trouble> {
        let mut code = self.code.lock().unwrap_or_else(PoisonError::into_inner);
        match code.take_if(|code| code.is(given)) {
            Some(_) => Ok(self.guard.secret.text().to_owned()),
            None => {
                let error = "This address worked once, for a minute.";
                let hint = "Open the address that the program shows in its own window.";
                Err(Trouble::new(403, error, hint))
            }
        }
    }

    pub fn open(&self, folder: &str) -> Result<Value, Trouble> {
        self.add(Open::at(&self.state, folder)?)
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

    /// The page has asked for the end. A site that is on its way out is stopped only if
    /// that is wanted, and only as long as readers have nothing new.
    fn end(&self, stop: bool) -> Result<Value, Trouble> {
        self.is_ending.store(true, Ordering::SeqCst);
        let sites = self.sites.read().unwrap_or_else(PoisonError::into_inner);
        let sites: Vec<Arc<Open>> = sites.values().cloned().collect();
        let ready =
            sites
                .iter()
                .try_for_each(|site| match (publishing::is_publishing(site), stop) {
                    (false, _) => Ok(()),
                    (true, true) => publishing::stop(site).map(|_| ()),
                    (true, false) => {
                        let error = "A site is being published just now.";
                        let hint = "Wait until it is out, or stop it first.";
                        Err(Trouble::new(409, error, hint).with("code", "publishing"))
                    }
                });
        if ready.is_err() {
            self.is_ending.store(false, Ordering::SeqCst);
        }
        ready.map(|()| json!({}))
    }

    /// Answers once the page has ended the program.
    pub async fn told_to_quit(&self) {
        self.quit.notified().await;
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

    /// Opens the site of the last time, if it is still there.
    pub fn open_last(&self) {
        let recent = self.state.recent();
        if let Some(folder) = recent.first().and_then(|site| site["folder"].as_str()) {
            let _ = self.open(folder);
        }
    }

    /// The page and the site that it is about.
    fn start(&self, call: &Call) -> Value {
        let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let last = last.clone();
        // A window that already has one keeps it.
        let own = call.site.as_deref().and_then(|id| self.find(id));
        let open = own.or_else(|| self.find(&last?));
        let (home, new_in) = sites::usual_folders();
        json!({
            "name": crate::NAME,
            "version": env!("CARGO_PKG_VERSION"),
            "home": home,
            "new_in": new_in,
            "mode": self.state.mode(),
            "recent": self.state.recent(),
            "open": open.map(|site| site.to_json()),
            "takes_heic": pictures::takes_heic(),
        })
    }

    fn call(&self, call: &Call) -> Result<Reply, Trouble> {
        let made = match (call.method.as_str(), &*call.path) {
            ("POST", "/api/quit") => self.end(call.is("stop")?)?,
            _ if self.is_ending.load(Ordering::SeqCst) => {
                return Err(Trouble::new(503, "Alola is ending.", "Start it again."));
            }
            ("GET", "/api/start") => self.start(call),
            ("PUT", "/api/app") => {
                let mode = call.text("mode")?;
                if !["", "light", "dark"].contains(&mode) {
                    return Err(odd_request("mode is light, dark or empty"));
                }
                self.state.set_mode(mode)?;
                json!({})
            }
            ("GET", "/api/folders") => {
                sites::folders(call.query.get("in").map_or("", String::as_str))?
            }
            ("POST", "/api/open") => json!({ "site": self.open(call.text("folder")?)? }),
            ("POST", "/api/new") => {
                let title = call.maybe("title")?.unwrap_or("");
                let site = Open::make(&self.state, call.text("folder")?, title)?;
                json!({ "site": self.add(site)? })
            }
            ("GET", "/api/theme/headers") => themes::headers(),
            ("GET", "/api/theme/picture") => {
                let bytes = themes::picture(call.asked("name")?);
                let none = || Trouble::new(404, "There is no picture of this theme.", "");
                return Ok(Reply::Picture(
                    "image/jpeg",
                    bytes.ok_or_else(none)?.to_vec(),
                ));
            }
            _ => return self.call_site(call),
        };
        Ok(Reply::Json(made))
    }

    fn call_site(&self, call: &Call) -> Result<Reply, Trouble> {
        let site = call.site.as_deref().and_then(|id| self.find(id));
        let site = &site.ok_or_else(|| {
            let error = "This site isn't open any more.";
            Trouble::new(410, error, "Open it again. Text that wasn't saved is kept.")
        })?;
        let seen = call.maybe("seen");
        let window = call.window.as_deref();
        let made = match (call.method.as_str(), &*call.path) {
            ("GET", "/api/pages") => pages::list(site),
            ("GET", "/api/find") => pages::find(site, call.asked("words")?),
            ("GET", "/api/page") => pages::get(site, call.asked("file")?),
            ("PUT", "/api/page") => {
                pages::save(site, call.text("file")?, call.text("text")?, seen?, window)
            }
            ("POST", "/api/page/fields") => {
                let other = call.maybe("other")?;
                pages::change_fields(site, call.text("text")?, call.map("set")?, other)
            }
            ("POST", "/api/page/new") => {
                let is_post = match call.text("template")? {
                    "post" => true,
                    "page" => false,
                    _ => return Err(odd_request("template is post or page")),
                };
                pages::make(site, call.text("folder")?, call.text("title")?, is_post)
            }
            ("POST", "/api/page/state") => {
                let (file, to) = (call.text("file")?, call.text("to")?);
                pages::change_state(site, file, seen?, to, call.maybe("date")?)
            }
            ("POST", "/api/page/rename") => {
                pages::rename(site, call.text("file")?, seen?, call.text("name")?)
            }
            ("POST", "/api/page/bin") => pages::throw(site, call.text("file")?, seen?),
            ("GET", "/api/bin") => pages::thrown(site),
            ("POST", "/api/bin/back") => pages::put_back(site, call.text("id")?),
            ("POST", "/api/bin/keep") => {
                pages::keep_in_bin(site, call.text("file")?, call.text("text")?)
            }
            ("PUT", "/api/safety") => {
                pages::keep_safety(site, call.text("file")?, call.text("text")?, seen?, window)
            }
            ("DELETE", "/api/safety") => pages::drop_safety(site, call.asked("file")?, window),
            ("PUT", "/api/preview") => self.previews.put(site, &call.body),
            ("GET", "/api/themes") => themes::list(site),
            ("POST", "/api/theme") => themes::use_theme(site, call.text("name")?),
            ("POST", "/api/theme/add") => themes::add(site, call.text("folder")?),
            ("GET", "/api/theme/offers") => themes::offers(site, call.asked("name")?),
            ("GET", "/api/settings") => settings::get(site),
            ("PUT", "/api/settings") => settings::put(site, &call.body),
            ("GET", "/api/pictures") => library::list(site),
            ("GET", "/api/pictures/file") => {
                let (kind, bytes) = library::read(site, call.asked("name")?)?;
                return Ok(Reply::Picture(kind, bytes));
            }
            ("POST", "/api/pictures") => {
                let keep = call.query.get("keep_size");
                let keep = keep.is_some_and(|keep| keep == "1" || keep == "true");
                let instead = call.query.get("instead").map(String::as_str);
                library::add(site, call.asked("name")?, &call.picture, keep, instead)
            }
            ("POST", "/api/pictures/clean") => library::clean(site, &call.texts("files")?),
            ("GET", "/api/check") => faults::look(site),
            ("POST", "/api/security") => security::look(site, &call.body),
            ("POST", "/api/reveal") => {
                let place = reveal::place(site, call.text("what")?, call.maybe("file")?)?;
                reveal::reveal(&place).map(|()| json!({}))
            }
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
            ("POST", "/api/publish/stop") => publishing::stop(site),
            ("GET", "/api/publish/progress") => Ok(publishing::progress(site)),
            ("GET", "/api/publish/before") => pages::before(site, call.asked("file")?),
            _ => Err(Trouble::new(404, "The app has no such call.", "")),
        };
        made.map(Reply::Json)
    }
}
