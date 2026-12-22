//! The HTTP server: turns requests into pages of a `Site` or static files.

use std::fmt::Write as _;
use std::future::IntoFuture;
use std::io::{self, ErrorKind, Write as _};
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
    ALLOW, CONTENT_LENGTH, CONTENT_TYPE, HOST, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED,
    RETRY_AFTER, X_CONTENT_TYPE_OPTIONS,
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

use crate::site::{PageRequest, PageResponse, Site};
use crate::static_files::{StaticFile, Target};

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

const PLAIN: &str = "text/plain; charset=utf-8";

/// Answers requests with whatever site is in `site` at that time.
pub fn router(site: Arc<ArcSwap<Site>>) -> Router {
    let cpus = std::thread::available_parallelism().map_or(2, usize::from);
    with_server(Server {
        site,
        renders: Renders::new(cpus.max(2), QUEUE, PATIENCE),
        page: |site, request| site.handle(request),
    })
}

fn with_server(server: Server) -> Router {
    Router::new().fallback(answer).with_state(server)
}

/// Serves the site in the folder `root` until the process is told to stop.
pub fn run(root: &Path, listen: SocketAddr) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new().context("cannot start the server")?;
    let result = runtime.block_on(serve(root, listen));
    // A page can't be cancelled, so don't wait for those still being made.
    runtime.shutdown_background();
    result
}

