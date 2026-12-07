//! The functions the verifier adds to CEL. None of them knows a domain, reads a clock or reaches a network.

// CEL hands every argument to a function by value.
#![allow(clippy::needless_pass_by_value)]

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use cel::objects::{Key, Map};
use cel::{Context, ExecutionError, Value};
use regex::Regex;

use crate::expr;

/// Adds every function to a context.
pub(crate) fn add_to(context: &mut Context<'_, '_>) {
    let added = [
        context.add_function("index_of", index_of),
        context.add_function("list_of", list_of),
        context.add_function("pick", pick),
        context.add_function("texts", texts),
        context.add_function("find_all", find_all),
        context.add_function("is_datetime", |text: Value| {
            Value::Bool(as_text(&text).is_some_and(is_datetime))
        }),
        context.add_function("is_duration", |text: Value| {
            Value::Bool(as_text(&text).is_some_and(is_duration))
        }),
        context.add_function("instant", instant),
        context.add_function("sum", sum),
        context.add_function("parses_cel", |text: Value| {
            Value::Bool(as_text(&text).is_some_and(|source| expr::Expr::compile(source).is_ok()))
        }),
    ];
    for result in added {
        result.expect("a verifier function has the name of a CEL function");
    }
}

fn error(function: &str, message: impl ToString) -> ExecutionError {
    ExecutionError::function_error(function, message)
}

fn as_text(value: &Value) -> Option<&str> {
    match value {
        Value::String(text) => Some(text.as_str()),
        _ => None,
    }
}

/// `index_of(list, value)`: the position of the first item equal to `value`, or -1.
fn index_of(list: Value, value: Value) -> Result<Value, ExecutionError> {
    let Value::List(items) = list else {
        return Err(error("index_of", "the first argument is not a list"));
    };
    let at = items.iter().position(|item| *item == value);
    Ok(Value::Int(at.and_then(|at| i64::try_from(at).ok()).unwrap_or(-1)))
}

/// `list_of(value)`: a list as it is, null as an empty list, anything else as a list of one.
fn list_of(value: Value) -> Value {
    match value {
        Value::List(_) => value,
        Value::Null => Value::List(Arc::new(Vec::new())),
        other => Value::List(Arc::new(vec![other])),
    }
}

/// `pick(map, names)`: the fields of `map` whose names are in `names`.
fn pick(map: Value, names: Value) -> Result<Value, ExecutionError> {
    let (Value::Map(map), Value::List(names)) = (map, names) else {
        return Err(error("pick", "the arguments are not a map and a list of names"));
    };
    let mut picked = HashMap::new();
    for name in names.iter() {
        let Value::String(name) = name else {
            return Err(error("pick", "a name is not a text"));
        };
        let key = Key::from(name.clone());
        if let Some(value) = map.map.get(&key) {
            picked.insert(key, value.clone());
        }
    }
    Ok(Value::Map(Map { map: Arc::new(picked) }))
}

/// `texts(value)`: every text inside a value, however deep: itself, or the texts of its items, and of its fields in
/// the order of their names.
fn texts(value: Value) -> Value {
    let mut found = Vec::new();
    collect_texts(&value, &mut found);
    Value::List(Arc::new(found))
}

fn collect_texts(value: &Value, found: &mut Vec<Value>) {
    match value {
        Value::String(_) => found.push(value.clone()),
        Value::List(items) => items.iter().for_each(|item| collect_texts(item, found)),
        Value::Map(map) => {
            let mut fields: Vec<_> = map.map.iter().collect();
            fields.sort_by_key(|(key, _)| key_order(key));
            for (_, item) in fields {
                collect_texts(item, found);
            }
        }
        _ => {}
    }
}

fn key_order(key: &Key) -> String {
    match key {
        Key::String(text) => text.to_string(),
        Key::Int(number) => number.to_string(),
        Key::Uint(number) => number.to_string(),
        Key::Bool(flag) => flag.to_string(),
    }
}

/// `find_all(text, pattern)`: every match of a regular expression in a text, or in each text of a list, in order.
/// A match gives its first group when the expression has one, otherwise the whole match.
fn find_all(texts: Value, pattern: Value) -> Result<Value, ExecutionError> {
    let Some(pattern) = as_text(&pattern) else {
        return Err(error("find_all", "the pattern is not a text"));
    };
    let regex = Regex::new(pattern).map_err(|problem| error("find_all", problem))?;
    let sources: Vec<&str> = match &texts {
        Value::String(text) => vec![text.as_str()],
        Value::List(items) => items
            .iter()
            .map(|item| as_text(item).ok_or_else(|| error("find_all", "an item is not a text")))
            .collect::<Result<_, _>>()?,
        _ => {
            return Err(error(
                "find_all",
                "the first argument is neither a text nor a list of texts",
            ));
        }
    };
    let mut found = Vec::new();
    for source in sources {
        for captures in regex.captures_iter(source) {
            let matched = captures.get(1).or_else(|| captures.get(0)).map_or("", |m| m.as_str());
            found.push(Value::String(Arc::new(matched.to_owned())));
        }
    }
    Ok(Value::List(Arc::new(found)))
}

static DATETIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2})(?:\.\d+)?)?(Z|([+-])(\d{2}):(\d{2}))$")
        .expect("the date and time pattern compiles")
});

static DURATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^P(?:(\d+)W|(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?)$")
        .expect("the duration pattern compiles")
});

/// The parts of a date and time: year, month, day, hour, minute, second and offset in seconds.
struct DateTime {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    offset: i64,
}

