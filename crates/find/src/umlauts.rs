//! German without its dots: `ae`, `oe` and `ue`, as people write them on a keyboard that has none.

/// The word with umlauts, which folded are `a`, `o` and `u`. `None` if it can have none: the `ue` of
/// "teuer", "bauen" and "Quelle" is no `ü`.
pub(crate) fn read(word: &str) -> Option<String> {
    let mut read = String::new();
    let mut before = None;
    for letter in word.chars() {
        let last = read.chars().next_back();
        let is_umlaut = letter == 'e'
            && match last {
                Some('a' | 'o') => true,
                Some('u') => !matches!(before, Some('a' | 'e' | 'o' | 'q')),
                Some(_) | None => false,
            };
        if !is_umlaut {
            before = last;
            read.push(letter);
        }
    }
    (read != word).then_some(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn umlauts_are_read_where_they_can_be() {
        for (typed, meant) in [
            ("plaetzchen", Some("platzchen")),
            ("kaesespaetzle", Some("kasespatzle")),
            ("steuererklaerung", Some("steuererklarung")),
            ("uebermut", Some("ubermut")),
            ("oel", Some("ol")),
            ("teuer", None),
            ("bauen", None),
            ("quelle", None),
            ("garten", None),
            ("e", None),
        ] {
            assert_eq!(read(typed).as_deref(), meant, "{typed}");
        }
    }
}
