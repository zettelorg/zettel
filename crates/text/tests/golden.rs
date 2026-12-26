//! Ties the analyzer's output to its version, because the output is stored in the index.

use std::sync::atomic::{AtomicUsize, Ordering};

use zettel_text::{ANALYZER_VERSION, LastWord, PageToken, page_tokens, parse_query, title_words};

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

/// The words of a title, and in brackets its compounds in one word.
fn show_title(title: &str) -> String {
    let title = title_words(title);
    let words = title.words.iter().map(|word| word.text().to_owned());
    let joined = title
        .joined
        .iter()
        .map(|joined| format!("[{}]", joined.text));
    words.chain(joined).collect::<Vec<_>>().join(" ")
}

/// What is indexed for a page of this title alone: each position, and what is there.
fn show_tokens(title: &str) -> String {
    let tokens = page_tokens(title, [], []).collect::<Vec<_>>();
    let positions = tokens.chunk_by(|a, b| a.position == b.position);
    let show = |tokens: &[PageToken]| {
        let lexemes: Vec<_> = tokens.iter().map(|token| token.lexeme.as_str()).collect();
        format!("{}:{}", tokens[0].position, lexemes.join(","))
    };
    positions.map(show).collect::<Vec<_>>().join(" ")
}

/// The words of all characters, to notice changes in Unicode data, which also comes with new Rust
/// versions.
fn checksum_of_every_character() -> u64 {
    checksum(('\0'..=char::MAX).flat_map(|c| {
        let mut buffer = [0; 4];
        let words = title_words(c.encode_utf8(&mut buffer)).words;
        let bytes = words.iter().flat_map(|word| word.text().bytes());
        bytes.chain([0]).collect::<Vec<_>>()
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
            let indexed = show_tokens(&words.join(" "));
            format!(
                "stems [{name}\n  {} words, {:016x}\n",
                words.len(),
                checksum(indexed.into_bytes())
            )
        })
        .collect()
}

fn output() -> String {
    let mut out: Vec<String> = TEXTS
        .iter()
        .map(|text| format!("{text}\n  {}\n  {}\n", show_title(text), show_tokens(text)))
        .collect();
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
        let _ = page_tokens(word, [], []).count();
        let _ = parse_query(word, LastWord::Complete);
    }
    std::panic::set_hook(hook);
    assert_eq!(PANICS.load(Ordering::Relaxed), 0);
}
