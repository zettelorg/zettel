use super::*;

fn tokens(text: &str) -> impl Iterator<Item = Token> {
    groups(text).flat_map(|group| group.tokens)
}

fn texts(text: &str) -> Vec<String> {
    tokens(text).map(|token| token.text).collect()
}

/// The compounds of `text`, in one word.
fn joined(text: &str) -> Vec<String> {
    groups(text)
        .filter_map(|group| group.joined)
        .map(|joined| joined.text)
        .collect()
}

#[test]
fn splits_words_and_compounds() {
    assert_eq!(
        texts("Read example.com/user_name, v2 (3.14)!"),
        ["read", "example", "com", "user", "name", "v2", "3", "14"]
    );
    assert!(texts(" \t\n--- … • → \u{301}").is_empty());
}

#[test]
fn applies_contractions() {
    assert_eq!(
        texts("Don’t we'll Jon's CAN'T"),
        ["dont", "we", "jon", "cant"]
    );
    assert_eq!(
        texts("l'avion O'Brien it' 'quoted'"),
        ["l", "avion", "o", "brien", "it", "quoted"]
    );
    assert_eq!(texts("п'ять"), ["п", "ять"]);
}

#[test]
fn pairs_unspaced_scripts() {
    assert_eq!(texts("東京都"), ["東京", "京都", "都"]);
    assert_eq!(texts("東京 都"), ["東京", "京", "都"]);
    assert_eq!(texts("学校에서"), ["学校", "校에", "에서", "서"]);
    assert_eq!(
        texts("ジョン・スミス"),
        ["ジョ", "ョン", "ン", "スミ", "ミス", "ス"]
    );
    // The vowel sign belongs to the first character.
    assert_eq!(texts("ที่นี่"), ["ที่นี่", "นี่"]);
}

#[test]
fn separates_scripts_within_a_run() {
    assert_eq!(texts("iPhone15を3月"), ["iphone15", "を", "3", "月"]);
}

#[test]
fn ranges_point_into_the_original() {
    let text = "¡Ça, Ｔｏｋｙｏ ｶﾞｷ!";
    let found: Vec<_> = tokens(text)
        .map(|token| (token.text, &text[token.range]))
        .collect();
    assert_eq!(
        found,
        [
            ("ca".to_owned(), "Ça"),
            ("tokyo".to_owned(), "Ｔｏｋｙｏ"),
            ("ガキ".to_owned(), "ｶﾞｷ"),
            ("キ".to_owned(), "ｷ"),
        ]
    );
}

#[test]
fn cuts_long_words_at_a_character() {
    assert_eq!(texts(&"x".repeat(5000)), ["x".repeat(MAX_WORD_BYTES)]);
    assert_eq!(texts(&"й".repeat(5000)), ["й".repeat(MAX_WORD_BYTES / 2)]);
}

#[test]
fn joins_compounds() {
    assert_eq!(
        joined("user_name wi-fi wiki.example.com to-do a . b c--d end. Next"),
        ["username", "wifi", "wikiexamplecom", "todo"]
    );
}

#[test]
fn keeps_numbers_in_compounds_apart() {
    assert_eq!(
        joined("192.168.1.20 192.168.12.0 2026-12-25 2026/12/25 v2.14 12:30"),
        [
            "192.168.1.20",
            "192.168.12.0",
            "2026.12.25",
            "2026.12.25",
            "v2.14",
            "12.30"
        ]
    );
}

#[test]
fn finds_hosts_and_addresses_inside_longer_references() {
    assert_eq!(
        joined("https://wiki.example.com/a/b jon@mail.example.com:993 10.0.0.1:80 10.0.0.0/24"),
        ["wikiexamplecom", "mailexamplecom", "10.0.0.1", "10.0.0.0"]
    );
}

#[test]
fn splits_camel_case_names() {
    let parts = |text: &str| -> Vec<String> { tokens(text).flat_map(|t| t.parts).collect() };
    assert_eq!(parts("getUserName"), ["get", "user", "name"]);
    assert_eq!(parts("HTTPServer iPhone"), ["http", "server", "phone"]);
    assert!(parts("Word UPPER lower v2Beta").is_empty());
}

#[test]
fn ignores_zero_width_spaces_only_in_unspaced_scripts() {
    assert_eq!(texts("東\u{200B}京"), ["東京", "京"]);
    assert_eq!(texts("one\u{200B}two"), ["one", "two"]);
}

#[test]
fn an_emoji_is_a_word_of_its_own() {
    assert_eq!(texts("🎄Party❤️ 🎉🎉"), ["🎄", "party", "❤", "🎉", "🎉"]);
    assert_eq!(texts("👍🏽 👍 🇩🇪"), ["👍", "👍", "🇩🇪"]);
    assert!(joined("🎄-party 1.🎉").is_empty());
}

#[test]
fn a_character_keeps_its_marks() {
    // Thai: tone and vowel signs above, below and after the letter, and the vowels before one.
    let words = ["น\u{E49}\u{E4D}\u{E32}ใ", "ใจ", "จ"];
    assert_eq!(texts("น้ำใจ"), words);
    assert_eq!(texts("เที่ยว"), ["เที่", "ที่ย", "ยว", "ว"]);
    // Korean: syllables, the same letter by letter, and with a final added to a syllable.
    assert_eq!(texts("한글"), ["한글", "글"]);
    assert_eq!(
        texts("\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}"),
        ["한글", "글"]
    );
    assert_eq!(texts("\u{D558}\u{11AB}글"), ["한글", "글"]);
    // Khmer and Burmese stack letters, Japanese voices them.
    assert_eq!(texts("ខ្មែរ"), ["ខ្មែរ", "រ"]);
    assert_eq!(texts("ｶﾞｷﾞ"), ["ガギ", "ギ"]);
}
