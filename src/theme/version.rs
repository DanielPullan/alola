//! Which version of Pico's themes a theme is made for, and what follows from
//! it. For old themes this does what Pico's plugin PicoDeprecated does.

use std::fmt;

use serde_json::Value as Json;

use crate::php;

/// The `api_version` of a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeVersion(i64);

impl ThemeVersion {
    /// The version of Pico's themes that Pico 2.1 has.
    pub(crate) const CURRENT: ThemeVersion = ThemeVersion(3);

    /// Reads what `pico-theme.yml` gives as `api_version`. As in Pico, it is 0
    /// if there is none, or if it isn't a whole number. Pico stops at a version
    /// that PicoDeprecated has no part for. Here -1 counts as 0, and one above
    /// 3 as a new one.
    pub fn read(own: Option<&Json>) -> ThemeVersion {
        ThemeVersion(own.and_then(number).unwrap_or(0))
    }

    /// Whether the theme is made for a version before Pico 2.1. Its templates
    /// don't escape, and they get a few variables more.
    pub fn is_old(self) -> bool {
        self.0 < Self::CURRENT.0
    }

    /// Whether the theme is made for a version before Pico 2.0. Then the names
    /// in front matter are there in lower case as well, and templates can be
    /// `.html` files.
    pub fn is_before_pico_2(self) -> bool {
        self.0 < 2
    }
}

impl fmt::Display for ThemeVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Whether there is a version which can't be read.
pub(crate) fn is_unreadable(own: Option<&Json>) -> bool {
    own.is_some_and(|own| !own.is_null() && number(own).is_none())
}

fn number(own: &Json) -> Option<i64> {
    let text = php::to_text(own)?;
    let is_whole = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    // One too large to read is above 3 as well, whatever its value.
    is_whole.then(|| text.parse().unwrap_or(i64::MAX))
}
