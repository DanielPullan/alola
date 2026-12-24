//! Who may ask. Any website that is open in the same browser can send requests to this
//! computer, and so can a page whose name was made to lead here.

use std::fmt;
use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use axum::http::header::{AsHeaderName, HOST, ORIGIN};

use sha2::{Digest, Sha256};

use crate::trouble::Trouble;

/// The header with the secret.
pub const HEADER: &str = "x-alola-admin";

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

    /// One that is there already, if it looks like one.
    pub fn known(text: &str) -> Option<Secret> {
        let is_one = text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit());
        is_one.then(|| Secret(text.to_owned()))
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    /// Shows that this is the app with the secret, without saying it: the HMAC-SHA-256 of
    /// the app's address and a number that the page has just made up.
    pub fn proof(&self, host: &str, number: &str) -> String {
        let bytes = hmac(self.0.as_bytes(), format!("{host}\n{number}").as_bytes());
        bytes.iter().map(|b| format!("{b:02x}")).collect()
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

/// RFC 2104.
fn hmac(key: &[u8], text: &[u8]) -> [u8; 32] {
    let mut block = [0; 64];
    match key.len() > block.len() {
        true => block[..32].copy_from_slice(&Sha256::digest(key)),
        false => block[..key.len()].copy_from_slice(key),
    }
    let inner = Sha256::new()
        .chain_update(block.map(|b| b ^ 0x36))
        .chain_update(text);
    let outer = Sha256::new()
        .chain_update(block.map(|b| b ^ 0x5c))
        .chain_update(inner.finalize());
    outer.finalize().into()
}

/// How long the address that the browser gets as it opens can be used.
const CODE_LASTS: Duration = Duration::from_secs(60);

/// Lets the page in once. The address that a program opens a browser with can be seen by
/// others on this computer, so the secret mustn't be in it.
#[derive(Debug)]
pub struct Code {
    code: Secret,
    made: Instant,
}

impl Code {
    pub fn new() -> Result<Code, Trouble> {
        Ok(Code {
            code: Secret::new()?,
            made: Instant::now(),
        })
    }

    pub fn text(&self) -> &str {
        self.code.text()
    }

    pub fn is(&self, given: &str) -> bool {
        self.is_at(given, Instant::now())
    }

    fn is_at(&self, given: &str, now: Instant) -> bool {
        self.code.is(given) && now.saturating_duration_since(self.made) < CODE_LASTS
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

    #[test]
    fn a_proof_is_that_of_the_rfc_and_holds_for_one_address() {
        let hex = |bytes: [u8; 32]| bytes.map(|b| format!("{b:02x}")).concat();
        // RFC 4231, cases 2 and 6.
        assert_eq!(
            hex(hmac(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex(hmac(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
        let secret = Secret::new().unwrap();
        assert_ne!(secret.proof("a:1", "5"), secret.proof("a:2", "5"));
        assert!(!secret.proof("a:1", "5").contains(secret.text()));
    }

    #[test]
    fn a_code_is_over_after_a_minute() {
        let code = Code::new().unwrap();
        assert!(code.is(code.text()) && !code.is("x"));
        let later = |seconds| code.made + Duration::from_secs(seconds);
        assert!(code.is_at(code.text(), later(59)) && !code.is_at(code.text(), later(60)));
    }
}
