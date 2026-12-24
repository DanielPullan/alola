//! What browsers are told to refuse, so that others can do less harm with a site.
//!
//! Every site that `alola serve` shows has the first level, which stops nothing that a theme
//! does. The second, strict one is only for sites whose settings ask for it: scripts,
//! styles, fonts and frames come from the site itself, or from a place that is named.

use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value};

/// Alola's own setting. It isn't in `config` for themes, as Pico has none like it.
pub const SETTING: &str = "alola_security";

const STRICT: &str = "strict";

/// What can be allowed from elsewhere, as the setting calls it.
pub const KINDS: [&str; 4] = ["scripts", "styles", "fonts", "frames"];

/// What a page on another website gets to know when somebody follows a link there: the name of
/// the site, and not the page. Browsers do the same by themselves by now.
pub const REFERRER_POLICY: &str = "strict-origin-when-cross-origin";

/// The setting `alola_security`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Security {
    pub strict: bool,
    /// The places that are allowed for each of `KINDS`, such as `www.example.com`.
    pub allowed: [Vec<String>; KINDS.len()],
}

/// Where a rule is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Header,
    /// The same for an SVG. Its styles stand in the file itself.
    HeaderOfSvg,
    /// In the page. Browsers don't take the rule about frames from there.
    Page,
}

impl Security {
    pub(crate) fn read(value: &Value) -> Result<Security> {
        let mut security = Security::default();
        let wrong = |why: String| anyhow!("setting \"{SETTING}\": {why}");
        let map = match value {
            Value::Null => return Ok(security),
            Value::Object(map) => map,
            _ => {
                return Err(wrong(format!(
                    "it holds other settings (hint: write `{SETTING}:` and below it, moved in, `{STRICT}: true`)"
                )));
            }
        };
        for (name, value) in map {
            if name == STRICT {
                // Such as `no`, which is text here, and would count as yes.
                security.strict = match value {
                    Value::Null => false,
                    Value::Bool(strict) => *strict,
                    _ => return Err(wrong(format!("{STRICT} is true or false"))),
                };
                continue;
            }
            let Some(kind) = KINDS.iter().position(|kind| kind == name) else {
                let known = KINDS.join(", ");
                return Err(wrong(format!(
                    "there is no \"{name}\" in it (hint: it has {STRICT}, {known})"
                )));
            };
            let names = match value {
                Value::Null => Vec::new(),
                Value::Array(names) => names.iter().collect(),
                one => vec![one],
            };
            for given in names {
                let place = given.as_str().and_then(place);
                let place = place.ok_or_else(|| {
                    wrong(format!(
                        "{name}: {given} is not the name of a website (hint: write it like www.example.com, \
                         without what comes after the name)"
                    ))
                })?;
                if !security.allowed[kind].contains(&place) {
                    security.allowed[kind].push(place);
                }
            }
        }
        Ok(security)
    }

    /// The setting as JSON, with every name in it.
    pub fn to_json(&self) -> Value {
        let mut map = Map::from_iter([(STRICT.to_owned(), self.strict.into())]);
        for (kind, names) in KINDS.iter().zip(&self.allowed) {
            map.insert((*kind).to_owned(), names.clone().into());
        }
        map.into()
    }

    /// Whether the site may take things of this kind from `host`, such as
    /// `www.example.com:8080`.
    pub(crate) fn allows(&self, kind: &str, host: &str) -> bool {
        let Some(kind) = KINDS.iter().position(|known| *known == kind) else {
            return false;
        };
        let host = host.to_ascii_lowercase();
        let host = [":443", ":80"]
            .iter()
            .find_map(|port| host.strip_suffix(port))
            .unwrap_or(&host);
        self.allowed[kind]
            .iter()
            .any(|allowed| match allowed.strip_prefix('*') {
                Some(end) => host.strip_suffix(end).is_some_and(|name| !name.is_empty()),
                None => host == allowed,
            })
    }

    /// The `Content-Security-Policy`. `own` are the addresses that the site says it has. They
    /// matter if it is looked at under another one, such as without its `www.`.
    pub(crate) fn policy(&self, own: &[&str], place: Place) -> String {
        let mut own_places = vec!["'self'".to_owned()];
        for origin in own.iter().filter_map(|address| origin(address)) {
            if !own_places.contains(&origin) {
                own_places.push(origin);
            }
        }
        let own = own_places.join(" ");
        let mut rules = Vec::new();
        if self.strict {
            for (kind, names) in KINDS.iter().zip(&self.allowed) {
                let (rule, more) = match *kind {
                    "scripts" => ("script-src", None),
                    "styles" if place == Place::HeaderOfSvg => {
                        ("style-src", Some("'unsafe-inline'"))
                    }
                    "styles" => ("style-src", None),
                    // A font that is written into a style sheet of the site.
                    "fonts" => ("font-src", Some("data:")),
                    _ => ("frame-src", None),
                };
                let all = [rule, &own].into_iter().chain(more);
                let all = all.chain(names.iter().map(String::as_str));
                rules.push(all.collect::<Vec<_>>().join(" "));
            }
            // Markdown puts `style="text-align: right"` into tables. It can load no style sheet.
            rules.push("style-src-attr 'unsafe-inline'".to_owned());
        }
        rules.push("object-src 'none'".to_owned());
        rules.push(format!("base-uri {own}"));
        if place != Place::Page {
            rules.push("frame-ancestors 'self'".to_owned());
        }
        rules.join("; ")
    }
}

