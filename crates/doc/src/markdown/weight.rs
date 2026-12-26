//! What it takes to read Markdown.

/// For each character that can begin or end something, with the text beside it. The parser makes a tree of all of
/// the text before it says anything, and a test measures how large.
const PER_SIGN: usize = 360;

/// The memory that [`parse()`](super::parse()) takes for a while. It can be a hundred times the length of the
/// text, so ask before you read what somebody has sent.
#[must_use]
pub fn weigh_markdown(markdown: &str) -> usize {
    let bytes = markdown.as_bytes();
    let mut signs = 0;
    let mut before = b'\n';
    for (index, byte) in bytes.iter().enumerate() {
        let is_sign = match byte {
            b'\n' | b'*' | b'[' | b']' | b'(' | b'`' | b'<' | b'>' | b'~' | b'\\' | b'!' | b'&'
            | b'|' | b'$' | b':' | b'^' => true,
            // Names in programs are full of them, and there they mean nothing.
            b'_' => {
                let after = bytes.get(index + 1).copied().unwrap_or(b'\n');
                !(before.is_ascii_alphanumeric() && after.is_ascii_alphanumeric())
            }
            _ => false,
        };
        signs += usize::from(is_sign);
        before = *byte;
    }
    3 * markdown.len() + signs * PER_SIGN
}
