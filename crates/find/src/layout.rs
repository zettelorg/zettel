//! Text typed on the wrong keyboard layout.

/// The keys that write letters on one of the two layouts, in English (US) and in Russian.
const KEYS: [(char, char); 33] = [
    ('`', 'ё'),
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

/// The same with Shift, where one of the two writes no letter, so that ignoring case does not help.
/// The last pair has no letter at all, but the quote of the Russian layout, which means something in a
/// query.
const SHIFTED: [(char, char); 8] = [
    ('~', 'Ё'),
    ('{', 'Х'),
    ('}', 'Ъ'),
    (':', 'Ж'),
    ('"', 'Э'),
    ('<', 'Б'),
    ('>', 'Ю'),
    ('@', '"'),
];

/// What the same keys write on the other layout, in lower case: `roadmap` for `кщфвьфз`. `None` if the
/// text has letters of neither.
pub(crate) fn other(text: &str) -> Option<String> {
    let is_russian = |c: char| lower(c).any(|c| KEYS.iter().any(|(_, russian)| *russian == c));
    let swap: fn(char) -> Option<char> = if text.contains(is_russian) {
        |c| find(c, |(english, russian)| (russian, english))
    } else if text.contains(|c: char| c.is_ascii_alphabetic()) {
        |c| find(c, |keys| keys)
    } else {
        return None;
    };
    let swapped = text.chars().map(|c| swap(c).unwrap_or(c));
    Some(swapped.flat_map(char::to_lowercase).collect())
}

/// What the key writes that wrote `c`. `side` gives a pair with the layout of `c` first.
fn find(c: char, side: impl Fn((char, char)) -> (char, char)) -> Option<char> {
    let among = |c: char, keys: &[(char, char)]| {
        let mut keys = keys.iter().map(|key| side(*key));
        keys.find(|(from, _)| *from == c).map(|(_, to)| to)
    };
    among(c, &SHIFTED).or_else(|| among(lower(c).next()?, &KEYS))
}

fn lower(c: char) -> impl Iterator<Item = char> {
    c.to_lowercase()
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
            ("<b,kbjntrf", "библиотека"),
            ("a`~[{]};:'\"<,>.", "фёёххъъжжээббюю"),
            ("@ljv@ 7", "\"дом\" 7"),
            ("Эфттгфд кузщкеЭ", "\"annual report\""),
        ] {
            assert_eq!(other(typed).as_deref(), Some(meant));
        }
        for text in ["", "2026", "東京", "[]", "\"№"] {
            assert_eq!(other(text), None, "{text}");
        }
    }

    /// Every character that both layouts write, back and forth.
    #[test]
    fn each_key_leads_back_to_itself() {
        for (english, russian) in KEYS.into_iter().chain(SHIFTED) {
            assert_eq!(find(english, |keys| keys), Some(russian));
            assert_eq!(find(russian, |(a, b)| (b, a)), Some(english));
        }
    }
}