async fn serve(root: &Path, listen: SocketAddr) -> Result<()> {
    let site =
        Site::load(root).with_context(|| format!("can't load the site in {}", root.display()))?;
    for warning in &site.warnings {
        log("warning", warning);
    }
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
    let router = router(Arc::new(ArcSwap::from_pointee(site)));
    let server = axum::serve(listener, router).with_graceful_shutdown(async {
        let _ = told.await;
    });
    let server = tokio::spawn(server.into_future());
    stop.await;
    drop(stopping);
    if timeout(GRACE, server).await.is_err() {
        log("stopping", "some requests took too long and were cut off");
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

#[cfg(not(unix))]
fn stop_signal() -> io::Result<impl Future<Output = ()>> {
    Ok(async {
        let _ = tokio::signal::ctrl_c().await;
    })
}

#[derive(Clone)]
struct Server {
    site: Arc<ArcSwap<Site>>,
    renders: Renders,
    /// `Site::handle`. Tests use a slow one.
    page: fn(&Site, &PageRequest) -> PageResponse,
}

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
    let mut response = if is_head || parts.method == Method::GET {
        server.respond(&parts.uri, &parts.headers).await
    } else {
        let mut refused = plain(
            StatusCode::METHOD_NOT_ALLOWED,
            "Only GET and HEAD work here.",
        );
        let allowed = HeaderValue::from_static("GET, HEAD");
        refused.headers_mut().insert(ALLOW, allowed);
        refused
    };
    let nosniff = HeaderValue::from_static("nosniff");
    let headers = response.headers_mut();
    headers.insert(X_CONTENT_TYPE_OPTIONS, nosniff);
    if is_head {
        *response.body_mut() = Body::empty();
    }
    response
}

impl Server {
    async fn respond(&self, uri: &axum::http::Uri, headers: &HeaderMap) -> Response {
        let length = uri.path().len() + uri.query().map_or(0, str::len);
        if length > URL_LIMIT {
            return plain(StatusCode::URI_TOO_LONG, "This address is too long.");
        }
        let site = self.site.load_full();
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
        let url = uri.path().to_owned();
        match site.files.target(uri.path()) {
            Target::Page(path) => {
                request.path = path;
                self.page(site, url, request, self.page).await
            }
            Target::File(wanted) => {
                let files = site.clone();
                let path = url.clone();
                let open = move || {
                    let found = files.files.open(&wanted);
                    if let Err(e) = &found {
                        log(&path, &format!("cannot read this file: {e}"));
                    }
                    found
                };
                match tokio::task::spawn_blocking(open).await {
                    Ok(Ok(Some(file))) => send_file(file, headers),
                    Ok(Ok(None)) => self.not_found(site, url, request).await,
                    Ok(Err(e)) if e.kind() == ErrorKind::PermissionDenied => {
                        self.not_found(site, url, request).await
                    }
                    _ => server_error(),
                }
            }
            Target::Nothing => self.not_found(site, url, request).await,
        }
    }

    async fn not_found(&self, site: Arc<Site>, url: String, request: PageRequest) -> Response {
        let page = |site: &Site, request: &PageRequest| site.not_found(request.clone());
        self.page(site, url, request, page).await
    }

    /// `url` is what the visitor asked for, for the log.
    async fn page(
        &self,
        site: Arc<Site>,
        url: String,
        request: PageRequest,
        make: fn(&Site, &PageRequest) -> PageResponse,
    ) -> Response {
        let path = url.clone();
        let work = move || {
            let page = make(&site, &request);
            for warning in &page.warnings {
                log(&path, &format!("warning: {warning}"));
            }
            if let Some(error) = &page.error {
                log(&path, &format!("error {}: {error}", page.status));
            }
            page
        };
        match self.renders.run(work).await {
            Ok(page) => {
                let status = StatusCode::from_u16(page.status);
                let status = status.unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
                let mut response = whole(status, page.content_type, page.body);
                if status == StatusCode::SERVICE_UNAVAILABLE {
                    retry_later(&mut response);
                }
                response
            }
            Err(Failure::Busy) => {
                log(&url, "error 503: too many pages are being made");
                let text = "The server is too busy. Please try again soon.";
                let mut response = plain(StatusCode::SERVICE_UNAVAILABLE, text);
                retry_later(&mut response);
                response
            }
            Err(Failure::Panic) => {
                log(&url, "error 500: the page stopped with a panic");
                server_error()
            }
        }
    }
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

/// Writes one line to stderr.
fn log(about: &str, msg: &str) {
    let mut line = one_line(&format!("{about}: {msg}"));
    line.push('\n');
    // In one go, so that lines don't mix. There is no one to tell if it fails.
    let _ = io::stderr().write_all(line.as_bytes());
}

/// Escapes what could end the line, or change how a terminal shows it.
fn one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for c in text.chars() {
        // The others end lines or change the direction of the text.
        let is_odd = matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if c.is_control() || is_odd {
            let _ = write!(line, "{}", c.escape_default());
        } else {
            line.push(c);
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::{Receiver, Sender, channel};

    use axum::body::to_bytes;
    use tower::ServiceExt;

    use super::*;

    /// A server with one place to make pages and one to wait. `/panic`
    /// panics, and `/slow` waits for the test.
    fn server(root: &Path) -> Server {
        for (name, text) in [
            ("themes/default/index.twig", "{{ content }}"),
            ("themes/default/pico-theme.yml", "api_version: 3"),
            ("content/index.md", "Home"),
            ("assets/a.txt", "asset"),
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        Server {
            site: Arc::new(ArcSwap::from_pointee(Site::load(root).unwrap())),
            renders: Renders::new(1, 1, Duration::from_millis(50)),
            page: |site, request| match &*request.path {
                "/panic" => panic!("as the test wants"),
                _ => site.handle(request),
            },
        }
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
        let server = server(root.path());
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
        let server = server(root.path());
        // More often than there are places.
        for _ in 0..3 {
            let (response, text) = get(&server, "/panic").await;
            assert_eq!(response.status(), 500);
            assert!(!text.contains("test"), "{text}");
        }
        assert_eq!(get(&server, "/").await.0.status(), 200);
    }

    #[tokio::test]
    async fn a_new_site_is_used_at_once() {
        let root = tempfile::tempdir().unwrap();
        let server = server(root.path());
        fs::write(root.path().join("content/index.md"), "New").unwrap();
        assert_eq!(get(&server, "/").await.1, "<p>Home</p>");
        server
            .site
            .store(Arc::new(Site::load(root.path()).unwrap()));
        assert_eq!(get(&server, "/").await.1, "<p>New</p>");
    }

    #[test]
    fn a_log_line_is_one_line() {
        assert_eq!(
            one_line("/a\r\nb\u{1b}[31m\0\u{85}\u{2028}\u{202e} caf\u{e9} \\n"),
            "/a\\r\\nb\\u{1b}[31m\\u{0}\\u{85}\\u{2028}\\u{202e} caf\u{e9} \\n"
        );
    }
}