fn parse_datetime(text: &str) -> Option<DateTime> {
    let captures = DATETIME.captures(text)?;
    let number = |at: usize| captures.get(at).map_or(Some(0), |m| m.as_str().parse::<i64>().ok());
    let date = DateTime {
        year: number(1)?,
        month: number(2)?,
        day: number(3)?,
        hour: number(4)?,
        minute: number(5)?,
        second: number(6)?,
        offset: {
            let (hours, minutes) = (number(9)?, number(10)?);
            if hours > 23 || minutes > 59 {
                return None;
            }
            let sign = if captures.get(8).is_some_and(|m| m.as_str() == "-") {
                -1
            } else {
                1
            };
            sign * (hours * 3600 + minutes * 60)
        },
    };
    let leap = date.year % 4 == 0 && (date.year % 100 != 0 || date.year % 400 == 0);
    let days = match date.month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    let valid = (1..=days).contains(&date.day) && date.hour <= 23 && date.minute <= 59 && date.second <= 59;
    valid.then_some(date)
}

/// Whether a text is a date and time with its offset from UTC, as in RFC 3339, seconds optional.
pub(crate) fn is_datetime(text: &str) -> bool {
    parse_datetime(text).is_some()
}

/// Whether a text is an ISO 8601 duration in weeks, or in days, hours, minutes and seconds, above zero.
pub(crate) fn is_duration(text: &str) -> bool {
    if text.ends_with('T') {
        return false;
    }
    let Some(captures) = DURATION.captures(text) else {
        return false;
    };
    let numbers: Vec<&str> = captures.iter().skip(1).flatten().map(|m| m.as_str()).collect();
    !numbers.is_empty() && numbers.iter().any(|number| number.bytes().any(|digit| digit != b'0'))
}

/// The days from 1970-01-01 to a date of the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// `instant(text)`: the moment a date and time names, in whole seconds since 1970-01-01T00:00:00Z.
fn instant(text: Value) -> Result<Value, ExecutionError> {
    let date = as_text(&text)
        .and_then(parse_datetime)
        .ok_or_else(|| error("instant", "the argument is not a date and time with its offset"))?;
    let days = days_from_civil(date.year, date.month, date.day);
    Ok(Value::Int(
        days * 86_400 + date.hour * 3600 + date.minute * 60 + date.second - date.offset,
    ))
}

/// `sum(list)`: the sum of a list of numbers: a whole number when every item is one, otherwise a double.
fn sum(list: Value) -> Result<Value, ExecutionError> {
    let Value::List(items) = list else {
        return Err(error("sum", "the argument is not a list"));
    };
    let mut whole: i64 = 0;
    let mut double: Option<f64> = None;
    for item in items.iter() {
        match item {
            #[allow(clippy::cast_precision_loss)]
            Value::Int(number) => match double.as_mut() {
                Some(total) => *total += *number as f64,
                None => {
                    whole = whole
                        .checked_add(*number)
                        .ok_or_else(|| error("sum", "the sum is too large"))?;
                }
            },
            #[allow(clippy::cast_precision_loss)]
            Value::Float(number) => *double.get_or_insert(whole as f64) += number,
            _ => return Err(error("sum", "an item is not a number")),
        }
    }
    Ok(double.map_or(Value::Int(whole), Value::Float))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_times_follow_the_calendar_and_need_an_offset() {
        assert!(is_datetime("2026-12-07T18:30:00-03:00"));
        assert!(is_datetime("2026-12-07T18:30Z"));
        assert!(is_datetime("2028-02-29T23:59:59.25+14:00"));
        assert!(!is_datetime("2026-02-29T10:00:00Z"));
        assert!(!is_datetime("2026-04-31T10:00:00Z"));
        assert!(!is_datetime("2026-12-07T24:00:00Z"));
        assert!(!is_datetime("2026-12-07T10:00:00"));
        assert!(!is_datetime("2026-12-07T10:00:00+24:00"));
        assert!(!is_datetime("2026-12-07T10:00.5Z"));
        assert!(!is_datetime("P1D"));
    }

    #[test]
    fn durations_are_above_zero_and_well_formed() {
        for good in ["P1D", "PT2H", "P1DT2H30M", "P2W", "PT0H1S"] {
            assert!(is_duration(good), "{good}");
        }
        for bad in ["P", "PT", "P1DT", "PT0S", "P0D", "P1W1D", "1D", "P1H", "-P1D"] {
            assert!(!is_duration(bad), "{bad}");
        }
    }

    #[test]
    fn instants_count_seconds_since_1970_in_utc() {
        let seconds = |text: &str| match instant(Value::String(Arc::new(text.to_owned()))).unwrap() {
            Value::Int(seconds) => seconds,
            other => panic!("{other:?}"),
        };
        assert_eq!(seconds("1970-01-01T00:00:00Z"), 0);
        assert_eq!(seconds("2000-03-01T00:00:00Z"), 951_868_800);
        assert_eq!(seconds("2026-12-07T10:00:00Z"), seconds("2026-12-07T07:00:00-03:00"));
        assert_eq!(seconds("1969-12-31T23:59:59Z"), -1);
    }

    #[test]
    fn sums_stay_whole_until_a_double_appears() {
        let list = |items: Vec<Value>| Value::List(Arc::new(items));
        assert_eq!(
            sum(list(vec![Value::Int(1250), Value::Int(350)])).unwrap(),
            Value::Int(1600)
        );
        assert_eq!(sum(list(vec![])).unwrap(), Value::Int(0));
        assert_eq!(
            sum(list(vec![Value::Int(1), Value::Float(0.5), Value::Int(2)])).unwrap(),
            Value::Float(3.5)
        );
        assert!(sum(list(vec![Value::Int(i64::MAX), Value::Int(1)])).is_err());
        assert!(sum(list(vec![Value::Bool(true)])).is_err());
    }
}