/// The name of a website, as a rule can have it. People may give its address.
fn place(given: &str) -> Option<String> {
    let given = given.trim().to_ascii_lowercase();
    let name = ["https://", "http://"]
        .iter()
        .find_map(|scheme| given.strip_prefix(scheme))
        .unwrap_or(&given);
    let name = name.strip_suffix('/').unwrap_or(name);
    let (host, port) = match name.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (name, None),
    };
    // One for all names below it. `*` alone would be everybody.
    let names = host.strip_prefix("*.").unwrap_or(host);
    let is_name = names.contains('.') && names.split('.').all(is_label);
    let is_port = port.is_none_or(|port| port.parse::<u16>().is_ok_and(|port| port > 0));
    (is_name && is_port).then(|| name.to_owned())
}

fn is_label(label: &str) -> bool {
    let is_part = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    !label.is_empty() && label.bytes().all(is_part)
}

/// The scheme, name and port of an address, if a rule can have them.
fn origin(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let host = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    let (name, port) = host.split_once(':').unwrap_or((&host, "1"));
    let is_good = ["http", "https"].contains(&&*scheme)
        && name.split('.').all(is_label)
        && port.parse::<u16>().is_ok();
    is_good.then(|| format!("{scheme}://{host}"))
}

/// The host of an address that names one, with its port.
pub(crate) fn host_of(link: &str) -> Option<String> {
    let link = link.trim().replace('\\', "/");
    let rest = match link.split_once(':') {
        Some((scheme, rest)) if ["http", "https"].contains(&&*scheme.to_ascii_lowercase()) => rest,
        _ => &link,
    };
    let rest = rest.strip_prefix("//")?.trim_start_matches('/');
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    Some(host.to_ascii_lowercase())
}

/// Takes the setting out of all others.
pub(crate) fn take(raw: &mut Map<String, Value>) -> Result<Security> {
    let value = raw.shift_remove(SETTING).unwrap_or_default();
    if let Some(name) = raw.keys().find(|name| name.starts_with("alola_security.")) {
        bail!("setting \"{name}\": write it as `{SETTING}:` with the rest below it, moved in");
    }
    Security::read(&value)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_site_that_says_nothing_has_the_first_level() {
        let security = Security::read(&Value::Null).unwrap();
        assert_eq!(
            security.policy(&["https://example.com/notes/"], Place::Header),
            "object-src 'none'; base-uri 'self' https://example.com; frame-ancestors 'self'"
        );
        assert!(
            !security
                .policy(&[], Place::Page)
                .contains("frame-ancestors")
        );
        let named = json!({ "frames": "video.example" });
        let named = Security::read(&named).unwrap();
        assert_eq!(
            named.policy(&[], Place::Header),
            security.policy(&[], Place::Header)
        );
    }

    #[test]
    fn strict_has_the_places_that_are_named_and_no_others() {
        let setting = json!({
            "strict": true,
            "scripts": null,
            "styles": "https://Fonts.example/",
            "fonts": ["*.fonts.example", "a.example:8443", "a.example:8443"],
            "frames": ["www.video.example"],
        });
        let security = Security::read(&setting).unwrap();
        assert_eq!(
            security.policy(&[], Place::Header),
            "script-src 'self'; style-src 'self' fonts.example; \
             font-src 'self' data: *.fonts.example a.example:8443; frame-src 'self' www.video.example; \
             style-src-attr 'unsafe-inline'; object-src 'none'; base-uri 'self'; frame-ancestors 'self'"
        );
        let svg = security.policy(&[], Place::HeaderOfSvg);
        assert!(svg.contains("style-src 'self' 'unsafe-inline' fonts.example;"));
        assert!(svg.contains("script-src 'self';"));
        for (kind, host, is_allowed) in [
            ("styles", "fonts.example", true),
            ("styles", "FONTS.example:443", true),
            ("scripts", "fonts.example", false),
            ("fonts", "a.fonts.example", true),
            ("fonts", "fonts.example", false),
            ("fonts", "badfonts.example", false),
            ("fonts", "a.example", false),
            ("objects", "fonts.example", false),
        ] {
            assert_eq!(security.allows(kind, host), is_allowed, "{kind} {host}");
        }
        let again = Security::read(&security.to_json()).unwrap();
        assert_eq!(again, security);
    }

    /// A name goes into the rule as it is, so nothing in it may end one.
    #[test]
    fn what_is_no_name_is_refused() {
        for name in [
            "*",
            "*.",
            "",
            "example",
            "a.example/path",
            "a.example;",
            "a.example; script-src *",
            "a.example b.example",
            "a.example,b.example",
            "'unsafe-inline'",
            "data:",
            "https:",
            "a..example",
            "a.*.example",
            "a.example:0",
            "a.example:*",
            "é.example",
            "a.example\nx",
        ] {
            let setting = json!({ "frames": [name] });
            let e = Security::read(&setting).unwrap_err().to_string();
            assert!(e.contains("\"alola_security\": frames: "), "{name}: {e}");
        }
        for setting in [
            json!(true),
            json!({ "strict": "no" }),
            json!({ "script": "a.example" }),
            json!({ "frames": 1 }),
        ] {
            assert!(Security::read(&setting).is_err(), "{setting}");
        }
    }

    #[test]
    fn an_address_that_no_rule_can_have_is_left_out() {
        for address in [
            "https://[::1]:80/",
            "https://a b/",
            "/notes/",
            "https://a;b/",
            "ftp://a.example/",
            "https://é.example/",
        ] {
            assert_eq!(origin(address), None, "{address}");
        }
        for (address, wanted) in [
            ("HTTP://Example.com:81/x", "http://example.com:81"),
            ("http://localhost/", "http://localhost"),
            ("http://127.0.0.1:8080/a/", "http://127.0.0.1:8080"),
        ] {
            assert_eq!(origin(address).as_deref(), Some(wanted));
        }
    }
}
