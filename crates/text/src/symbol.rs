//! Emoji.

/// Makes the emoji before it colourful, or paints its skin.
const MODIFIERS: std::ops::RangeInclusive<char> = '\u{1F3FB}'..='\u{1F3FF}';
/// Two of these are a flag.
const FLAG_LETTERS: std::ops::RangeInclusive<char> = '\u{1F1E6}'..='\u{1F1FF}';
const JOINER: char = '\u{200D}';

/// Whether a character is a picture of its own. Bullets, arrows and boxes are not: they decorate a
/// text, and nobody looks for them.
pub(super) fn is_emoji(c: char) -> bool {
    !MODIFIERS.contains(&c)
        && !c.is_alphanumeric()
        && matches!(c,
            '\u{231A}'..='\u{231B}' | '\u{23E9}'..='\u{23F3}' | '\u{23F8}'..='\u{23FA}'
            | '\u{2600}'..='\u{26FF}' | '\u{2702}'..='\u{2764}' | '\u{2795}'..='\u{2797}'
            | '\u{2B1B}'..='\u{2B1C}' | '\u{2B50}' | '\u{2B55}'
            | '\u{1F000}'..='\u{1FAFF}')
}

/// The length in bytes of the emoji at the start of `text`: a flag, or a picture with its skin and
/// everything joined to it, such as a family.
pub(super) fn emoji_len(text: &str) -> usize {
    let mut chars = text.char_indices().peekable();
    let Some((_, first)) = chars.next() else {
        return 0;
    };
    if FLAG_LETTERS.contains(&first) {
        let _ = chars.next_if(|(_, c)| FLAG_LETTERS.contains(c));
    }
    let extends = |c: char| c == JOINER || c == '\u{FE0F}' || MODIFIERS.contains(&c);
    let mut is_joined = false;
    while let Some((_, c)) = chars.next_if(|(_, c)| extends(*c) || (is_joined && is_emoji(*c))) {
        is_joined = c == JOINER;
    }
    chars.peek().map_or(text.len(), |(at, _)| *at)
}

/// Whether a folded word is an emoji.
#[must_use]
pub fn is_symbol(word: &str) -> bool {
    word.starts_with(is_emoji)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emoji_is_read_as_a_whole() {
        for emoji in ["🎄", "❤️", "👍🏽", "👩‍👩‍👧", "🇩🇪", "🏳️‍🌈", "🧑🏽‍💻"]
        {
            assert_eq!(
                emoji_len(&format!("{emoji}🎉 more")),
                emoji.len(),
                "{emoji}"
            );
            assert_eq!(emoji_len(emoji), emoji.len(), "{emoji}");
        }
        assert_eq!(emoji_len("🇩🇪🇫🇷"), "🇩🇪".len());
    }

    #[test]
    fn letters_digits_and_bullets_are_no_emoji() {
        for text in ["a", "1", "東", "•", "→", "—", "©", "☃text", "🏽"] {
            assert_eq!(is_symbol(text), text.starts_with('☃'), "{text}");
        }
    }
}
