//! Cuts a text into the words of the model.
//!
//! These are the rules that `tokenizer.json` names, and the ids are the same as those of the library that wrote it
//! (`tests/reference.jsonl` has some, and `scripts/dev/meaning-reference.py` compares any number of texts). A space is
//! written as `▁`, and each begins a word. A word is a row of characters first, and then neighbours are joined as long
//! as a joined pair is in the vocabulary, the pair with the lowest id first.
//!
//! There is one difference: a text cannot name a word that only steers the model, such as `<eos>`. It is read as the
//! five characters that it has.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::ops::Range;

use serde::Deserialize;

use super::graph::ROWS;

const BEGIN: u32 = 2;
const END: u32 = 1;
/// Stands for a space.
const SPACE: &str = "\u{2581}";
/// The longest word has 93 bytes, so what a model reads at once is always in the first 48 KiB of a text.
const MOST_BYTES: usize = 1 << 16;

/// As much of `tokenizer.json` as is needed.
#[derive(Deserialize)]
struct File {
    added_tokens: Vec<Added>,
    model: Vocabulary,
}

#[derive(Deserialize)]
struct Vocabulary {
    vocab: HashMap<String, u32>,
}

/// A word that is found before all others, wherever it stands: line ends in a row, HTML tags and the like.
#[derive(Debug, Deserialize)]
struct Added {
    content: String,
    id: u32,
    /// It only steers the model.
    special: bool,
}

/// The vocabulary.
#[derive(Debug)]
pub(crate) struct Words {
    /// All words, one after the other by their ids.
    text: Vec<u8>,
    /// Where each ends in there.
    ends: Vec<u32>,
    /// The ids by the alphabet of the words, without the special ones.
    sorted: Vec<u32>,
    /// The longest first.
    added: Vec<Added>,
    /// For a character that is in no word: the word for each byte.
    bytes: Vec<u32>,
}

impl Words {
    /// Reads `tokenizer.json`.
    pub(crate) fn read(file: &[u8]) -> Result<Self, String> {
        let file: File = serde_json::from_slice(file).map_err(|error| error.to_string())?;
        let words = Self::new(file).ok_or("its vocabulary has gaps")?;
        if u64::try_from(words.ends.len()) == Ok(ROWS) {
            Ok(words)
        } else {
            Err("its vocabulary has another size".to_owned())
        }
    }

    fn new(file: File) -> Option<Self> {
        let mut by_id: Vec<(u32, &str)> = Vec::with_capacity(file.model.vocab.len());
        by_id.extend(
            file.model
                .vocab
                .iter()
                .map(|(word, id)| (*id, word.as_str())),
        );
        by_id.sort_unstable();
        let mut words = Self {
            text: Vec::new(),
            ends: Vec::with_capacity(by_id.len()),
            sorted: Vec::with_capacity(by_id.len()),
            added: file.added_tokens,
            bytes: Vec::with_capacity(256),
        };
        let special = words.added.iter().filter(|added| added.special);
        let special: Vec<u32> = special.map(|added| added.id).collect();
        for (at, (id, word)) in (0..).zip(&by_id) {
            if *id != at {
                return None;
            }
            words.text.extend_from_slice(word.as_bytes());
            words.ends.push(u32::try_from(words.text.len()).ok()?);
            if !special.contains(id) {
                words.sorted.push(*id);
            }
        }
        words
            .added
            .retain(|added| !added.special && !added.content.is_empty());
        words
            .added
            .sort_by_key(|added| Reverse(added.content.len()));
        let mut sorted = std::mem::take(&mut words.sorted);
        sorted.sort_unstable_by(|a, b| words.word(*a).cmp(words.word(*b)));
        words.sorted = sorted;
        for byte in 0..=u8::MAX {
            // The tab stands there as itself, in the place of its byte.
            let named = words.find(format!("<0x{byte:02X}>").as_bytes());
            words.bytes.push(named.or_else(|| words.find(&[byte]))?);
        }
        Some(words)
    }

    fn word(&self, id: u32) -> &[u8] {
        let end = |id: usize| {
            self.ends
                .get(id)
                .copied()
                .and_then(|end| usize::try_from(end).ok())
        };
        let id = usize::try_from(id).unwrap_or(usize::MAX);
        let from = id.checked_sub(1).and_then(end).unwrap_or(0);
        let to = end(id).unwrap_or(from);
        self.text.get(from..to).unwrap_or_default()
    }

    fn find(&self, word: &[u8]) -> Option<u32> {
        let found = self.sorted.binary_search_by(|id| self.word(*id).cmp(word));
        found.ok().and_then(|at| self.sorted.get(at).copied())
    }

