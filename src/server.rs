//! The HTTP server: turns requests into pages of a `Site` or static files.

use std::cell::OnceCell;
use std::future::IntoFuture;
use std::io::{self, ErrorKind, IsTerminal as _, Write as _};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use arc_swap::ArcSwap;
use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{
    ALLOW, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HOST, IF_MODIFIED_SINCE,
    IF_NONE_MATCH, LAST_MODIFIED, LOCATION, REFERRER_POLICY, RETRY_AFTER, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::Response;
use jiff::Timestamp;
use jiff::fmt::rfc2822::{DateTimeParser, DateTimePrinter};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, oneshot};
use tokio::time::timeout;
use tokio_util::io::ReaderStream;

use crate::log::Log;
use crate::security;
use crate::site::{PageRequest, PageResponse, Site, is_local_host, public_error_page};
use crate::static_files::{StaticFile, Target};
use crate::watch::Prepared;

/// The longest path and query, in bytes.
const URL_LIMIT: usize = 8 * 1024;

/// How many requests may wait for their page to be made.
const QUEUE: usize = 512;

/// How long they may wait.
const PATIENCE: Duration = Duration::from_secs(5);

/// How long running requests may take once the server is told to stop.
const GRACE: Duration = Duration::from_secs(5);

/// How much of a file is read at once, in bytes.
const CHUNK: usize = 64 * 1024;

/// How long to wait for the last lines of the log.
const LAST_LINES: Duration = Duration::from_millis(500);

/// How much of a path is logged, in characters.
const LOGGED_PATH: usize = 200;

const PLAIN: &str = "text/plain; charset=utf-8";

/// Answers requests with whatever site is in `site` at that time.
pub fn router(site: Arc<ArcSwap<Site>>) -> Router {
    router_with(site, Log::to_stderr(), false)
}

/// The same without a log, for tools that only want the answers.
pub fn quiet_router(site: Arc<ArcSwap<Site>>) -> Router {
    router_with(site, Log::new(io::sink(), 1), false)
}

fn router_with(site: Arc<ArcSwap<Site>>, log: Log, is_private: bool) -> Router {
    let cpus = std::thread::available_parallelism().map_or(2, usize::from);
    with_server(Server {
        site,
        renders: Renders::new(cpus.max(2), QUEUE, PATIENCE),
        listing: Arc::new(Semaphore::new(1)),
        log,
        page: Site::handle_while,
        is_private,
    })
}

fn with_server(server: Server) -> Router {
    Router::new().fallback(answer).with_state(server)
}

/// Serves the site in the folder `root` until the process is told to stop.
pub fn run(root: &Path, listen: SocketAddr) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new().context("cannot start the server")?;
    let log = Log::to_stderr();
    log_panics(log.clone());
    let result = runtime.block_on(serve(root, listen, &log));
    // A page can't be cancelled, so don't wait for those still being made.
    runtime.shutdown_background();
    log.finish(LAST_LINES);
    result
}

/// Without this, panics go to stderr directly, and in several lines.
fn log_panics(log: Log) {
    std::panic::set_hook(Box::new(move |panic| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("without a name").to_owned();
        log.line("panic", &format!("thread {name}: {panic}"));
    }));
}

/// `axum::serve` has no time limit for a visitor who sends or reads slowly,
/// and no limit on connections. A proxy has them.
fn needs_proxy(listen: SocketAddr) -> Option<String> {
    let is_local = listen.ip().to_canonical().is_loopback();
    (!is_local).then(|| {
        format!(
            "others can reach {listen}, so a proxy such as nginx or Caddy must be in front: \
             slow or very many connections aren't limited here"
        )
    })
}

