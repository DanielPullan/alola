//! Values written as JSON and as a query string.

use minijinja::value::Value;
use minijinja::{Error, State};
use percent_encoding::{AsciiSet, utf8_percent_encode};

use super::value::{
    Builder, FLOAT_BYTES, Php, charge, check_length, entries, fail, is_array, note, note_text, php,
    text,
};
use super::{Args, Helper, filter};
use crate::content::URL_ENCODED;
use crate::theme::pico_api;

pub(super) const HELPERS: &[Helper] = &[
    filter("json_encode", &[], |state, args| {
        let mut out = Builder::default();
        write_json(state, args.get(0), &mut out)?;
        Ok(out.0.into())
    }),
    filter("url_encode", &[], url_encode),
];

fn refuse_pages(value: &Value) -> Result<(), Error> {
    if pico_api::is_opaque(value) {
        return Err(fail(
            "a page can't be written out whole, as it leads to other pages; pick the values you \
             need",
        ));
    }
    Ok(())
}

/// PHP's `json_encode` with no options.
fn write_json(state: &State, value: &Value, out: &mut Builder) -> Result<(), Error> {
    note_text(value);
    charge(state, 1)?;
    match php(value) {
        Php::Null => out.push("null"),
        Php::Bool(b) => out.push(if b { "true" } else { "false" }),
        Php::Int(n) => out.push(&n.to_string()),
        Php::Float(n) => {
            note(FLOAT_BYTES);
            out.push(&json_float(n)?)
        }
        Php::Text(s) | Php::Safe(s) => write_json_text(s, out),
        Php::Date(_) => Err(fail(
            "what `date()` gives can't be written as JSON; write it with the `date` filter first",
        )),
        Php::Other => Err(fail("a macro can't be written as JSON")),
        Php::Array => {
            refuse_pages(value)?;
            let items = entries(value);
            let is_list = items
                .iter()
                .enumerate()
                .all(|(at, (key, _))| *key == Value::from(at));
            out.push(if is_list { "[" } else { "{" })?;
            for (at, (key, item)) in items.iter().enumerate() {
                if at > 0 {
                    out.push(",")?;
                }
                if !is_list {
                    write_json_text(&text(key)?, out)?;
                    out.push(":")?;
                }
                write_json(state, item, out)?;
            }
            out.push(if is_list { "]" } else { "}" })
        }
    }
}

/// The shortest text for the number, with an exponent where PHP has one.
fn json_float(number: f64) -> Result<String, Error> {
    if !number.is_finite() {
        return Err(fail("an endless number can't be written as JSON"));
    }
    let short = format!("{number:e}");
    let (digits, exponent) = short.split_once('e').unwrap_or((&short, "0"));
    let exponent: i32 = exponent.parse().unwrap_or_default();
    if number == 0.0 || (-4..17).contains(&exponent) {
        return Ok(format!("{number}"));
    }
    let point = if digits.contains('.') { "" } else { ".0" };
    Ok(format!("{digits}{point}e{exponent:+}"))
}

fn write_json_text(text: &str, out: &mut Builder) -> Result<(), Error> {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for c in text.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '/' => quoted.push_str("\\/"),
            '\u{8}' => quoted.push_str("\\b"),
            '\u{c}' => quoted.push_str("\\f"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            ' '..='\u{7f}' => quoted.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    quoted.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    quoted.push('"');
    // Writing a letter as `\u00e9` takes longer than reading it.
    note(4 * quoted.len().saturating_sub(text.len()));
    out.push(&quoted)
}

fn url_encode(state: &State, args: &Args) -> Result<Value, Error> {
    let value = args.get(0);
    if is_array(value) {
        return Ok(query_string(state, value, |s| raw_encoded(s).to_string())?.into());
    }
    let mut out = Builder::default();
    for part in raw_encoded(&text(value)?) {
        out.push(part)?;
    }
    Ok(out.0.into())
}

/// PHP's `rawurlencode`.
fn raw_encoded(text: &str) -> percent_encoding::PercentEncode<'_> {
    utf8_percent_encode(text, URL_ENCODED)
}

/// PHP's `urlencode`.
fn form_encoded(text: &str) -> String {
    const SET: &AsciiSet = &URL_ENCODED.remove(b' ').add(b'~');
    utf8_percent_encode(text, SET).to_string().replace(' ', "+")
}

/// PHP's `http_build_query` with its usual encoding.
pub(crate) fn form_query(state: &State, value: &Value) -> Result<String, Error> {
    query_string(state, value, form_encoded)
}

fn query_string(state: &State, value: &Value, encode: fn(&str) -> String) -> Result<String, Error> {
    fn write(
        state: &State,
        value: &Value,
        prefix: &str,
        encode: fn(&str) -> String,
        out: &mut Builder,
    ) -> Result<(), Error> {
        refuse_pages(value)?;
        for (key, item) in entries(value) {
            charge(state, 1 + prefix.len() / 64)?;
            let key = encode(&text(&key)?);
            check_length(prefix.len() + key.len())?;
            let name = if prefix.is_empty() {
                key
            } else {
                format!("{prefix}%5B{key}%5D")
            };
            let item_text = match php(&item) {
                Php::Null => continue,
                Php::Array => {
                    write(state, &item, &name, encode, out)?;
                    continue;
                }
                // PHP leaves out the fields of such an object.
                Php::Safe(_) => {
                    return Err(fail(
                        "captured text can't be in a query; write `(a ~ '')` to make it plain text",
                    ));
                }
                Php::Bool(b) => if b { "1" } else { "0" }.into(),
                _ => text(&item)?,
            };
            if !out.0.is_empty() {
                out.push("&")?;
            }
            out.push(&name)?;
            out.push("=")?;
            out.push(&encode(&item_text))?;
        }
        Ok(())
    }
    let mut out = Builder::default();
    write(state, value, "", encode, &mut out)?;
    Ok(out.0)
}
