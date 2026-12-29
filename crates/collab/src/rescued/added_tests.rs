use super::*;
use crate::rescued::tests::added as strings;

/// Strings with letters of one UTF-16 unit and of two, and clocks that nothing has between them.
const PARTS: [(u64, &str); 4] = [(10, "a🔥b"), (20, "🔥🔥"), (24, "cd"), (40, "é𝄞🔥x𝄞")];

fn steps() -> Steps {
    Steps::of(1_000)
}

/// How many of the letters have a clock up to this one, counted one by one.
fn not_later(parts: &[(u64, &str)], clock: u64) -> usize {
    let mut count = 0;
    for (first, text) in parts {
        let mut next = *first;
        for letter in text.chars() {
            count += usize::from(next <= clock);
            next += letter.len_utf16() as u64;
        }
    }
    count
}

/// Where the letters begin that are later than a text is asked once for each text, and an update can be
/// millions of letters long. It is looked up: no letter is read for it, and it takes no step.
#[test]
fn where_later_letters_begin_is_looked_up_and_no_letter_is_read() {
    let added = Added::new(&strings(&PARTS), &[], steps());
    for clock in 0..60 {
        assert_eq!(added.after(clock), At(not_later(&PARTS, clock)), "{clock}");
    }
    assert_eq!((added.compared(), added.steps.used()), (0, 0));
    assert_eq!(Added::new(&[], &[], steps()).after(5), At(0));
}

/// An update that is made by hand can have its strings in any order. Then no place is right, and each
/// is still one of the update.
#[test]
fn strings_in_no_order_are_looked_up_without_harm() {
    let added = Added::new(
        &strings(&[(10, "ab"), (15, "c🔥"), (10, "ef"), (3, "g")]),
        &[],
        steps(),
    );
    for clock in 0..30 {
        assert!(added.after(clock) <= added.end(), "{clock}");
    }
}

/// A letter is handed out to be compared when a step was taken for it, and not otherwise.
#[test]
fn no_letter_is_read_that_the_steps_do_not_pay_for() {
    let text = "abcdefghij";
    let wanted: Vec<char> = text.chars().collect();
    let mut added = Added::new(&strings(&[(10, text)]), &[], Steps::of(7));
    let end = added.end();
    assert_eq!(added.has_here(&wanted[..4], At(0), end), Some(true));
    assert_eq!((added.compared(), added.steps.used()), (4, 4));
    assert_eq!(added.free(At(4), end), Some(Some('e')));
    // Behind the writing nothing is read, and nothing is paid for.
    assert_eq!(added.free(At(10), end), Some(None));
    assert_eq!(added.free(At(4), At(4)), Some(None));
    assert_eq!((added.compared(), added.steps.used()), (5, 5));
    // To look where there is no letter is a step as well.
    assert_eq!(added.has_here(&wanted[..1], At(10), end), Some(false));
    assert_eq!((added.compared(), added.steps.used()), (5, 6));
    // Four letters are not paid for by one step, and none of them is read: not then, and not later.
    assert_eq!(added.has_here(&wanted[4..8], At(4), end), None);
    assert_eq!(added.free(At(5), end), None);
    assert_eq!((added.compared(), added.steps.used()), (5, 7));
}

/// Letters that the update brings under clocks which the page names are no copy of anything, until the
/// text that they were lost with is found. Then they are told so by their clocks, which is looked up as
/// well.
#[test]
fn letters_that_were_lost_themselves_are_free_when_their_text_is_found() {
    let named = [11..14, 24..25];
    let mut added = Added::new(&strings(&PARTS), &named, steps());
    let end = added.end();
    let free = |added: &mut Added| -> String {
        let places = (0..end.0).map(At);
        let letters = places.filter_map(|at| added.free(at, end).unwrap());
        letters.collect()
    };
    assert_eq!(free(&mut added), "a🔥🔥dé𝄞🔥x𝄞");
    added.free_own(std::slice::from_ref(&(11..14)));
    assert_eq!(free(&mut added), "a🔥b🔥🔥dé𝄞🔥x𝄞");
    added.free_own(&[0..11, 24..25]);
    assert_eq!(free(&mut added), "a🔥b🔥🔥cdé𝄞🔥x𝄞");
}