async fn serve(root: &Path, listen: SocketAddr, log: &Log) -> Result<()> {
    // Before the site is read, so that no change is lost in between.
    let prepared = Prepared::new(root.to_owned(), log.clone());
    let site =
        Site::load(root).with_context(|| format!("can't load the site in {}", root.display()))?;
    let mut warnings = site.warnings.clone();
    warnings.extend(crate::htaccess::above(root));
    warnings.extend(needs_proxy(listen));
    log.lines("warning", &warnings);
    let stop = stop_signal().context("cannot wait for signals")?;
    let listener = TcpListener::bind(listen)
        .await
        .map_err(|e| match e.kind() {
            ErrorKind::AddrInUse => anyhow!(
                "can't listen on {listen}: another program uses this port; \
                 stop it, or choose another port with --listen"
            ),
            _ => anyhow!("can't listen on {listen}: {e}"),
        })?;
    let address = listener.local_addr().context("cannot start the server")?;
    // Whether anyone reads this doesn't matter.
    let _ = writeln!(
        io::stdout(),
        "Serving {} on http://{address}/",
        root.display()
    );

    let (stopping, told) = oneshot::channel::<()>();
    let site = Arc::new(ArcSwap::from_pointee(site));
    let _watching = prepared
        .and_then(|prepared| prepared.start(site.clone()))
        .inspect_err(|e| {
            let msg = format!("changes to the site need a restart, as it can't be watched: {e:#}");
            log.line("watch", &msg);
        });
    // Somebody sits at this computer and writes. A site for the public runs as a
    // service, whose log isn't a terminal. A visitor can send any `Host`.
    let is_private = address.ip().to_canonical().is_loopback() && io::stderr().is_terminal();
    let router = router_with(site, log.clone(), is_private);
    let server = axum::serve(listener, router).with_graceful_shutdown(async {
        let _ = told.await;
    });
    let server = tokio::spawn(server.into_future());
    stop.await;
    drop(stopping);
    if timeout(GRACE, server).await.is_err() {
        log.line("stopping", "some requests took too long and were cut off");
    }
    Ok(())
}

/// Waits for Ctrl-C or SIGTERM. It counts signals from now on, not only once
/// it is awaited.
#[cfg(unix)]
fn stop_signal() -> io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    })
}

/// The same for Ctrl-C and Ctrl-Break, and when the window is closed.
#[cfg(windows)]
fn stop_signal() -> io::Result<impl Future<Output = ()>> {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};
    let (mut stop, mut stop_too, mut close) = (ctrl_c()?, ctrl_break()?, ctrl_close()?);
    Ok(async move {
        tokio::select! {
            _ = stop.recv() => {}
            _ = stop_too.recv() => {}
            _ = close.recv() => {}
        }
    })
}

#[derive(Clone)]
struct Server {
    site: Arc<ArcSwap<Site>>,
    renders: Renders,
    /// To make all pages for a sitemap or feed. As there is one place for this, it
    /// takes no more than one of the places in `renders`.
    listing: Arc<Semaphore>,
    log: Log,
    /// `Site::handle_while`. Tests use another one.
    page: MakePage,
    /// Whether error pages may say what is wrong, if the `Host` is this computer too.
    is_private: bool,
}

type MakePage = fn(&Site, &PageRequest, &dyn Fn() -> bool) -> PageResponse;

/// Limits how many pages are made at once.
#[derive(Clone)]
struct Renders {
    running: Arc<Semaphore>,
    queue: Arc<Semaphore>,
    patience: Duration,
}

#[derive(Debug, PartialEq)]
enum Failure {
    Busy,
    Panic,
}

impl Renders {
    fn new(running: usize, queue: usize, patience: Duration) -> Renders {
        Renders {
            running: Arc::new(Semaphore::new(running)),
            queue: Arc::new(Semaphore::new(queue)),
            patience,
        }
    }

    /// Runs `work` where it may block, once it is its turn.
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Failure> {
        let place = self.queue.try_acquire().map_err(|_| Failure::Busy)?;
        let turn = timeout(self.patience, self.running.clone().acquire_owned()).await;
        let Ok(Ok(turn)) = turn else {
            return Err(Failure::Busy);
        };
        drop(place);
        let work = move || {
            // Until the work ends, also if the visitor has gone by then.
            let _turn = turn;
            work()
        };
        let done = tokio::task::spawn_blocking(work).await;
        done.map_err(|_| Failure::Panic)
    }
}

