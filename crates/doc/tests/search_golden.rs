//! Ties the analyzer's output to its version, because the output is stored in the index.

use zettel_doc::search::{ANALYZER_VERSION, Block, BlockKind, index_page, title_key};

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

/// The keys of all characters in one number (FNV-1a), to notice changes in Unicode data, which
/// also comes with new Rust versions.
fn checksum_of_every_character() -> u64 {
    let keys = ('\0'..=char::MAX).flat_map(|c| {
        let mut buffer = [0; 4];
        let key = title_key(c.encode_utf8(&mut buffer)).as_str().to_owned();
        key.into_bytes().into_iter().chain([0])
    });
    keys.fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn output() -> String {
    let mut out: Vec<String> = TEXTS
        .iter()
        .map(|text| {
            let block = |kind| Block { kind, text };
            let page = index_page(text, [block(BlockKind::Heading), block(BlockKind::Text)]);
            format!("{text}\n  {}\n  {}\n", title_key(text), page.tsvector)
        })
        .collect();
    let repeated = Block {
        kind: BlockKind::Text,
        text: &"again ".repeat(300),
    };
    let repeated = index_page("", [repeated]).tsvector;
    out.push(format!("repetition\n  {repeated}\n"));
    let checksum = checksum_of_every_character();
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
