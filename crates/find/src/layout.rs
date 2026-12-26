//! Text typed on the wrong keyboard layout.

/// The keys that write letters on one of the two layouts, in English and in Russian.
const KEYS: [(char, char); 32] = [
    ('q', 'й'),
    ('w', 'ц'),
    ('e', 'у'),
    ('r', 'к'),
    ('t', 'е'),
    ('y', 'н'),
    ('u', 'г'),
    ('i', 'ш'),
    ('o', 'щ'),
    ('p', 'з'),
    ('[', 'х'),
    (']', 'ъ'),
    ('a', 'ф'),
    ('s', 'ы'),
    ('d', 'в'),
    ('f', 'а'),
    ('g', 'п'),
    ('h', 'р'),
    ('j', 'о'),
    ('k', 'л'),
    ('l', 'д'),
    (';', 'ж'),
    ('\'', 'э'),
    ('z', 'я'),
    ('x', 'ч'),
    ('c', 'с'),
    ('v', 'м'),
    ('b', 'и'),
    ('n', 'т'),
    ('m', 'ь'),
    (',', 'б'),
    ('.', 'ю'),
];

/// What the same keys write on the other layout: `roadmap` for `кщфвьфз`. `None` if the text has
/// letters of neither.
pub(crate) fn other(text: &str) -> Option<String> {
    let text = text.to_lowercase();
    let to_english = |c: char| {
        KEYS.iter()
            .find(|(_, russian)| *russian == c)
            .map(|key| key.0)
    };
    let to_russian = |c: char| {
        KEYS.iter()
            .find(|(english, _)| *english == c)
            .map(|key| key.1)
    };
    let is_russian = text.chars().any(|c| to_english(c).is_some());
    if !is_russian && !text.contains(|c: char| c.is_ascii_lowercase()) {
        return None;
    }
    let swap = |c| {
        if is_russian {
            to_english(c)
        } else {
            to_russian(c)
        }
        .unwrap_or(c)
    };
    Some(text.chars().map(swap).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_keys_write_something_else() {
        for (typed, meant) in [
            ("кщфвьфз", "roadmap"),
            ("Кщфвьфз 2026", "roadmap 2026"),
            ("ljhj;yfz rfhnf", "дорожная карта"),
        ] {
            assert_eq!(other(typed).as_deref(), Some(meant));
        }
        for text in ["", "2026", "東京", "[]"] {
            assert_eq!(other(text), None, "{text}");
        }
    }
}