async fn answer(State(server): State<Server>, request: Request) -> Response {
    // The body is dropped, so it isn't read.
    let (parts, _) = request.into_parts();
    let is_head = parts.method == Method::HEAD;
    // One for the page and the headers, as a new one can come in between.
    let site = server.site.load_full();
    let mut response = if is_head || parts.method == Method::GET {
        let site = site.clone();
        server.respond(site, &parts.uri, &parts.headers).await
    } else {
        let mut refused = plain(
            StatusCode::METHOD_NOT_ALLOWED,
            "Only GET and HEAD work here.",
        );
        let allowed = HeaderValue::from_static("GET, HEAD");
        refused.headers_mut().insert(ALLOW, allowed);
        refused
    };
    let headers = response.headers_mut();
    let kind = headers
        .get(CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok());
    // Its names were checked when the settings were read.
    if let Ok(policy) = HeaderValue::from_str(&site.policy(kind.unwrap_or(""))) {
        headers.insert(CONTENT_SECURITY_POLICY, policy);
    }
    for (name, value) in [
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (REFERRER_POLICY, security::REFERRER_POLICY),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    if is_head {
        *response.body_mut() = Body::empty();
    }
    response
}

impl Server {
    async fn respond(
        &self,
        site: Arc<Site>,
        uri: &axum::http::Uri,
        headers: &HeaderMap,
    ) -> Response {
        let length = uri.path().len() + uri.query().map_or(0, str::len);
        if length > URL_LIMIT {
            return plain(StatusCode::URI_TOO_LONG, "This address is too long.");
        }
        let host = match headers.get(HOST) {
            Some(host) => host.to_str().unwrap_or_default(),
            None => uri.authority().map_or("", |authority| authority.as_str()),
        };
        let mut request = PageRequest {
            path: String::new(),
            query: uri.query().map(str::to_owned),
            host: host.to_owned(),
            https: false,
        };
        let url = logged_path(uri.path());
        // A proxy at the same computer passes on what a visitor far away asks.
        let says_why = self.is_private && is_local_host(&request.host) && !is_passed_on(headers);
        match site.files.target(uri.path()) {
            Target::Page(path) => {
                request.path = path;
                self.page(site, url, request, says_why, self.page).await
            }
            Target::File(wanted) => {
                let files = site.clone();
                let (path, log) = (url.clone(), self.log.clone());
                let open = move || {
                    let found = files.files.open(&wanted);
                    if let Err(e) = &found {
                        log.line(&path, &format!("cannot read this file: {e}"));
                    }
                    found
                };
                match tokio::task::spawn_blocking(open).await {
                    Ok(Ok(Some(file))) => send_file(file, headers),
                    Ok(Ok(None)) => self.not_found(site, url, request, says_why).await,
                    Ok(Err(e)) if e.kind() == ErrorKind::PermissionDenied => {
                        self.not_found(site, url, request, says_why).await
                    }
                    _ => server_error(),
                }
            }
            Target::Nothing => self.not_found(site, url, request, says_why).await,
        }
    }

    async fn not_found(
        &self,
        site: Arc<Site>,
        url: String,
        request: PageRequest,
        says_why: bool,
    ) -> Response {
        let page: MakePage = |site, request, _| site.not_found(request.clone());
        self.page(site, url, request, says_why, page).await
    }

    /// Tells one request at a time that it may make all pages of `site`, for as long
    /// as the server has no newer one. It takes the place when it is first asked.
    fn may_list(&self, site: &Arc<Site>) -> impl Fn() -> bool + Send + use<> {
        let (places, current, site) = (self.listing.clone(), self.site.clone(), site.clone());
        let place = OnceCell::new();
        move || {
            let place = place.get_or_init(|| places.clone().try_acquire_owned().ok());
            place.is_some() && Arc::ptr_eq(&current.load(), &site)
        }
    }

    /// `url` is what the visitor asked for, for the log. `says_why` is whether the page
    /// may say what is wrong.
    async fn page(
        &self,
        site: Arc<Site>,
        url: String,
        request: PageRequest,
        says_why: bool,
        make: MakePage,
    ) -> Response {
        let (path, log) = (url.clone(), self.log.clone());
        let may_list = self.may_list(&site);
        let work = move || {
            let mut page = make(&site, &request, &may_list);
            for warning in &page.warnings {
                log.line(&path, &format!("warning: {warning}"));
            }
            if page.status == 404 {
                log.lines("warning", &site.news());
            }
            if let Some(error) = &page.error {
                log.line(&path, &format!("error {}: {error}", page.status));
                if !says_why {
                    page.body = public_error_page(page.status);
                }
            }
            page
        };
        match self.renders.run(work).await {
            Ok(page) => {
                let status = StatusCode::from_u16(page.status);
                let status = status.unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
                let mut response = whole(status, page.content_type, page.body);
                if let Some(url) = page.location.and_then(|url| url.parse().ok()) {
                    response.headers_mut().insert(LOCATION, url);
                }
                if status == StatusCode::SERVICE_UNAVAILABLE {
                    retry_later(&mut response);
                }
                response
            }
            Err(Failure::Busy) => {
                self.log
                    .line(&url, "error 503: too many pages are being made");
                let text = "The server is too busy. Please try again soon.";
                let mut response = plain(StatusCode::SERVICE_UNAVAILABLE, text);
                retry_later(&mut response);
                response
            }
            Err(Failure::Panic) => {
                self.log
                    .line(&url, "error 500: the page stopped with a panic");
                server_error()
            }
        }
    }
}

/// Whether a proxy says that it passes on what somebody else asks.
fn is_passed_on(headers: &HeaderMap) -> bool {
    headers.keys().any(|name| {
        let name = name.as_str();
        ["forwarded", "via", "x-real-ip"].contains(&name) || name.starts_with("x-forwarded-")
    })
}

fn logged_path(path: &str) -> String {
    let mut short: String = path.chars().take(LOGGED_PATH).collect();
    if short.len() < path.len() {
        short.push_str("...");
    }
    short
}

fn retry_later(response: &mut Response) {
    let seconds = HeaderValue::from_static("5");
    response.headers_mut().insert(RETRY_AFTER, seconds);
}

fn server_error() -> Response {
    let text = "Something went wrong on the server.";
    plain(StatusCode::INTERNAL_SERVER_ERROR, text)
}

fn plain(status: StatusCode, text: &'static str) -> Response {
    whole(status, PLAIN, format!("{text}\n"))
}

fn whole(status: StatusCode, content_type: &'static str, body: String) -> Response {
    let length = HeaderValue::from(body.len());
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(CONTENT_LENGTH, length);
    response
}

fn send_file(found: StaticFile, request: &HeaderMap) -> Response {
    // HTTP has whole seconds only, and no dates which are still to come.
    let modified = found
        .modified
        .and_then(|time| Timestamp::try_from(time).ok())
        .map(|time| time.min(Timestamp::now()).as_second());
    let date = modified
        .and_then(|time| Timestamp::from_second(time).ok())
        .and_then(|time| {
            let date = DateTimePrinter::new().timestamp_to_rfc9110_string(&time);
            HeaderValue::from_str(&date.ok()?).ok()
        });
    let known = request
        .get(IF_MODIFIED_SINCE)
        // This one decides if it is there. It names a version, and files
        // have none here.
        .filter(|_| !request.contains_key(IF_NONE_MATCH))
        .and_then(|date| DateTimeParser::new().parse_timestamp(date).ok())
        .map(|time| time.as_second());
    let is_known = matches!((known, modified), (Some(known), Some(own)) if own <= known);

    let mut response = if is_known {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NOT_MODIFIED;
        // The browser renews the rules with it, and these depend on the type.
        let kind = HeaderValue::from_static(found.content_type);
        response.headers_mut().insert(CONTENT_TYPE, kind);
        response
    } else {
        // If the file shrinks now, the connection ends early, and the visitor
        // can tell.
        let file = tokio::fs::File::from_std(found.file).take(found.length);
        let stream = ReaderStream::with_capacity(file, CHUNK);
        let mut response = Response::new(Body::from_stream(stream));
        let headers = response.headers_mut();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(found.content_type));
        headers.insert(CONTENT_LENGTH, HeaderValue::from(found.length));
        response
    };
    if let Some(date) = date {
        response.headers_mut().insert(LAST_MODIFIED, date);
    }
    response
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::{Receiver, Sender, channel};

    use axum::body::to_bytes;
    use tower::ServiceExt;

    use super::*;
    use crate::log::tests::{Kept, Stuck};

    /// A server with one place to make pages and one to wait. `/panic`
    /// panics, and `/slow` waits for the test.
    fn server(root: &Path) -> (Server, Kept) {
        for (name, text) in [
            ("themes/default/index.twig", "{{ content }}"),
            ("themes/default/pico-theme.yml", "api_version: 3"),
            ("content/index.md", "Home"),
            ("assets/a.txt", "asset"),
            ("content/bad.md", "---\na: [\n---\n"),
            ("config/a.yml", "alola_plugins: PicoRobots"),
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let kept = Kept::default();
        let server = Server {
            site: Arc::new(ArcSwap::from_pointee(Site::load(root).unwrap())),
            renders: Renders::new(1, 1, Duration::from_millis(50)),
            listing: Arc::new(Semaphore::new(1)),
            log: Log::new(kept.clone(), 100),
            page: |site, request, may_list| match &*request.path {
                "/panic" => panic!("as the test wants"),
                _ => site.handle_while(request, may_list),
            },
            is_private: false,
        };
        (server, kept)
    }

    async fn get(server: &Server, url: &str) -> (Response, String) {
        let request = Request::get(url).body(Body::empty()).unwrap();
        let response = with_server(server.clone()).oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        (Response::from_parts(parts, Body::empty()), text)
    }

    /// Work which says that it has begun, and then waits for a signal.
    fn slow() -> (impl FnOnce() + Send + 'static, Receiver<()>, Sender<()>) {
        let (begun, has_begun) = channel();
        let (end, may_end) = channel::<()>();
        let work = move || {
            begun.send(()).unwrap();
            let _ = may_end.recv();
        };
        (work, has_begun, end)
    }

    async fn wait_for(signal: Receiver<()>) {
        let wait = move || signal.recv_timeout(Duration::from_secs(20)).unwrap();
        tokio::task::spawn_blocking(wait).await.unwrap();
    }

    #[tokio::test]
    async fn a_busy_server_says_so_and_still_sends_files() {
        let root = tempfile::tempdir().unwrap();
        let (server, kept) = server(root.path());
        let (work, has_begun, end) = slow();
        let renders = server.renders.clone();
        let running = tokio::spawn(async move { renders.run(work).await });
        wait_for(has_begun).await;

        let (response, text) = get(&server, "/").await;
        assert_eq!(response.status(), 503);
        assert_eq!(response.headers()["retry-after"], "5");
        assert!(text.contains("too busy"), "{text}");
        let (response, text) = get(&server, "/assets/a.txt").await;
        assert_eq!((response.status().as_u16(), &*text), (200, "asset"));

        end.send(()).unwrap();
        assert_eq!(running.await.unwrap(), Ok(()));
        assert_eq!(get(&server, "/").await.0.status(), 200);
        server.log.finish(Duration::from_secs(20));
        assert_eq!(kept.text(), "/: error 503: too many pages are being made\n");
    }

    #[tokio::test]
    async fn a_page_waits_for_its_turn_in_a_short_queue() {
        let renders = Renders::new(1, 1, Duration::from_secs(20));
        let (work, has_begun, end) = slow();
        let first = tokio::spawn({
            let renders = renders.clone();
            async move { renders.run(work).await }
        });
        wait_for(has_begun).await;
        let second = tokio::spawn({
            let renders = renders.clone();
            async move { renders.run(|| 2).await }
        });
        while renders.queue.available_permits() > 0 {
            tokio::task::yield_now().await;
        }
        // The queue is full, so this one needn't wait to be told.
        assert_eq!(renders.run(|| 3).await, Err(Failure::Busy));
        end.send(()).unwrap();
        assert_eq!(first.await.unwrap(), Ok(()));
        assert_eq!(second.await.unwrap(), Ok(2));
    }

    #[tokio::test]
    async fn a_page_counts_until_it_ends_even_if_the_visitor_has_gone() {
        let renders = Renders::new(1, 1, Duration::from_millis(50));
        let (work, has_begun, end) = slow();
        let visitor = tokio::spawn({
            let renders = renders.clone();
            async move { renders.run(work).await }
        });
        wait_for(has_begun).await;
        visitor.abort();
        assert!(visitor.await.unwrap_err().is_cancelled());
        assert_eq!(renders.run(|| 1).await, Err(Failure::Busy));
        end.send(()).unwrap();
        let patient = Renders {
            patience: Duration::from_secs(20),
            ..renders
        };
        assert_eq!(patient.run(|| 1).await, Ok(1));
    }

    #[tokio::test]
    async fn a_panic_is_a_500_and_the_server_carries_on() {
        let root = tempfile::tempdir().unwrap();
        let (server, kept) = server(root.path());
        // More often than there are places.
        for _ in 0..3 {
            let (response, text) = get(&server, "/panic").await;
            assert_eq!(response.status(), 500);
            assert!(!text.contains("test"), "{text}");
        }
        assert_eq!(get(&server, "/").await.0.status(), 200);
        server.log.finish(Duration::from_secs(20));
        let line = "/panic: error 500: the page stopped with a panic\n";
        assert_eq!(kept.text(), line.repeat(3));
    }

    #[tokio::test]
    async fn only_somebody_at_this_computer_sees_what_is_wrong() {
        let root = tempfile::tempdir().unwrap();
        let (mut server, kept) = server(root.path());
        let local = [
            "localhost:8080",
            "LOCALHOST",
            "127.0.0.1:8080",
            "[::1]:8080",
        ];
        let others = [
            "example.com",
            "localhost.example.com",
            "127.0.0.1.example.com",
            "192.0.2.1",
            "",
        ];
        for (is_private, hosts, says_why) in [
            (true, &local[..], true),
            (true, &others[..], false),
            (false, &local[..], false),
            (false, &others[..], false),
        ] {
            server.is_private = is_private;
            for host in hosts {
                let request = Request::get("/bad").header(HOST, *host);
                let request = request.body(Body::empty()).unwrap();
                let response = with_server(server.clone()).oneshot(request).await.unwrap();
                assert_eq!(response.status(), 500);
                let length = response.headers()[CONTENT_LENGTH].clone();
                let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
                assert_eq!(length, body.len().to_string());
                let text = String::from_utf8(body.to_vec()).unwrap();
                assert!(text.contains("This page can't be shown."), "{text}");
                assert_eq!(text.contains("bad.md"), says_why, "{is_private} {host}");
                assert_eq!(text.contains("<pre>"), says_why, "{is_private} {host}");
            }
        }
        // The log has it each time.
        server.log.finish(Duration::from_secs(20));
        assert_eq!(kept.text().matches("content/bad.md:2").count(), 18);
    }

    /// A proxy at this computer may leave the `Host` as the visitor sent it.
    #[tokio::test]
    async fn a_visitor_through_a_proxy_does_not_see_what_is_wrong() {
        let root = tempfile::tempdir().unwrap();
        let (mut server, _) = server(root.path());
        server.is_private = true;
        for (name, says_why) in [
            ("accept", true),
            ("forwarded", false),
            ("via", false),
            ("x-real-ip", false),
            ("x-forwarded-for", false),
            ("X-Forwarded-Proto", false),
        ] {
            let request = Request::get("/bad").header(HOST, "localhost");
            let request = request.header(name, "x").body(Body::empty()).unwrap();
            let response = with_server(server.clone()).oneshot(request).await.unwrap();
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let text = String::from_utf8(body.to_vec()).unwrap();
            assert_eq!(text.contains("bad.md"), says_why, "{name}");
        }
    }

    #[tokio::test]
    async fn an_htaccess_that_can_no_longer_be_read_is_logged_once() {
        let root = tempfile::tempdir().unwrap();
        let (server, kept) = server(root.path());
        assert_eq!(get(&server, "/assets/a.txt").await.0.status(), 200);
        // A folder can't be read as a file, whatever the rights are.
        fs::create_dir(root.path().join("assets/.htaccess")).unwrap();
        for _ in 0..3 {
            assert_eq!(get(&server, "/assets/a.txt").await.0.status(), 404);
        }
        assert_eq!(get(&server, "/").await.0.status(), 200);
        fs::create_dir(root.path().join(".htaccess")).unwrap();
        for _ in 0..3 {
            assert_eq!(get(&server, "/").await.0.status(), 404);
        }
        server.log.finish(Duration::from_secs(20));
        let text = kept.text();
        assert_eq!(text.lines().count(), 2, "{text}");
        for start in [
            "warning: assets/.htaccess: it can't be read, so everything in its folder is closed",
            "warning: .htaccess: it can't be read, so the whole site is closed",
        ] {
            assert!(text.lines().any(|line| line.starts_with(start)), "{text}");
        }
    }

    /// Other tests may panic as well at that time.
    #[test]
    fn a_panic_is_logged_in_one_line() {
        let kept = Kept::default();
        let log = Log::new(kept.clone(), 100);
        let before = std::panic::take_hook();
        log_panics(log.clone());
        let failed = std::panic::catch_unwind(|| panic!("odd\n\u{1b}text"));
        std::panic::set_hook(before);
        assert!(failed.is_err());
        log.finish(Duration::from_secs(20));
        let text = kept.text();
        let line = text.lines().find(|line| line.contains("odd")).unwrap();
        assert!(line.starts_with("panic: thread "), "{line}");
        assert!(line.replace('\\', "/").contains("src/server.rs:"), "{line}");
        assert!(line.ends_with("\\nodd\\n\\u{1b}text"), "{line}");
    }

    /// The end of `run` can't wait for the writer either.
    #[tokio::test]
    async fn a_log_which_nobody_reads_stops_nothing() {
        let root = tempfile::tempdir().unwrap();
        let (mut server, _) = server(root.path());
        let (stuck, _never, _) = Stuck::new();
        server.log = Log::new(stuck, 2);
        for _ in 0..20 {
            assert_eq!(get(&server, "/bad").await.0.status(), 500);
            assert_eq!(get(&server, "/").await.0.status(), 200);
            assert_eq!(get(&server, "/assets/a.txt").await.1, "asset");
        }
        let start = std::time::Instant::now();
        server.log.finish(LAST_LINES);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn a_long_path_is_cut_in_the_log() {
        let root = tempfile::tempdir().unwrap();
        let (mut server, kept) = server(root.path());
        server.page = |site, request, _| {
            let mut page = site.handle(request);
            page.warnings.push("odd".into());
            page
        };
        get(&server, &format!("/{}", "a".repeat(5000))).await;
        server.log.finish(Duration::from_secs(20));
        let wanted = format!("/{}...: warning: odd\n", "a".repeat(199));
        assert_eq!(kept.text(), wanted);
    }

    #[test]
    fn only_an_address_which_others_can_reach_needs_a_proxy() {
        for (listen, is_needed) in [
            ("127.0.0.1:80", false),
            ("127.1.2.3:80", false),
            ("[::1]:80", false),
            ("[::ffff:127.0.0.1]:80", false),
            ("0.0.0.0:80", true),
            ("[::]:80", true),
            ("192.168.1.2:80", true),
        ] {
            let warning = needs_proxy(listen.parse().unwrap());
            assert_eq!(warning.is_some(), is_needed, "{listen}: {warning:?}");
        }
    }

    #[tokio::test]
    async fn one_at_a_time_makes_the_pages_for_a_sitemap() {
        let root = tempfile::tempdir().unwrap();
        let (server, _) = server(root.path());
        let site = server.site.load_full();
        let (first, second) = (server.may_list(&site), server.may_list(&site));
        assert!(first() && first() && !second());
        let (response, text) = get(&server, "/sitemap.xml").await;
        assert_eq!(response.status(), 503, "{text}");
        assert_eq!(response.headers()["retry-after"], "5");
        for url in ["/", "/robots.txt"] {
            assert_eq!(get(&server, url).await.0.status(), 200, "{url}");
        }
        // The old site is no longer worth it, and the place is free for the new one.
        let new = Arc::new(Site::load(root.path()).unwrap());
        server.site.store(new);
        assert!(!first());
        drop((first, second));
        assert_eq!(get(&server, "/sitemap.xml").await.0.status(), 200);
        // Now nothing has to be made.
        let _busy = server.listing.clone().try_acquire_owned().unwrap();
        assert_eq!(get(&server, "/sitemap.xml").await.0.status(), 200);
    }

    #[tokio::test]
    async fn a_new_site_is_used_at_once() {
        let root = tempfile::tempdir().unwrap();
        let (server, _) = server(root.path());
        fs::write(root.path().join("content/index.md"), "New").unwrap();
        assert_eq!(get(&server, "/").await.1, "<p>Home</p>");
        server
            .site
            .store(Arc::new(Site::load(root.path()).unwrap()));
        assert_eq!(get(&server, "/").await.1, "<p>New</p>");
    }
}
