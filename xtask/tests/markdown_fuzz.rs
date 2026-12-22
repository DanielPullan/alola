use std::cell::RefCell;

use xtask::markdown_fuzz::{Answer, Case, find_difference};

fn answer(html: usize, is_warned: bool) -> Answer {
    Answer {
        html: html.to_string(),
        is_warned,
    }
}

fn length(cases: &[Case]) -> Vec<String> {
    let lengths = cases.iter().map(|case| case.markdown.len().to_string());
    lengths.collect()
}

#[test]
fn a_difference_is_cut_down_to_what_makes_it() {
    let pico = |cases: &[Case]| Ok(length(cases));
    let alola = |case: &Case| {
        let is_wrong = case.markdown.contains('é') && case.markdown.contains('_');
        let is_wrong = is_wrong && case.options.breaks;
        let length = case.markdown.len() + usize::from(is_wrong);
        // Those with a warning don't count.
        let has_warning = case.markdown.contains('*');
        answer(length + usize::from(has_warning), has_warning)
    };
    let found = find_difference(1, 20_000, false, pico, alola);
    let found = found.unwrap().unwrap();
    let mut chars: Vec<char> = found.case.markdown.chars().collect();
    chars.sort();
    assert_eq!(chars, ['_', 'é']);
    assert!(found.case.options.breaks && !found.case.options.single_line);
    assert!(found.case.options.auto_urls && !found.case.options.escape);
    assert_eq!((found.pico.as_str(), found.alola.as_str()), ("3", "4"));
}

#[test]
fn a_seed_always_gives_the_same_texts() {
    let texts = |seed, extra| {
        let seen = RefCell::new(Vec::new());
        let pico = |cases: &[Case]| {
            seen.borrow_mut().extend_from_slice(cases);
            Ok(length(cases))
        };
        let same = |case: &Case| answer(case.markdown.len(), false);
        let found = find_difference(seed, 500, extra, pico, same).unwrap();
        assert_eq!(found, None);
        seen.into_inner()
    };
    let one = texts(1, false);
    assert_eq!(one.len(), 500);
    assert_eq!(one, texts(1, false));
    assert_ne!(one, texts(2, false));
    assert!(texts(1, true).iter().all(|case| case.options.extra));
}
