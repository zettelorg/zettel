//! The bytes of a note as text.

/// The text of a file in any encoding that notes have, and whether some of it could not be read. Nearly all are UTF-8.
/// Editors on Windows have written UTF-16, with a mark at its beginning, and the letters of Western Europe in one byte each.
pub(super) fn decoded(bytes: Vec<u8>) -> (String, bool) {
    if let Some(rest) = bytes.strip_prefix(b"\xef\xbb\xbf") {
        return utf8_or_western(rest.to_vec());
    }
    let pairs = |rest: &[u8], of: fn([u8; 2]) -> u16| {
        let (pairs, odd) = rest.as_chunks::<2>();
        let text: String = char::decode_utf16(pairs.iter().copied().map(of))
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        let is_damaged = !odd.is_empty() || text.contains(char::REPLACEMENT_CHARACTER);
        (text, is_damaged)
    };
    if let Some(rest) = bytes.strip_prefix(b"\xff\xfe") {
        return pairs(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xfe\xff") {
        return pairs(rest, u16::from_be_bytes);
    }
    utf8_or_western(bytes)
}

fn utf8_or_western(bytes: Vec<u8>) -> (String, bool) {
    match String::from_utf8(bytes) {
        Ok(text) => (text, false),
        Err(other) => {
            let bytes = other.into_bytes();
            let odd = String::from_utf8_lossy(&bytes);
            // A few bad bytes in a text that has good ones beyond ASCII are damage. Without any, it is another encoding.
            let has_good = odd
                .chars()
                .any(|c| !c.is_ascii() && c != char::REPLACEMENT_CHARACTER);
            match has_good {
                true => (odd.into_owned(), true),
                false => (bytes.iter().map(|byte| western(*byte)).collect(), false),
            }
        }
    }
}

/// A byte of Windows-1252, which has a few more signs than Latin-1.
fn western(byte: u8) -> char {
    const FURTHER: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    let further = byte
        .checked_sub(0x80)
        .and_then(|at| FURTHER.get(usize::from(at)));
    further.copied().unwrap_or_else(|| char::from(byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_read_in_the_encoding_that_it_has() {
        let of = |bytes: &[u8]| decoded(bytes.to_vec());
        assert_eq!(of("Café 🍲".as_bytes()), ("Café 🍲".to_owned(), false));
        assert_eq!(of(b"\xef\xbb\xbfa"), ("a".to_owned(), false));
        assert_eq!(of(b"\xff\xfeC\0a\0f\0\xe9\0"), ("Café".to_owned(), false));
        assert_eq!(of(b"\xfe\xff\0C\0a\0f\0\xe9"), ("Café".to_owned(), false));
        assert_eq!(
            of(b"Caf\xe9 \x80 5 \x96 6"),
            ("Café € 5 – 6".to_owned(), false)
        );
        // Somebody has cut it, or a disk has.
        assert_eq!(
            of("é".repeat(2).as_bytes().get(..3).unwrap_or_default()),
            ("é\u{fffd}".to_owned(), true)
        );
        assert_eq!(of(b"\xff\xfea"), (String::new(), true));
    }
}
