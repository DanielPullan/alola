//! Compares with what PHP gave, in `corpus/dates/php.json`.

use jiff::Timestamp;
use serde_json::Value;

use super::{Basis, next_change, strtotime, time_zone};

/// Gives the texts, and for each the times in `php.json`.
fn check(answers: &Value, is_random: bool) -> Vec<String> {
    let moments = [0, 1].map(|at| {
        let moment = answers["moments"][at].as_i64().unwrap();
        Timestamp::from_second(moment).unwrap()
    });
    let zone = answers["zone"].as_str().unwrap();
    let zone = time_zone(zone).unwrap();
    let mut wrong = Vec::new();
    for answer in answers["answers"].as_array().unwrap() {
        let text = answer[0].as_str().unwrap();
        let wanted = [answer[1].as_i64(), answer[2].as_i64()];
        let found = moments.map(|now| strtotime(text, &zone, now));
        let basis = found[0].as_ref().map_or(Basis::Fixed, |found| found.basis);
        let found = found.map(|found| Some(found?.seconds));
        if found != wanted {
            wrong.push(format!("{text:?}: PHP {wanted:?}, Alola {found:?}"));
        } else if (basis == Basis::Fixed) != (wanted[0] == wanted[1])
            && (basis == Basis::Fixed || !is_random)
        {
            wrong.push(format!("{text:?}: PHP {wanted:?}, but {basis:?}"));
        }
    }
    wrong
}

#[test]
fn dates_are_those_of_php() {
    let answers = serde_json::from_str(include_str!("../../corpus/dates/php.json")).unwrap();
    let wrong = check(&answers, false);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
#[ignore = "for trials: ALOLA_DATES names a file like php.json"]
fn other_dates_are_those_of_php() {
    let file = std::env::var("ALOLA_DATES").unwrap();
    let answers = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let wrong = check(&answers, true);
    assert!(wrong.is_empty(), "{}\n{}", wrong.join("\n"), wrong.len());
}

/// A page can hold many dates, and none may take long.
#[test]
fn long_texts_take_no_long_time() {
    let now = Timestamp::UNIX_EPOCH;
    for part in [
        " ", "+", "- ", "1", "Jan ", "1 ", "+1 day ", "first ", "a", "Aa/", "t1", ".",
    ] {
        let start = std::time::Instant::now();
        for _ in 0..10 {
            strtotime(
                &part.repeat(500 / part.len()),
                &jiff::tz::TimeZone::UTC,
                now,
            );
        }
        let time = start.elapsed() / 10;
        println!("{part:?} {time:?}");
        assert!(time.as_millis() < 50, "{part:?} took {time:?}");
        let long = part.repeat(501);
        assert!(strtotime(long.trim(), &jiff::tz::TimeZone::UTC, now).is_none() || part == " ");
    }
}

#[test]
fn a_date_that_moves_is_worked_out_again() {
    let zone = time_zone("Europe/London").unwrap();
    let next = |basis, now: &str| {
        let next = next_change(basis, now.parse().unwrap(), &zone);
        next.map(|next| next.to_string())
    };
    assert_eq!(next(Basis::Fixed, "2026-12-22T15:04:05Z"), None);
    for (basis, now, wanted) in [
        (Basis::Now, "2026-12-22T15:04:05Z", "2026-12-22T15:05:05Z"),
        (Basis::Today, "2026-12-22T15:04:05Z", "2026-12-23T00:00:00Z"),
        // In the site's zone, also as the clock changes.
        (Basis::Today, "2026-07-01T22:59:59Z", "2026-07-01T23:00:00Z"),
        (Basis::Today, "2026-07-01T23:00:00Z", "2026-07-02T23:00:00Z"),
        (Basis::Today, "2026-10-25T12:00:00Z", "2026-10-26T00:00:00Z"),
    ] {
        assert_eq!(next(basis, now).as_deref(), Some(wanted), "{now}");
    }
}
