//! What a comment says, as Markdown and back.

use proptest::option;
use proptest::prelude::*;
use proptest::sample::select;
use zettel_api::{CommentBody, DisplayName, PageTitle};
use zettel_doc::markdown::{NamedThere, Names, Reading, parse_as, remark, render_remark};

use crate::generate::{plain_line, words};
use crate::support::{page_id, user_id};

/// Whatever a page or a person can be called, and `None` for one that the reader may not see. What is no name is none.
fn called<T: TryFrom<String> + std::fmt::Debug>() -> impl Strategy<Value = Option<T>> {
    let odd = [
        "",
        "Plan [B](x) \\",
        "a   b \u{a0} c",
        "👩\u{200d}💻 💡",
        "@Ana",
        "[x]: y",
        "`a` *b* _c_",
        "<!-- -->",
        "Page",
    ];
    let name = prop_oneof![select(odd.to_vec()).prop_map(str::to_owned), words()];
    let name = option::weighted(0.9, name);
    name.prop_map(|name| name.and_then(|name| T::try_from(name).ok()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    /// Whoever sends back the Markdown of a comment that they have read changes nothing, whatever is called what in it.
    #[test]
    fn a_comment_comes_back_from_its_markdown(
        line in plain_line(),
        title in called::<PageTitle>(),
        person in called::<DisplayName>(),
    ) {
        let names = Names {
            pages: title.map(|title| (page_id(), title)).into_iter().collect(),
            people: person.map(|person| (user_id(), person)).into_iter().collect(),
        };
        // Not every line says something.
        let Ok(body) = CommentBody::try_from(line) else {
            return Ok(());
        };
        let markdown = render_remark(body.as_slice(), &names);
        // As a new comment, and as a change to the one that it is.
        for before in [&[], body.as_slice()] {
            let reading = Reading::Remark(NamedThere::of(before));
            let read = remark(parse_as(&markdown, &names, &reading).unwrap());
            let read = read.map_err(|error| TestCaseError::fail(format!("{error}: {markdown}")))?;
            let read = CommentBody::try_from(read).unwrap();
            prop_assert_eq!(&read, &body, "\n{}", markdown);
        }
    }
}
