//! Ties how a page is cut to its version, because what is made of the pieces is stored.

use zettel_meaning::{CUT_VERSION, Kind, Piece, cut_comment};

use crate::support::{body, pieces};

/// A title and a text for everything that decides where a cut is.
fn pages() -> Vec<(String, String)> {
    let page = |title: &str, text: String| (title.to_owned(), text);
    vec![
        page("Empty", String::new()),
        page(
            "Headings",
            "Above\n# First\nOne\n\nTwo\n# Second\n# Third\nThree".into(),
        ),
        page(
            "Paragraphs",
            "Twelve little words that are here to fill this one paragraph with something.\n"
                .repeat(25),
        ),
        page(
            "Sentences",
            "A sentence ends here. Does another one? Yes! Version 1.2 is out… ".repeat(30),
        ),
        page("Words", "words without any end ".repeat(100)),
        page("One word", "x".repeat(2_000)),
        page("Digits", "1234567 ".repeat(200)),
        page("Cells", "Mo\n7\n8:30\n".repeat(150)),
        page("ߒߞߏ", "ߒߞߏ ߟߊ߬ߓߊ߰ߕߏ ".repeat(80)),
        page("עִבְרִית", "בְּרֵאשִׁית בָּרָא אֱלֹהִים ".repeat(40)),
        page(
            "日本語",
            "東京都の会議は三月に開かれます。議事録はこちら！".repeat(40),
        ),
        page("ไทย", "ที่นี่ประเทศไทยกำลังทำงาน".repeat(50)),
        page("Emoji 🎉", "👩‍👩‍👧‍👦🇩🇪👍🏽".repeat(120)),
        page(
            "Русский",
            "Комитет согласился отложить ремонт сада до весны. ".repeat(40),
        ),
        page(
            "العربية",
            "وافقت اللجنة على تأجيل تجديد الحديقة ".repeat(40),
        ),
        page(
            &"A title that goes on and on. ".repeat(20),
            format!("# {}\nText", "A heading that does so too, ".repeat(20)),
        ),
    ]
}

fn show<K: Kind>(of: &str, piece: &Piece<'_, K>) -> String {
    let said = piece.said().to_string().replace('\n', "\n  ");
    format!("{of} {:?}\n  {said}\n", piece.hash())
}

#[test]
fn a_page_is_cut_as_its_version_says() {
    let mut actual = String::new();
    for (title, text) in pages() {
        let blocks = body(&text);
        actual.extend(
            pieces(&title, &blocks)
                .iter()
                .map(|piece| show("Text", piece)),
        );
        actual.extend(cut_comment("A comment", &text).map(|piece| show("Comment", &piece)));
    }
    let path = format!(
        "{}/tests/meaning/golden/v{CUT_VERSION}.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        actual == expected,
        "A page is not cut as version {CUT_VERSION} says. What was made of the pieces would be taken for new \
         ones. Bump CUT_VERSION, and save this as the file for the new version (v{CUT_VERSION}.txt is only right \
         if that version was never released):\n{actual}"
    );
}
