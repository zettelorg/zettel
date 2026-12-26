//! Ties the analyzer's output to its version, because the output is stored in the index.

use std::sync::atomic::{AtomicUsize, Ordering};

use zettel_doc::search::{
    ANALYZER_VERSION, Block, BlockKind, LastWord, TitleKey, index_page, parse_query, title_key,
};

const TEXTS: &[&str] = &[
    "Running the quarterly REVIEWS, flies and happily organized meetings",
    "Don’t say Jon's O'Brien we'll l'avion",
    "wi-fi user_name getUserName HTTPServer to-do wiki.example.com",
    "192.168.1.20:8080 2026-12-25 2026/12/25 12:30 v2.14 1,000 3.14",
    "Crème brûlée Straße Ærøskøbing İstanbul Łódź Việt ﬁle Ｆｕｌｌ x² ½ co\u{AD}op",
    "Книги о путешествиях, ёлка и йод; їжак",
    "Οι φίλοι της οδού ΌΔΟΣ",
    "الكتاب مُحَمَّد أحمد يكتبون",
    "שָׁלוֹם हिन्दी में कहानी",
    "東京都の会議。ｶﾞｷﾞ ジョン・スミス 3月",
    "학교에서 만나요 \u{1112}\u{1161}\u{11AB}글",
    "ที่นี่\u{200B}ประเทศไทย ປະເທດລາວ ភាសាខ្មែរ မြန်မာ",
    "C++ & C# 🎉 — 100%",
];

const STEM_WORDS: &str = include_str!("golden/stem_words.txt");

/// FNV-1a, which gives the same number everywhere and always.
fn checksum(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The key of a title, or nothing if it has none.
fn key_text(title: &str) -> String {
    title_key(title)
        .map(TitleKey::into_string)
        .unwrap_or_default()
}

/// The keys of all characters, to notice changes in Unicode data, which also comes with new Rust
/// versions.
fn checksum_of_every_character() -> u64 {
    checksum(('\0'..=char::MAX).flat_map(|c| {
        let mut buffer = [0; 4];
        let key = key_text(c.encode_utf8(&mut buffer));
        key.into_bytes().into_iter().chain([0])
    }))
}

/// The words of one section of [`STEM_WORDS`].
fn stem_words(section: &str) -> Vec<String> {
    let list = |name: &str| -> Vec<&str> {
        section
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
            .map(|list| list.split(' ').collect())
            .unwrap_or_default()
    };
    let combine = |parts: [&[&str]; 3]| -> Vec<String> {
        let [first, second, third] = parts;
        let pairs = first
            .iter()
            .flat_map(|a| second.iter().map(move |b| format!("{a}{b}")));
        pairs
            .flat_map(|pair| third.iter().map(move |c| format!("{pair}{c}")))
            .collect()
    };
    let optional = |name: &str| [vec![""], list(name)].concat();
    let mut words = combine([&optional("prefixes"), &list("roots"), &optional("endings")]);
    words.extend(list("words").iter().map(|word| (*word).to_owned()));
    words.extend(combine([&[""], &list("endings"), &optional("inflections")]));
    words
}

/// One line for each script: how many words it has, and a checksum of how they are indexed.
fn stem_checksums() -> Vec<String> {
    let sections = STEM_WORDS.split("\n[").skip(1);
    sections
        .map(|section| {
            let name = section.lines().next().unwrap_or_default();
            let words = stem_words(section);
            // Small pages, to stay clear of all limits.
            let indexed = words.chunks(5_000).flat_map(|words| {
                let text = words.join(" ");
                let block = Block {
                    kind: BlockKind::Text,
                    text: &text,
                };
                let page = index_page("", [block]);
                page.tsvector.into_string().into_bytes()
            });
            format!(
                "stems [{name}\n  {} words, {:016x}\n",
                words.len(),
                checksum(indexed)
            )
        })
        .collect()
}

fn output() -> String {
    let mut out: Vec<String> = TEXTS
        .iter()
        .map(|text| {
            let block = |kind| Block { kind, text };
            let page = index_page(text, [block(BlockKind::Heading), block(BlockKind::Text)]);
            format!("{text}\n  {}\n  {}\n", key_text(text), page.tsvector)
        })
        .collect();
    let repeated = Block {
        kind: BlockKind::Text,
        text: &"again ".repeat(300),
    };
    let repeated = index_page("", [repeated]).tsvector;
    out.push(format!("repetition\n  {repeated}\n"));
    let checksum = checksum_of_every_character();
    out.extend(stem_checksums());
    out.push(format!("every character\n  {checksum:016x}\n"));
    out.concat()
}

#[test]
fn output_changes_only_with_the_version() {
    let version = ANALYZER_VERSION.get();
    let path = format!("{}/tests/golden/v{version}.txt", env!("CARGO_MANIFEST_DIR"));
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    let actual = output();
    assert!(
        actual == expected,
        "The analyzer's output is not what version {version} stands for. Pages indexed by it would \
         not be found reliably. Bump ANALYZER_VERSION, and save this as the file for the new \
         version (v{version}.txt is only right if that version was never released):\n{actual}"
    );
}

/// Any user could fill the log otherwise, since a panic hook runs even if the panic is caught.
#[test]
fn indexing_never_panics_not_even_quietly() {
    static PANICS: AtomicUsize = AtomicUsize::new(0);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {
        PANICS.fetch_add(1, Ordering::Relaxed);
    }));
    stem_checksums();
    // The Greek stemmer, which is not used, panics on these.
    for word in ["ισαισα", "ισαισε", "αβραινετε"] {
        index_page(word, []);
        let _ = parse_query(word, LastWord::Complete);
    }
    std::panic::set_hook(hook);
    assert_eq!(PANICS.load(Ordering::Relaxed), 0);
}