    /// The words of a text as the model gets them, `most` of them at most with the one that begins every text and the
    /// one that ends it.
    pub(crate) fn ids(&self, text: &str, most: usize) -> Vec<u32> {
        let mut rest = &text[..text.floor_char_boundary(MOST_BYTES)];
        let mut ids = vec![BEGIN];
        while !rest.is_empty() && ids.len() < most {
            let (at, added) = self.next_added(rest);
            self.add_plain(&rest[..at], most, &mut ids);
            rest = &rest[at..];
            if let Some(added) = added {
                ids.push(added.id);
                rest = &rest[added.content.len()..];
            }
        }
        ids.truncate(most.saturating_sub(1));
        ids.push(END);
        ids
    }

    /// Where the next of [`Self::added`] is, or the end.
    fn next_added(&self, text: &str) -> (usize, Option<&Added>) {
        let starts = text.char_indices().find_map(|(at, _)| {
            let mut added = self.added.iter();
            let found = added.find(|added| text[at..].starts_with(&added.content))?;
            Some((at, Some(found)))
        });
        starts.unwrap_or((text.len(), None))
    }

    fn add_plain(&self, text: &str, most: usize, ids: &mut Vec<u32>) {
        if text.is_empty() {
            return;
        }
        let mut text = text.replace(' ', SPACE);
        if !text.starts_with(SPACE) {
            text.insert_str(0, SPACE);
        }
        let mut from = 0;
        let begins = text.match_indices(SPACE).skip(1).map(|(at, _)| at);
        for to in begins.chain([text.len()]) {
            if ids.len() >= most {
                return;
            }
            Joining::of(self, &text[from..to]).add_ids(ids);
            from = to;
        }
    }
}

/// A word of a text that is being put together from its characters.
struct Joining<'a> {
    words: &'a Words,
    text: &'a str,
    parts: Vec<Part>,
    pairs: BinaryHeap<Reverse<Pair>>,
}

struct Part {
    /// Empty once it is joined to the one before.
    at: Range<usize>,
    before: Option<usize>,
    after: Option<usize>,
}

/// Two parts that are a word together. They are joined in this order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Pair {
    id: u32,
    /// Of two pairs that make the same word, the one with the longer first part.
    middle: Reverse<usize>,
    first: usize,
    from: usize,
    to: usize,
}

impl<'a> Joining<'a> {
    fn of(words: &'a Words, text: &'a str) -> Self {
        let count = text.chars().count();
        let parts = text.char_indices().enumerate().map(|(n, (at, c))| Part {
            at: at..at + c.len_utf8(),
            before: n.checked_sub(1),
            after: (n + 1 < count).then_some(n + 1),
        });
        let mut joining = Self {
            words,
            text,
            parts: parts.collect(),
            pairs: BinaryHeap::new(),
        };
        for first in 0..count {
            joining.look_at(first);
        }
        while let Some(Reverse(pair)) = joining.pairs.pop() {
            joining.join(&pair);
        }
        joining
    }

    /// Notes the pair that begins with a part, if it is a word.
    fn look_at(&mut self, first: usize) {
        let Some(part) = self.parts.get(first) else {
            return;
        };
        let Some(next) = part.after.and_then(|after| self.parts.get(after)) else {
            return;
        };
        let (from, middle, to) = (part.at.start, part.at.end, next.at.end);
        let word = self.text.as_bytes().get(from..to).unwrap_or_default();
        if let Some(id) = self.words.find(word) {
            self.pairs.push(Reverse(Pair {
                id,
                middle: Reverse(middle - from),
                first,
                from: middle,
                to,
            }));
        }
    }

    /// Joins a pair, unless one of the two is another part by now.
    fn join(&mut self, pair: &Pair) {
        let Some(second) = self.parts.get(pair.first).and_then(|first| {
            let second = first.after?;
            let still = first.at.end == pair.from && !first.at.is_empty();
            (still && self.parts.get(second)?.at.end == pair.to).then_some(second)
        }) else {
            return;
        };
        let gone = self.parts.get_mut(second).map(|part| {
            part.at.start = part.at.end;
            part.after
        });
        let after = gone.flatten();
        if let Some(next) = after.and_then(|after| self.parts.get_mut(after)) {
            next.before = Some(pair.first);
        }
        let Some(first) = self.parts.get_mut(pair.first) else {
            return;
        };
        first.at.end = pair.to;
        first.after = after;
        let before = first.before;
        self.look_at(pair.first);
        if let Some(before) = before {
            self.look_at(before);
        }
    }

