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
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{
    ALLOW, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY,
    X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::guard::{Secret, is_host};
use crate::pages::{Content, address_in};
use crate::settings;
use crate::sites::Open;
use crate::trouble::{Trouble, odd_request};

#[derive(Debug)]
pub struct Previews {
    /// Such as `127.0.0.1:1234`.
    pub host: String,
    /// The app's own address, which alone may show a preview in itself.
    app: String,
    pub secret: Secret,
    /// The last one of each site.
    sites: RwLock<HashMap<String, Router>>,
}

impl Previews {
    pub fn new(host: String, app: String, secret: Secret) -> Previews {
        Previews {
            host,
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
        let plan = settings::plan(open, &content, &wanted["settings"], &wanted["files"])?;
        let mut instead = plan.instead();
        if let Some(theme) = wanted["theme"].as_str() {
            let themes = alola::themes::folders(&open.root.join("themes"));
            if !themes.iter().any(|own| own == theme) {
                let error = format!("The site doesn't have the theme {theme} yet.");
                let hint = "Use it once to get it. You can go back afterwards.";
                return Err(Trouble::new(422, error, hint));
            }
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
            Some(router) => router
                .oneshot(request)
                .await
                .unwrap_or_else(|never| match never {}),
            None => plain(StatusCode::FORBIDDEN, "This isn't for you.\n"),
        }
    };
    let headers = response.headers_mut();
    if let Ok(only_app) = HeaderValue::from_str(&format!("frame-ancestors {}", previews.app)) {
        headers.insert(CONTENT_SECURITY_POLICY, only_app);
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
    response
}
