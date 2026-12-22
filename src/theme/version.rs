//! Which version of Pico's themes a theme is made for, and what follows from
//! it. For old themes this does what Pico's plugin PicoDeprecated does.

use serde_json::Value as Json;

use crate::php;

/// The version of Pico's themes that Pico 2.1 has.
const CURRENT: i64 = 3;

/// The `api_version` of a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeVersion(i64);

impl ThemeVersion {
    /// Reads what `pico-theme.yml` gives as `api_version`. As in Pico, it is 0
    /// if there is none, or if it isn't a whole number.
    pub fn read(own: Option<&Json>) -> ThemeVersion {
        ThemeVersion(own.and_then(number).unwrap_or(0))
    }

    /// Whether the theme is made for a version before Pico 2.1. Its templates
    /// don't escape, and they get a few variables more.
    pub fn is_old(self) -> bool {
        self.0 < CURRENT
    }

    /// Whether the theme is made for a version before Pico 2.0. Then the names
    /// in front matter are there in lower case as well, and templates can be
    /// `.html` files.
    pub fn is_before_pico_2(self) -> bool {
        self.0 < 2
    }
}

/// Whether there is a version which can't be read.
pub(crate) fn is_unreadable(own: Option<&Json>) -> bool {
    own.is_some_and(|own| !own.is_null() && number(own).is_none())
}

fn number(own: &Json) -> Option<i64> {
    let text = php::to_text(own)?;
    let is_whole = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    // One too large to read is large enough.
    is_whole.then(|| text.parse().unwrap_or(i64::MAX))
}