    fn add_ids(&self, ids: &mut Vec<u32>) {
        for part in self.parts.iter().filter(|part| !part.at.is_empty()) {
            let word = self
                .text
                .as_bytes()
                .get(part.at.clone())
                .unwrap_or_default();
            match self.words.find(word) {
                Some(id) => ids.push(id),
                None => {
                    let bytes = word.iter().map(|byte| usize::from(*byte));
                    ids.extend(bytes.filter_map(|byte| self.words.bytes.get(byte)));
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::*;

    /// A vocabulary of the words that are named, after the bytes, `<pad>`, `<eos>`, `<bos>` and the line ends.
    pub(crate) fn words(more: &[&str]) -> Words {
        let bytes = (0..=255).map(|byte| format!("<0x{byte:02X}>"));
        let first = ["<pad>", "<eos>", "<bos>", "\n", "\n\n"].map(str::to_owned);
        let all = first.into_iter().chain(bytes);
        let all = all.chain(more.iter().map(|word| (*word).to_owned()));
        let vocab: HashMap<String, u32> = all.zip(0..).collect();
        let added = |content: &str| {
            let special = content.starts_with('<');
            json!({ "content": content, "id": vocab[content], "special": special })
        };
        let added = ["<pad>", "<eos>", "<bos>", "\n", "\n\n"].map(added);
        let file = json!({ "added_tokens": added, "model": { "vocab": vocab } });
        Words::new(serde_json::from_value(file).unwrap()).unwrap()
    }

    fn show(words: &Words, text: &str) -> Vec<String> {
        let ids = words.ids(text, 100);
        let word = |id: &u32| String::from_utf8(words.word(*id).to_vec()).unwrap();
        ids.iter().map(word).collect()
    }

    #[test]
    fn neighbours_are_joined_by_the_order_of_the_vocabulary() {
        let words = words(&["▁", "a", "b", "c", "ab", "bc", "▁a", "abc", "aa", "▁abc"]);
        let cases: [(&str, &[&str]); 6] = [
            ("abc", &["▁abc"]),
            // `ab` comes before `bc`, and `▁a` after both.
            ("abbc", &["▁", "ab", "bc"]),
            ("a a", &["▁a", "▁a"]),
            ("aaa", &["▁a", "aa"]),
            ("a\n\n\na", &["▁a", "\n\n", "\n", "▁a"]),
            ("aé", &["▁a", "<0xC3>", "<0xA9>"]),
        ];
        for (text, expected) in cases {
            let shown = show(&words, text);
            assert_eq!(shown[1..shown.len() - 1], *expected, "{text}");
        }
    }

    #[test]
    fn a_text_cannot_steer_the_model() {
        let words = words(&["▁", "<", "e", "o", "s", ">", "eo", "eos", "<eos"]);
        assert_eq!(show(&words, "<eos>"), ["<bos>", "▁", "<eos", ">", "<eos>"]);
    }

    #[test]
    fn a_text_is_as_long_as_the_model_reads_at_once() {
        let words = words(&["▁", "a", "▁a"]);
        for text in [
            "",
            "a",
            "a a a",
            &"a ".repeat(100_000),
            &"é".repeat(100_000),
        ] {
            for most in [2, 3, 5, 512] {
                let ids = words.ids(text, most);
                assert!(ids.len() <= most);
                assert_eq!((ids[0], ids[ids.len() - 1]), (BEGIN, END));
            }
        }
        assert_eq!(words.ids("", 512), [BEGIN, END]);
    }

    #[test]
    fn another_vocabulary_is_refused() {
        let gap = r#"{"added_tokens":[],"model":{"vocab":{"a":0,"b":2}}}"#;
        assert!(Words::read(gap.as_bytes()).unwrap_err().contains("gaps"));
        let bytes = (0..=255).map(|byte| (format!("<0x{byte:02X}>"), byte));
        let vocab: HashMap<String, u32> = bytes.collect();
        let small = json!({ "added_tokens": [], "model": { "vocab": vocab } });
        let refused = Words::read(small.to_string().as_bytes()).unwrap_err();
        assert!(refused.contains("another size"));
    }

    proptest! {
        #[test]
        fn no_letter_is_lost(text in "[abc é\n🎉]{0,60}") {
            let words = words(&["▁", "a", "b", "c", "ab", "bc", "▁a", "abc", "aa", "▁abc", "cab", "▁▁"]);
            let ids = words.ids(&text, 1_000);
            let mut read = Vec::new();
            for id in &ids[1..ids.len() - 1] {
                match words.bytes.iter().position(|byte| byte == id) {
                    Some(byte) => read.push(u8::try_from(byte).unwrap()),
                    None => read.extend(words.word(*id)),
                }
            }
            let read = String::from_utf8(read).unwrap().replace(SPACE, "");
            prop_assert_eq!(read, text.replace(' ', ""));
        }

        #[test]
        fn any_file_is_read_or_refused(file in prop::collection::vec(any::<u8>(), 0..200)) {
            prop_assert!(Words::read(&file).is_err());
        }
    }
}
