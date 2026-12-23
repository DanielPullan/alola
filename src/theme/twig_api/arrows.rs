//! Arrow functions, and the filters which take one.
//!
//! The translator gives the body as text, and the variables it reads as a map.
//! minijinja compiles the body once for each use of the filter, and works it
//! out for each item.

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::Arc;

use minijinja::value::{Object, ObjectRepr, Value};
use minijinja::{Error, Expression, State};

use super::value::{array, charge, check_depth, fail, null_if_missing, truth, values};
use super::{Args, Helper, filter, function};

/// What starting on one item counts for.
const CALL_WORK: usize = 20;

pub(super) const HELPERS: &[Helper] = &[
    function("twig_arrow", &["", "", ""], |_, args| {
        Ok(Value::from_object(Arrow {
            body: args.get(0).as_str().unwrap_or_default().into(),
            params: values(args.get(1)),
            variables: args.get(2).clone(),
        }))
    }),
    // It is around each body, to tell how much work that was.
    function("twig_result", &[""], |state, args| {
        // What was noted so far belongs to the body.
        charge(state, 0)?;
        WORK.set(state.fuel_levels().map_or(0, |(used, _)| used));
        Ok(args.get(0).clone())
    }),
    filter("filter", &["arrow"], |state, args| {
        let items = args.array(0, "filter")?;
        let arrow = Compiled::new(state, args.get(1))?;
        let mut kept = Vec::new();
        for (key, value) in items {
            if truth(&arrow.call(state, &[&value, &key])?) {
                kept.push((key, value));
            }
        }
        Ok(array(kept))
    }),
    filter("reduce", &["arrow", "initial"], |state, args| {
        let items = args.array(0, "reduce")?;
        let arrow = Compiled::new(state, args.get(1))?;
        let mut result = args.get(2).clone();
        for (_, value) in items {
            result = arrow.call(state, &[&result, &value])?;
            check_depth(state, &result)?;
        }
        Ok(result)
    }),
];

/// What `map` gives for a function, as Twig does. Nothing if it has the name of
/// a key, which is for Pico's own `map`.
pub(super) fn map(state: &State, args: &Args) -> Result<Option<Value>, Error> {
    if args.get(1).downcast_object_ref::<Arrow>().is_none() {
        return Ok(None);
    }
    let mut items = args.array(0, "map")?;
    let arrow = Compiled::new(state, args.get(1))?;
    for (key, value) in &mut items {
        *value = arrow.call(state, &[value, key])?;
        check_depth(state, value)?;
    }
    Ok(Some(array(items)))
}

thread_local! {
    /// The work of the body which was worked out last.
    static WORK: Cell<u64> = const { Cell::new(0) };
}

#[derive(Debug)]
struct Arrow {
    body: String,
    /// The names of its arguments.
    params: Vec<Value>,
    variables: Value,
}

impl Object for Arrow {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }
}

struct Compiled<'a, 'env> {
    arrow: &'a Arrow,
    body: Expression<'env, 'env>,
}

impl<'a, 'env> Compiled<'a, 'env> {
    fn new(state: &State<'_, 'env>, arrow: &'a Value) -> Result<Self, Error> {
        let arrow = arrow
            .downcast_object_ref::<Arrow>()
            .ok_or_else(|| fail("this filter needs an arrow function"))?;
        charge(state, arrow.body.len())?;
        let body = state
            .env()
            .compile_expression_owned(arrow.body.clone())
            .map_err(without_place)?;
        Ok(Compiled { arrow, body })
    }

    /// The result for these arguments. As in PHP, there can be more of them
    /// than the function takes, but not fewer.
    fn call(&self, state: &State, args: &[&Value]) -> Result<Value, Error> {
        let params = &self.arrow.params;
        if params.len() > args.len() {
            return Err(fail(format!(
                "the arrow function takes {} arguments, but gets {}",
                params.len(),
                args.len()
            )));
        }
        let args = args.iter().map(|value| (*value).clone());
        let variables = Variables {
            args: params.iter().cloned().zip(args).collect(),
            others: self.arrow.variables.clone(),
        };
        charge(state, CALL_WORK)?;
        let result = self
            .body
            .eval(Value::from_object(variables))
            .map_err(without_place)?;
        state.consume_fuel(WORK.take())?;
        Ok(null_if_missing(result))
    }
}

/// What a body sees.
#[derive(Debug)]
struct Variables {
    args: Vec<(Value, Value)>,
    others: Value,
}

impl Object for Variables {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        match self.args.iter().find(|(name, _)| name == key) {
            Some((_, value)) => Some(value.clone()),
            None => self
                .others
                .get_item(key)
                .ok()
                .filter(|value| !value.is_undefined()),
        }
    }
}

/// The error with no file and line of its own, so that those of the filter are
/// shown.
fn without_place(error: Error) -> Error {
    let detail = error.detail().map(|text| Cow::from(text.to_owned()));
    match detail {
        Some(detail) => Error::new(error.kind(), detail),
        None => error.kind().into(),
    }
}
