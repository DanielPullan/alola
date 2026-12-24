//! The second server, which shows the site as it would be, with what isn't saved. It has
//! an address and a secret of its own, as themes have scripts of other people. It writes
//! nothing.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use alola::server::quiet_router;
use alola::shown_path;
use alola::site::{PageRequest, Site};
use arc_swap::ArcSwap;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::header::{
    ACCEPT_ENCODING, ALLOW, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_LENGTH,
    CONTENT_SECURITY_POLICY, CONTENT_TYPE, IF_MODIFIED_SINCE, IF_NONE_MATCH, REFERRER_POLICY,
    X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

use crate::guard::{Secret, is_host};
use crate::pages::{Content, address_in};
use crate::settings;
use crate::sites::Open;
use crate::themes::place_for_a_look;
use crate::trouble::{Trouble, odd_request};

#[derive(Debug)]
pub struct Previews {
    /// Such as `127.0.0.1:1234`.
    pub host: String,
    /// The app's own address, which alone may show a preview in itself.
    app: String,
    script: Script,
    pub secret: Secret,
    /// The last one of each site.
    sites: RwLock<HashMap<String, Router>>,
}

impl Previews {
    pub fn new(host: String, app: String, secret: Secret) -> Previews {
        Previews {
            host,
            script: Script::new(&app),
            app,
            secret,
            sites: RwLock::default(),
        }
    }

    pub fn origin(&self) -> String {
        format!("http://{}", self.host)
    }

    /// Reads the site with the unsaved text and shows it from now on.
    pub fn put(&self, open: &Open, wanted: &Value) -> Result<Value, Trouble> {
        let content = Content::of(open)?;
        let file = wanted["file"]
            .as_str()
            .ok_or_else(|| odd_request("it has no file"))?;
        content.check_name(file)?;
        let plan = settings::plan(open, &content, &wanted["settings"])?;
        let mut instead = plan.instead();
        if let Some(theme) = wanted["theme"].as_str() {
            instead.themes = place_for_a_look(open, theme)?;
            instead.settings.insert("theme".into(), theme.into());
        }
        if let Some(text) = wanted["text"].as_str() {
            instead.texts.insert(file.to_owned(), text.to_owned());
        }
        instead.shown.push(file.to_owned());
        let base = format!("{}/{}/{}/", self.origin(), self.secret.text(), open.id);
        instead.address = Some(base.clone());
        let site = Site::load_with(&open.root, &instead)?;

        let own = match content.is_part(file) {
            true => None,
            false => address_in(&site, file),
        };
        // The page for what isn't there has no address of its own.
        let ending = format!("404{}", site.cfg.content_ext);
        let folder = &file[..file.rfind('/').map_or(0, |at| at + 1)];
        let url = match own {
            _ if file[folder.len()..].trim_start_matches('_') == ending => {
                format!("{base}{folder}not-there")
            }
            Some(url) => url,
            None => base.clone(),
        };
        let path = format!("/{}", url.strip_prefix(&base).unwrap_or(""));
        let page = site.handle(&PageRequest {
            path: path.clone(),
            host: self.host.clone(),
            ..PageRequest::default()
        });
        let root = format!("{}/", shown_path(&open.root));
        let plain = |text: &str| text.replace(&root, "");
        let place = format!("content/{file}");
        let of_site = site.warnings.iter().map(|text| plain(text));
        let mut warnings: Vec<String> = of_site.filter(|text| text.contains(&place)).collect();
        warnings.extend(page.warnings.iter().map(|text| plain(text)));
        warnings.dedup();
        let problem = page.error.as_deref().map(plain);

        let router = quiet_router(Arc::new(ArcSwap::from_pointee(site)));
        let mut sites = self.sites.write().unwrap_or_else(PoisonError::into_inner);
        sites.insert(open.id.clone(), router);
        Ok(json!({
            "url": url,
            "address": path,
            "warnings": warnings,
            "problem": problem,
        }))
    }

    /// The site that an address is for, if it has the secret.
    fn site(&self, path: &str) -> Option<Router> {
        let mut names = path.strip_prefix('/')?.splitn(3, '/');
        let (secret, id) = (names.next()?, names.next()?);
        names.next()?;
        if !self.secret.is(secret) {
            return None;
        }
        let sites = self.sites.read().unwrap_or_else(PoisonError::into_inner);
        sites.get(id).cloned()
    }

    pub fn router(self: Arc<Previews>) -> Router {
        Router::new().fallback(answer).with_state(self)
    }
}

fn plain(status: StatusCode, text: &'static str) -> Response {
    let mut response = Response::new(Body::from(text));
    *response.status_mut() = status;
    let plain = HeaderValue::from_static("text/plain; charset=utf-8");
    response.headers_mut().insert(CONTENT_TYPE, plain);
    response
}

/// The largest page that gets the script.
const LARGEST: usize = 50 * 1024 * 1024;

/// Tells the app where the page stands, and goes where the app says, so that a new preview
/// begins where the last one was. It holds nothing private: the address of the app is in
/// the headers of each preview anyway. `APP` stands for that.
const SCRIPT: &str = r#"<script>(() => {
  const app = "APP", up = window.parent;
  if (up === window) return;
  const tell = what => up.postMessage(what, app);
  addEventListener("scroll", () => tell({ alola: "at", y: scrollY }), { passive: true });
  addEventListener("keydown", e => { if (e.key === "Escape") tell({ alola: "escape" }); });
  addEventListener("message", e => {
    if (e.source !== up || e.origin !== app || e.data?.alola !== "go") return;
    if (Number.isFinite(e.data.y)) scrollTo({ top: e.data.y, behavior: "instant" });
  });
})();</script>"#;

