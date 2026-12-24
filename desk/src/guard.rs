//! Who may ask. Any website that is open in the same browser can send requests to this
//! computer, and so can a page whose name was made to lead here.

use std::fmt;

use axum::http::HeaderMap;
use axum::http::header::{AsHeaderName, HOST, ORIGIN};

use crate::trouble::Trouble;

/// The header with the secret.
pub const HEADER: &str = "x-alola-desk";

/// 32 random bytes, in hex. Nobody can guess them.
#[derive(Clone)]
pub struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Secret")
    }
}

impl Secret {
    pub fn new() -> Result<Secret, Trouble> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|e| {
            let error = format!("The system gives no random numbers: {e}");
            Trouble::new(500, error, "Start the computer again.")
        })?;
        Ok(Secret(bytes.iter().map(|b| format!("{b:02x}")).collect()))
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    /// Takes as long for a wrong one, whichever letter is wrong.
    pub fn is(&self, given: &str) -> bool {
        let (own, given) = (self.0.as_bytes(), given.as_bytes());
        if own.len() != given.len() {
            return false;
        }
        let differences = own.iter().zip(given).fold(0, |all, (a, b)| all | (a ^ b));
        std::hint::black_box(differences) == 0
    }
}

/// The value of a header that is there once.
pub fn only(headers: &HeaderMap, name: impl AsHeaderName) -> Option<&str> {
    let mut all = headers.get_all(name).iter();
    let value = all.next()?.to_str().ok()?;
    all.next().is_none().then_some(value)
}

/// Whether the browser asks for this computer by its number. A website can make its own
/// name lead here, but then the browser says that name.
pub fn is_host(headers: &HeaderMap, host: &str) -> bool {
    only(headers, HOST) == Some(host)
}

#[derive(Debug, Clone)]
pub struct Guard {
    /// Such as `127.0.0.1:1234`.
    pub host: String,
    pub secret: Secret,
}

impl Guard {
    /// To be asked before anything else of a request is looked at.
    pub fn check(&self, headers: &HeaderMap, path: &str) -> Result<(), Trouble> {
        let refused = || {
            let error = "This request doesn't come from the app.";
            let hint = "Open the address that the program shows when it starts.";
            Err(Trouble::new(403, error, hint))
        };
        if !is_host(headers, &self.host) {
            return refused();
        }
        let origin = format!("http://{}", self.host);
        if headers.contains_key(ORIGIN) && only(headers, ORIGIN) != Some(&origin) {
            return refused();
        }
        let is_open = !is_call(path);
        match is_open || only(headers, HEADER).is_some_and(|given| self.secret.is(given)) {
            true => Ok(()),
            false => refused(),
        }
    }
}

/// Whether this is one of the calls, which need the secret, and no file of the page.
pub fn is_call(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_long_and_never_twice_the_same() {
        let (one, two) = (Secret::new().unwrap(), Secret::new().unwrap());
        assert_eq!(one.text().len(), 64);
        assert!(one.is(one.text()) && !one.is(two.text()));
        assert!(!one.is("") && !one.is(&one.text()[1..]) && !one.is(&format!("{}0", one.text())));
        assert!(!format!("{one:?}").contains(one.text()));
    }
}
