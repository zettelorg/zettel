//! The words of a text that is written without spaces, as far as the kinds of its letters tell.
//!
//! Japanese writes most of its words in Chinese characters or in katakana, and what holds them together in hiragana:
//! `京都の宿` is `京都` and `宿`. That is no analysis, and does not have to be one. It is only asked when nothing has the
//! whole text side by side.

use zettel_text::{Pattern, PhraseWord, WordEnd, is_unspaced};

/// How the characters of a word are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Letters {
    Hiragana,
    Katakana,
    /// Chinese characters, and all other scripts without spaces.
    Other,
}

/// What holds words together, or ends them, and says nothing by itself.
const PARTICLES: [&str; 24] = [
    "から",
    "まで",
    "より",
    "など",
    "です",
    "ます",
    "する",
    "した",
    "して",
    "ある",
    "いる",
    "さん",
    "には",
    "では",
    "との",
    "への",
    "での",
    "について",
    "という",
    "とは",
    "のは",
    "のが",
    "もの",
    "こと",
];

/// And those of one letter, which a word in hiragana can have behind it.
const LAST: [char; 9] = ['の', 'を', 'は', 'が', 'に', 'で', 'と', 'も', 'へ'];

impl Letters {
    fn of(c: char) -> Self {
        match c {
            '\u{3041}'..='\u{309F}' => Self::Hiragana,
            '\u{30A0}'..='\u{30FF}' => Self::Katakana,
            _ => Self::Other,
        }
    }
}

/// The words in a run of pairs of characters, each as pairs again. `None` if it is no such text, or only one word.
pub(crate) fn words(run: &[PhraseWord]) -> Option<Vec<Vec<PhraseWord>>> {
    let characters = characters(run)?;
    let pieces = characters.chunk_by(|(a, _), (b, _)| Letters::of(*a) == Letters::of(*b));
    let pieces = pieces.map(without_particle).filter(|piece| is_word(piece));
    let words: Vec<&[(char, WordEnd)]> = pieces.collect();
    let is_all = matches!(words.as_slice(), [word] if word.len() == characters.len());
    if words.is_empty() || is_all {
        return None;
    }
    Some(words.into_iter().map(pairs).collect())
}

/// A piece without the particle behind it: `じゃがの` is `じゃが`.
fn without_particle(piece: &[(char, WordEnd)]) -> &[(char, WordEnd)] {
    match piece {
        [rest @ .., (last, _)] if rest.len() > 1 && LAST.contains(last) => rest,
        _ => piece,
    }
}

/// One letter of hiragana is a particle or an ending. So are some words of it.
fn is_word(piece: &[(char, WordEnd)]) -> bool {
    let is_hiragana = piece
        .iter()
        .all(|(c, _)| Letters::of(*c) == Letters::Hiragana);
    let text: String = piece.iter().map(|(c, _)| *c).collect();
    !is_hiragana || (piece.len() > 1 && !PARTICLES.contains(&text.as_str()))
}

/// The characters of a run of pairs that overlap, with how the pair ends that each comes from.
fn characters(run: &[PhraseWord]) -> Option<Vec<(char, WordEnd)>> {
    let mut found = Vec::new();
    for word in run {
        let text = word.pattern.text.as_str();
        if !is_unspaced(text) {
            return None;
        }
        // Of each pair but the first one the first character is known already.
        let known = usize::from(!found.is_empty() && text.chars().nth(1).is_some());
        found.extend(text.chars().skip(known).map(|c| (c, word.pattern.end)));
    }
    Some(found)
}

/// A word as pairs of characters. One character alone is the beginning of any pair.
fn pairs(word: &[(char, WordEnd)]) -> Vec<PhraseWord> {
    let pattern = |offset, text: String, end| PhraseWord {
        offset,
        pattern: Pattern { text, end },
    };
    if let [(only, _)] = word {
        return vec![pattern(0, only.to_string(), WordEnd::Open)];
    }
    let pairs = word.windows(2).enumerate();
    let pairs = pairs.map(|(offset, pair)| {
        let text = pair.iter().map(|(c, _)| *c).collect();
        pattern(offset, text, WordEnd::Whole)
    });
    pairs.collect()
}

#[cfg(test)]
mod tests {
    use crate::testing::{Words, show};
    use crate::{Typing, understand_in_parts};

    #[test]
    fn particles_part_a_text_into_words() {
        let words = Words::new(100, &[]);
        for (typed, expected) in [
            ("京都の宿", vec!["京都", "宿"]),
            ("味噌汁の作り方", vec!["味噌+噌汁", "作", "方"]),
            ("回転ずし", vec!["回転", "ずし"]),
            ("肉じゃがのレシピ", vec!["肉", "じゃ+ゃが", "レシ+シピ"]),
            ("田辺さんの電話", vec!["田辺", "電話"]),
        ] {
            let terms = understand_in_parts(typed, Typing::Finished, &words).expect(typed);
            let first = |shown: Vec<String>| shown.into_iter().next().unwrap_or_default();
            let shown: Vec<String> = show(&terms).into_iter().map(first).collect();
            assert_eq!(shown, expected, "{typed}");
        }
        for whole in ["東京都", "カレー", "ずしや"] {
            let terms = understand_in_parts(whole, Typing::Finished, &words);
            assert_eq!(terms, None, "{whole}");
        }
    }
}
