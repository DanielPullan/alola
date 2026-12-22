//! What Twig and PHP bring along: the filters, functions and tests which
//! translated templates use. Pico's own are in `pico_api`.
//!
//! Text which `set` captured, what a macro gave, and `content` are objects to
//! PHP (`Markup`). They are called safe text here.

mod arrays;
mod arrows;
mod compare;
mod dates;
mod json;
mod numbers;
mod text;
pub(crate) mod value;

pub(super) use dates::is_member as is_date_member;

use minijinja::value::{Kwargs, Rest, Value, ValueOrKwargs};
use minijinja::{Environment, Error, ErrorKind, State};

use super::translate::{MACRO, NameKind};
use value::{Php, charge, check_depth, check_length, entries, fail, is_array, php};

pub(crate) use json::form_query;
pub(crate) use text::strip_tags;

pub(crate) type Run = fn(&State, &Args) -> Result<Value, Error>;

/// Something a template can call.
pub(crate) struct Helper {
    pub(crate) kind: NameKind,
    pub(crate) name: &'static str,
    /// The names of its arguments, without the value a filter or test is for.
    /// A function with none takes any number.
    params: &'static [&'static str],
    run: Run,
}

const fn helper(
    kind: NameKind,
    name: &'static str,
    params: &'static [&'static str],
    run: Run,
) -> Helper {
    Helper {
        kind,
        name,
        params,
        run,
    }
}

pub(crate) const fn filter(
    name: &'static str,
    params: &'static [&'static str],
    run: Run,
) -> Helper {
    helper(NameKind::Filter, name, params, run)
}

pub(crate) const fn function(
    name: &'static str,
    params: &'static [&'static str],
    run: Run,
) -> Helper {
    helper(NameKind::Function, name, params, run)
}

const fn test(name: &'static str, params: &'static [&'static str], run: Run) -> Helper {
    helper(NameKind::Test, name, params, run)
}

/// The arguments of a call. For filters and tests, the first is the value.
pub(crate) struct Args {
    /// Missing variables are null, as in PHP.
    values: Vec<Value>,
    /// Which of `values` were not given at all.
    absent: Vec<bool>,
    null: Value,
}

impl Args {
    /// An argument, or null.
    pub(crate) fn get(&self, at: usize) -> &Value {
        self.values.get(at).unwrap_or(&self.null)
    }

    /// An argument, if it was given. It can be null.
    pub(crate) fn given(&self, at: usize) -> Option<&Value> {
        self.values.get(at).filter(|_| !self.absent[at])
    }

    /// An argument, if it was given and isn't null.
    pub(crate) fn not_null(&self, at: usize) -> Option<&Value> {
        self.given(at)
            .filter(|value| !matches!(php(value), Php::Null))
    }

    fn all(&self) -> &[Value] {
        &self.values
    }

    /// The keys and values of an argument which has to be an array.
    fn array(&self, at: usize, filter: &str) -> Result<Vec<(Value, Value)>, Error> {
        if !is_array(self.get(at)) {
            return Err(fail(format!(
                "the `{filter}` filter only works with lists and maps"
            )));
        }
        Ok(entries(self.get(at)))
    }

    /// Puts named arguments in their places. `first` is how many come before
    /// `params`.
    pub(crate) fn new(
        params: &[&str],
        first: usize,
        mut values: Vec<Value>,
    ) -> Result<Args, Error> {
        let too_many = |msg| Error::new(ErrorKind::TooManyArguments, msg);
        let named = values
            .pop_if(|last| !last.is_undefined() && Kwargs::try_from(last.clone()).is_ok())
            .map(Kwargs::try_from)
            .transpose()?;
        if !params.is_empty() && values.len() > first + params.len()
            || (params.is_empty() && first > 0 && values.len() > first)
        {
            return Err(too_many("too many arguments".to_string()));
        }
        let mut values: Vec<Option<Value>> = values.into_iter().map(Some).collect();
        if let Some(named) = named {
            for name in named.args() {
                let at = params
                    .iter()
                    .position(|param| *param == name)
                    .ok_or_else(|| too_many(format!("no argument is called \"{name}\"")))?;
                let at = first + at;
                if values.len() <= at {
                    values.resize(at + 1, None);
                }
                if values[at].is_some() {
                    return Err(too_many(format!("the argument \"{name}\" is there twice")));
                }
                values[at] = Some(named.peek(name)?);
            }
        }
        Ok(Args {
            absent: values.iter().map(Option::is_none).collect(),
            values: values
                .into_iter()
                .map(|value| value::null_if_missing(value.unwrap_or_default()))
                .collect(),
            null: Value::from(()),
        })
    }
}

impl Helper {
    fn call(&self, state: &State, args: Vec<Value>) -> Result<Value, Error> {
        let first = usize::from(self.kind != NameKind::Function);
        // Lists and maps count once something goes through them. See `note`.
        let length = |arg: &Value| arg.as_str().map_or(0, str::len) / 64;
        charge(state, args.iter().map(length).sum())?;
        let result = (self.run)(state, &Args::new(self.params, first, args)?)?;
        charge(state, 0)?;
        if let Some(text) = result.as_str() {
            check_length(text.len())?;
        }
        // An item is never deeper than what it was in.
        if self.name != "twig_get" {
            check_depth(state, &result)?;
        }
        Ok(result)
    }
}

/// Every helper of this module.
pub(crate) fn helpers() -> impl Iterator<Item = &'static Helper> {
    [
        arrays::HELPERS,
        arrows::HELPERS,
        compare::HELPERS,
        dates::HELPERS,
        json::HELPERS,
        numbers::HELPERS,
        text::HELPERS,
    ]
    .into_iter()
    .flatten()
}

