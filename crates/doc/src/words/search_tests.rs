use super::*;

#[test]
fn words_are_counted_also_where_they_overlap() {
    let count = |text: &str, words: &str| match Places::of(words, text) {
        Places::Nowhere => 0,
        Places::One(_) => 1,
        Places::Several { found, first } => {
            assert!(first.len() >= 2 && first.len() <= SHOWN);
            assert!(first.iter().all(|place| text[place.clone()] == *words));
            found
        }
    };
    assert_eq!(count("", "a"), 0);
    assert_eq!(count("a", ""), 0);
    assert_eq!(count("a b", "a"), 1);
    assert_eq!(count("a b a", "a"), 2);
    assert_eq!(count("ababa", "aba"), 2);
    assert_eq!(count("éé", "é"), 2);
    assert_eq!(count(&"a ".repeat(50), "a"), 50);
}

#[test]
fn a_reading_that_is_there_as_it_is_written_comes_first() {
    let text = Searched::new("*a* and a and \\*b\\*");
    let one = |readings: &[&str]| {
        let readings: Vec<_> = readings.iter().map(|it| (*it).to_owned()).collect();
        text.one(&readings).map(|place| &text.text()[place])
    };
    assert_eq!(one(&["*a*", "a"]), Ok("*a*"));
    assert_eq!(one(&["*b*", "b"]), Ok("b"));
    assert_eq!(one(&["*b*"]), Ok("\\*b\\*"));
    let Err(NotOne::Several { found, how, .. }) = one(&["a"]) else {
        panic!("it is there several times");
    };
    assert_eq!((found, how), (4, Likeness::Exact));
    assert_eq!(one(&[""]), Err(NotOne::Empty));
}

#[test]
fn an_error_says_what_to_do() {
    let text = Searched::new("“one” two\n“one” three");
    let Places::Several { found, first } = text.places("\"one\"", Likeness::Lenient) else {
        panic!("it is there twice");
    };
    let error = text.several(found, Likeness::Lenient, &first).to_string();
    assert_eq!(
        error,
        "is not in the page as it is written, and with other escapes, quotes or spaces occurs 2 times in the \
         page, and has to name one place: write more of what is around it. It is there in:\n“one” two\n“one” three"
    );
}
