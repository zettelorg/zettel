//! What is different between two versions of a text.

use std::collections::HashMap;
use std::ops::Range;

use super::sequence::{between, common_sequence};

/// A character, and by a number what else about it counts. Two with different numbers are different.
pub(crate) type Unit = (char, u32);

/// A part of a text, as it is and as it is wanted. One of them can be empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gap {
    pub(crate) have: Range<usize>,
    pub(crate) want: Range<usize>,
}

/// The parts that are different, in order. What is between them is the same.
///
/// Whole words are compared, and then the letters at both ends of what is left. A word or more has to
/// be the same between two differences, or they are one: letters that two sentences happen to share
/// say nothing.
pub(crate) fn difference(have: &[Unit], want: &[Unit]) -> Vec<Gap> {
    let (top, bottom) = same_ends(have, want);
    let (have_middle, want_middle) = (
        &have[top..have.len() - bottom],
        &want[top..want.len() - bottom],
    );
    if have_middle.is_empty() && want_middle.is_empty() {
        return Vec::new();
    }
    let (have_words, want_words) = (words(have_middle), words(want_middle));
    let mut numbers = HashMap::new();
    let have_numbers = numbered(&mut numbers, have_middle, &have_words);
    let want_numbers = numbered(&mut numbers, want_middle, &want_words);
    let same = common_sequence(&have_numbers, &want_numbers);

    let mut gaps: Vec<Gap> = Vec::new();
    for (have_gap, want_gap) in between(&same, have_words.len(), want_words.len()) {
        if have_gap.is_empty() && want_gap.is_empty() {
            continue;
        }
        let gap = Gap {
            have: units(&have_words, have_gap, top),
            want: units(&want_words, want_gap, top),
        };
        match gaps.last_mut() {
            Some(last) if !has_word(&have[last.have.end..gap.have.start]) => {
                last.have.end = gap.have.end;
                last.want.end = gap.want.end;
            }
            Some(_) | None => gaps.push(gap),
        }
    }
    for gap in &mut gaps {
        let (top, bottom) = same_ends(&have[gap.have.clone()], &want[gap.want.clone()]);
        gap.have = gap.have.start + top..gap.have.end - bottom;
        gap.want = gap.want.start + top..gap.want.end - bottom;
    }
    gaps
}

/// The differences, with those as one that have less between them than each of them changes. When a sentence is
/// written anew, an "and the" that is still in it says nothing: whoever types beside that would find their text in the
/// middle of the new sentence.
pub(super) fn without_islands(gaps: Vec<Gap>) -> Vec<Gap> {
    let size = |gap: &Gap| gap.have.len().max(gap.want.len());
    // Between two that only add something the old text is all there, and so none of it is there by chance.
    let only_add = |a: &Gap, b: &Gap| a.have.is_empty() && b.have.is_empty();
    let is_island =
        |a: &Gap, b: &Gap| !only_add(a, b) && b.have.start - a.have.end <= size(a).min(size(b));
    let mut kept: Vec<Gap> = Vec::with_capacity(gaps.len());
    for mut gap in gaps {
        // One that has grown can take the one before it, too.
        while let Some(last) = kept.pop_if(|last| is_island(last, &gap)) {
            gap = Gap {
                have: last.have.start..gap.have.end,
                want: last.want.start..gap.want.end,
            };
        }
        kept.push(gap);
    }
    kept
}

/// How much is the same at the beginning, and of the rest at the end.
fn same_ends(have: &[Unit], want: &[Unit]) -> (usize, usize) {
    let is_same = |(a, b): &(&Unit, &Unit)| a == b;
    let top = have.iter().zip(want).take_while(is_same).count();
    let room = have.len().min(want.len()) - top;
    let from_bottom = have.iter().rev().zip(want.iter().rev()).take(room);
    (top, from_bottom.take_while(is_same).count())
}

/// Whether there is something that a difference on one side and one on the other are not about.
fn has_word(units: &[Unit]) -> bool {
    let letters = units.iter().filter(|(c, _)| c.is_alphanumeric());
    letters.count() > 1
}

/// Where each word ends. Everything that is not part of one is a word of its own.
fn words(text: &[Unit]) -> Vec<Range<usize>> {
    let mut start = 0;
    let together = |a: &Unit, b: &Unit| is_letter(a.0) && is_letter(b.0) && a.1 == b.1;
    text.chunk_by(together)
        .map(|word| {
            let range = start..start + word.len();
            start = range.end;
            range
        })
        .collect()
}

/// Not in scripts that are written without spaces, where a whole sentence would be one word.
pub(crate) fn is_letter(c: char) -> bool {
    const FIRST_WITHOUT_SPACES: char = '\u{2e80}';
    c.is_alphanumeric() && c < FIRST_WITHOUT_SPACES
}

