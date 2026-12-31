use anyhow::Result;
use zettel_test_support::fixtures::paragraph;

use super::*;
use crate::content::testing::Stage;

fn everywhere(old: &str, new: &str) -> Text {
    Text::Pieces(vec![Exchange {
        old: old.to_owned(),
        new: new.to_owned(),
        occurs: Occurs::Everywhere,
    }])
}

/// What counts is how often the page has the piece, and not how often it could.
#[tokio::test]
async fn a_word_that_is_there_a_few_times_is_changed_on_a_long_page() -> Result<()> {
    let stage = Stage::new().await?;
    let page = Writing::begin(&stage.state, &stage.scope, stage.pages.root).await?;
    let line = "many words ".repeat(1_000);
    let mut blocks = vec![paragraph(&line); 80];
    blocks.extend(vec![paragraph("Ask Bob"); 5]);
    page.append(blocks).await?;

    // Four signs, for each of which reading it takes hundreds of bytes: far too much if the page was full of them.
    let link = format!("[Bob](zettel:page/{})", stage.pages.child.0);
    let short = everywhere("Bob", &link);
    let full = Exchanged::Everywhere {
        places: 80 * line.len() / "Bob".len(),
        alike: 0,
    };
    assert!(is_too_much(&stage.state, short.takes(&[full])));
    let written = rewrite_page(&stage.state, &page, (short, Vec::new()), None).await?;
    let changed: Vec<_> = written.pieces.iter().map(|it| it.changed).collect();
    assert_eq!(changed, [5]);

    // Where it is there so often, the words about it say what can be done.
    let refused = {
        let text = (everywhere("words", &link), Vec::new());
        rewrite_page(&stage.state, &page, text, None).await
    };
    let error = crate::ApiError::from(refused.err().unwrap());
    assert_eq!(error.code(), ApiErrorCode::PayloadTooLarge);
    assert!(error.message().contains("leave out `all`"), "{error:?}");

    drop(page);
    stage.close().await
}

#[test]
fn as_much_memory_is_claimed_as_the_places_take() {
    let once = everywhere("a", "**b**").takes(&[]);
    let places = |places| [Exchanged::Everywhere { places, alike: 9 }];
    assert_eq!(everywhere("a", "**b**").takes(&places(1)), once);
    assert!(everywhere("a", "**b**").takes(&places(3)) > 2 * once);
    // What takes text away takes nothing more, however often.
    let none = everywhere("a", "");
    assert_eq!(none.takes(&places(1_000)), none.takes(&[]));
}