pub(crate) fn register(env: &mut Environment, helper: &'static Helper) {
    let run = |state: &State, args: Rest<ValueOrKwargs>| helper.call(state, args.into_values());
    match helper.kind {
        NameKind::Filter => env.add_filter(helper.name, run),
        NameKind::Function => env.add_function(helper.name, run),
        NameKind::Test => env.add_test(
            helper.name,
            |state: &State, args: Rest<ValueOrKwargs>| -> Result<bool, Error> {
                Ok(helper.call(state, args.into_values())?.is_true())
            },
        ),
        NameKind::Method => {}
    }
}

/// Why this value has no macro to call. minijinja asks before it looks for one.
fn no_macro(value: &Value, name: &str) -> Error {
    let shown = &name[MACRO.len()..];
    match value.get_attr(name) {
        Ok(found) if !found.is_undefined() => ErrorKind::UnknownMethod.into(),
        _ if value.is_undefined() => fail(format!(
            "`{shown}()` is called, but its `import` tag was not reached, or its name now has \
             another value"
        )),
        _ => fail(format!("there is no macro `{shown}` in this file")),
    }
}

/// `x starts with y` and `x ends with y`, which are translated to methods.
pub(crate) fn unknown_method(
    state: &mut State,
    value: &Value,
    name: &str,
    args: &[Value],
) -> Result<Value, Error> {
    let test: fn(&str, &str) -> bool = match name {
        "startswith" => |a, b| a.starts_with(b),
        "endswith" => |a, b| a.ends_with(b),
        _ if name.starts_with(MACRO) => return Err(no_macro(value, name)),
        // minijinja then looks for a macro with this name.
        _ => return Err(ErrorKind::UnknownMethod.into()),
    };
    let other = args.first().cloned().unwrap_or_default();
    Ok(match (php(value), php(&other)) {
        (Php::Text(a), Php::Text(b)) => {
            charge(state, a.len().min(b.len()) / 64)?;
            test(a, b)
        }
        // Safe text is an object, and Twig only takes strings.
        _ => false,
    }
    .into())
}