fn numbered<'t>(
    numbers: &mut HashMap<&'t [Unit], usize>,
    text: &'t [Unit],
    words: &[Range<usize>],
) -> Vec<usize> {
    let mut number = |word: &Range<usize>| {
        let next = numbers.len();
        *numbers.entry(&text[word.clone()]).or_insert(next)
    };
    words.iter().map(&mut number).collect()
}

/// The units of some of the words, `from` units into the text.
fn units(words: &[Range<usize>], gap: Range<usize>, from: usize) -> Range<usize> {
    let end_of = |before: usize| before.checked_sub(1).map_or(0, |word| words[word].end);
    from + end_of(gap.start)..from + end_of(gap.end)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn units_of(text: &str) -> Vec<Unit> {
        text.chars().map(|c| (c, 0)).collect()
    }

    /// The differences as `have>want`.
    fn differences(have: &str, want: &str) -> Vec<String> {
        let (a, b) = (units_of(have), units_of(want));
        let text = |units: &[Unit]| units.iter().map(|(c, _)| c).collect::<String>();
        let show = |gap: Gap| format!("{}>{}", text(&a[gap.have]), text(&b[gap.want]));
        difference(&a, &b).into_iter().map(show).collect()
    }

    #[test]
    fn only_what_is_different_is_found() {
        let none: [&str; 0] = [];
        assert_eq!(differences("", ""), none);
        assert_eq!(differences("same", "same"), none);
        assert_eq!(differences("", "a"), [">a"]);
        assert_eq!(differences("a b", ""), ["a b>"]);
        assert_eq!(differences("The brwon fox", "The brown fox"), ["wo>ow"]);
        assert_eq!(differences("one two", "one, two"), [">,"]);
        // Two that are far apart, with a sentence between them that stays.
        assert_eq!(
            differences(
                "Ana met Bob in the park on Monday",
                "Eva met Bob in the park on Friday"
            ),
            ["An>Ev", "Mon>Fri"]
        );
        // The letters and the space that these share are chance.
        assert_eq!(
            differences("x red car y", "x old cat y"),
            ["red car>old cat"]
        );
        assert_eq!(differences("今日は雨です", "今日は晴です"), ["雨>晴"]);
    }

    #[test]
    fn a_character_with_another_look_is_different() {
        let mut want = units_of("one two three");
        want[4..7].iter_mut().for_each(|unit| unit.1 = 1);
        let gap = Gap {
            have: 4..7,
            want: 4..7,
        };
        assert_eq!(difference(&units_of("one two three"), &want), [gap]);
    }

    #[test]
    fn little_that_is_the_same_between_two_large_differences_is_changed_too() {
        let changed = |have: &str, want: &str| {
            let (have, want) = (units_of(have), units_of(want));
            let gaps = without_islands(difference(&have, &want)).into_iter();
            gaps.map(|gap| gap.have.len()).collect::<Vec<_>>()
        };
        // "the" is in both by chance.
        assert_eq!(changed("Bring the bottles", "Forget the glasses"), [15]);
        // Two words of a sentence that stays.
        assert_eq!(
            changed(
                "Ana met Bob in the park on Monday",
                "Eva met Bob in the park on Friday"
            ),
            [2, 3]
        );
        // Nothing of the old text has gone, so it is all still there and not by chance.
        let more = "Please remember to Buy milk and the bread today";
        assert_eq!(changed("Buy milk", more), [0, 0]);
        // The last two become one, and that is larger than what is in front of it.
        let gap = |have, want| Gap { have, want };
        let gaps = vec![gap(0..6, 0..6), gap(10..13, 10..13), gap(15..18, 15..18)];
        assert_eq!(without_islands(gaps), [gap(0..18, 0..18)]);
    }

    proptest! {
        #[test]
        fn putting_the_differences_in_gives_the_wanted_text(
            have in "[ab ,.é漢]{0,40}",
            want in "[ab ,.é漢]{0,40}",
            has_islands in any::<bool>(),
        ) {
            let gaps = |a: &[Unit], b: &[Unit]| match has_islands {
                true => difference(a, b),
                false => without_islands(difference(a, b)),
            };
            let (a, b) = (units_of(&have), units_of(&want));
            let mut made = Vec::new();
            let mut end = 0;
            for gap in gaps(&a, &b) {
                prop_assert!(gap.have.start >= end);
                prop_assert!(!gap.have.is_empty() || !gap.want.is_empty());
                made.extend_from_slice(&a[end..gap.have.start]);
                prop_assert_eq!(made.len(), gap.want.start);
                made.extend_from_slice(&b[gap.want]);
                end = gap.have.end;
            }
            made.extend_from_slice(&a[end..]);
            prop_assert_eq!(made, b);
        }
    }
}