/// The script for the app at this address, and the name that a strict policy knows it by.
#[derive(Debug)]
struct Script {
    text: String,
    hash: String,
}

impl Script {
    fn new(app: &str) -> Script {
        let text = SCRIPT.replace("APP", app);
        let inner = text.trim_start_matches("<script>");
        let inner = inner.trim_end_matches("</script>");
        let hash = format!("'sha256-{}'", base64(&Sha256::digest(inner)));
        Script { text, hash }
    }
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let byte = |at: usize| u32::from(three.get(at).copied().unwrap_or(0));
        let all = byte(0) << 16 | byte(1) << 8 | byte(2);
        for at in 0..4 {
            match at <= three.len() {
                true => out.push(char::from(LETTERS[(all >> (18 - 6 * at) & 63) as usize])),
                false => out.push('='),
            }
        }
    }
    out
}

/// The rules of the site as they are, but for two: the app may show the page in itself, and
/// its script may run where the site names those that may.
fn policy_here(own: &str, app: &str, script: &Script) -> String {
    let rules = own.split(';').map(str::trim);
    let rules = rules.filter(|rule| !rule.is_empty() && !rule.starts_with("frame-ancestors"));
    let mut rules: Vec<String> = rules
        .map(|rule| match rule.starts_with("script-src ") {
            true => format!("{rule} {}", script.hash),
            false => rule.to_owned(),
        })
        .collect();
    rules.push(format!("frame-ancestors {app}"));
    rules.join("; ")
}

/// A request whose answer is the whole page, neither packed nor in parts.
fn as_it_is(mut request: Request) -> Request {
    let headers = request.headers_mut();
    for name in [ACCEPT_ENCODING, IF_NONE_MATCH, IF_MODIFIED_SINCE] {
        headers.remove(name);
    }
    request
}

/// Puts the script at the end of a page. Nothing of it is ever in the site.
async fn with_script(response: Response, script: &Script) -> Response {
    let kind = response.headers().get(CONTENT_TYPE);
    let is_page = kind.is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"));
    if !is_page || response.headers().contains_key(CONTENT_ENCODING) {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = to_bytes(body, LARGEST).await else {
        return plain(
            StatusCode::INTERNAL_SERVER_ERROR,
            "This page is too large.\n",
        );
    };
    if bytes.is_empty() {
        // Such as for HEAD.
        return Response::from_parts(parts, Body::empty());
    }
    parts.headers.remove(CONTENT_LENGTH);
    let mut bytes = bytes.to_vec();
    bytes.extend_from_slice(script.text.as_bytes());
    Response::from_parts(parts, Body::from(bytes))
}

async fn answer(State(previews): State<Arc<Previews>>, request: Request) -> Response {
    let headers = request.headers();
    // A worker of a theme could stay in the browser after the app has ended.
    let is_worker = headers.contains_key("service-worker");
    let mut response = if !is_host(headers, &previews.host) || is_worker {
        plain(StatusCode::FORBIDDEN, "This isn't for you.\n")
    } else if ![Method::GET, Method::HEAD].contains(request.method()) {
        let mut refused = plain(
            StatusCode::METHOD_NOT_ALLOWED,
            "The preview can't send anything.\n",
        );
        let allowed = HeaderValue::from_static("GET, HEAD");
        refused.headers_mut().insert(ALLOW, allowed);
        refused
    } else {
        match previews.site(request.uri().path()) {
            Some(router) => {
                let request = as_it_is(request);
                let page = router.oneshot(request).await;
                with_script(
                    page.unwrap_or_else(|never| match never {}),
                    &previews.script,
                )
                .await
            }
            None => plain(StatusCode::FORBIDDEN, "This isn't for you.\n"),
        }
    };
    let headers = response.headers_mut();
    let own = headers.get(CONTENT_SECURITY_POLICY);
    let own = own.and_then(|own| own.to_str().ok()).unwrap_or("");
    if let Ok(policy) = HeaderValue::from_str(&policy_here(own, &previews.app, &previews.script)) {
        headers.insert(CONTENT_SECURITY_POLICY, policy);
    }
    for (name, value) in [
        (CACHE_CONTROL, "no-store"),
        (REFERRER_POLICY, "same-origin"),
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    let own = HeaderValue::from_static("same-origin");
    headers.insert("cross-origin-resource-policy", own);
    // A process of its own, so that a theme that never stops can't stop the app.
    headers.insert("origin-agent-cluster", HeaderValue::from_static("?1"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_as_in_its_standard() {
        for (bytes, wanted) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), wanted);
        }
        assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn a_policy_changes_only_for_the_app() {
        let script = Script::new("http://127.0.0.1:1");
        let hash = &script.hash;
        for (own, wanted) in [
            ("", "frame-ancestors http://127.0.0.1:1".to_owned()),
            (
                "object-src 'none'; frame-ancestors 'self'",
                "object-src 'none'; frame-ancestors http://127.0.0.1:1".to_owned(),
            ),
            (
                "script-src 'self' a.example; style-src 'self'; frame-ancestors 'self'",
                format!(
                    "script-src 'self' a.example {hash}; style-src 'self'; frame-ancestors http://127.0.0.1:1"
                ),
            ),
        ] {
            assert_eq!(policy_here(own, "http://127.0.0.1:1", &script), wanted);
        }
    }
}
