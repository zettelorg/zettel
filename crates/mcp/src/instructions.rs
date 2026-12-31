//! What a client tells its model about this server, before anything else: how to do things here. What Zettel is for and
//! what the token may do come first, because some clients cut the rest.

use zettel_api::TokenScope;
use zettel_tools::Caller;

const ABOUT: &str = "Zettel holds the notes of a person, a family or a team: pages in a tree, inside spaces. Use it to \
     find, read, write, organise, tag, share and comment on notes.";

const FINDING: &str = "\
Finding
- `search_pages` finds pages by words, tag, place, person or date, and names spaces that are called so. `get_page_tree` shows \
what is in a space or below a page, and without arguments all spaces with the pages at their top.
- Ids come from these answers. The address of a page does as well as its id.";

const WRITING: &str = "\
Writing
- Each change takes one call and happens at once.
- `create_page` takes title, place, text, tags and files together.
- `write_page`: `append` adds text at the end or under a heading, `exchange` replaces exact pieces of what `read_page` \
shows, `replace` rewrites the whole page. For a small change use `exchange`.
- To move, trash, restore or tag several pages, send all ids in one call.";

/// Only for a token that can do it.
const READERS: &str = "\
- Moving a page can change who reads it. `readers` in the answer says so: tell the person.";

const UNDO: &str = "\
Undo
- Answers say what was there before. Send `was` back to `change_page` or `move_pages`, `undo_version_id` to \
`restore_version`, and the ids that you put in the trash to `restore_pages`.";

const MARKDOWN: &str = "\
Markdown
- GitHub style: headings 1 to 3, lists, `- [ ]` to-dos, tables, code, `> [!NOTE]` callouts.
- Page: `[Title](zettel:page/<id>)`. Person: `[@Name](zettel:user/<id>)`. Image, alone in its paragraph: \
`![what it shows](zettel:file/<id>)`. Other file: `[name](zettel:file/<id>)`. \
Keep such links when you change a text.";

const ANSWERS: &str = "\
Answers
- Give the person the `url` of a page that you name.
- If `next` is not null, or `parts` is more than 1, there is more.
- An error says what to change: correct it and call again.
- `find_tools` finds everything else: versions, files, access, groups, notifications";

/// Behind that, for a token that knows of people: one for a space does not.
const PEOPLE: &str = ", and people, who are in `list_members`";

pub(crate) fn instructions(caller: &Caller) -> String {
    let people = match caller.reach {
        None => PEOPLE,
        Some(_) => "",
    };
    let answers = format!("{ANSWERS}{people}.");
    let writes = [WRITING, UNDO, MARKDOWN].map(str::to_owned);
    let [writing, undo, markdown] = writes;
    let parts = match caller.scope {
        TokenScope::Read => vec![FINDING.to_owned(), answers],
        TokenScope::Write => vec![FINDING.to_owned(), writing, undo, markdown, answers],
        TokenScope::Full | TokenScope::Admin => vec![
            FINDING.to_owned(),
            format!("{writing}\n{READERS}"),
            undo,
            markdown,
            answers,
        ],
    };
    format!("{ABOUT}\n{}\n\n{}", token(caller), parts.join("\n\n"))
}

/// The one line that is about this token.
fn token(caller: &Caller) -> String {
    let place = match caller.reach {
        None => "in the whole workspace, wherever its owner may",
        Some(_) => "in one space, without its restricted pages",
    };
    let may = match caller.scope {
        TokenScope::Read => {
            "read, and change nothing. To write, its owner makes another token that may"
        }
        TokenScope::Write => "read and write, but not share, and not delete for good",
        TokenScope::Full => "read, write, share and delete for good",
        TokenScope::Admin => {
            "read, write, share, delete for good, and manage people, groups and spaces"
        }
    };
    format!("This token works {place}. It may {may}.")
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use zettel_api::SpaceId;
    use zettel_tools::Tools;

    use super::*;
    use crate::finder::Finder;
    use crate::testing::{caller, catalog_of_the_api, is_as_committed};

    /// Some clients cut what is longer, and a model reads all of it in every conversation.
    const MOST: usize = 2000;

    #[test]
    fn they_are_short_and_say_first_what_the_token_may() {
        let tools = Tools::read(&catalog_of_the_api()).unwrap();
        let in_a_space = |scope| Caller {
            reach: Some(SpaceId::generate()),
            ..caller(scope)
        };
        let everywhere = TokenScope::ALL.iter().map(|scope| caller(*scope));
        let confined = [TokenScope::Read, TokenScope::Write].map(in_a_space);
        let mut all = String::new();
        for caller in everywhere.chain(confined) {
            let (text, reads) = (instructions(&caller), caller.scope == TokenScope::Read);
            let size = text.chars().count();
            assert!(size < MOST, "{size}");
            let is_everywhere = caller.reach.is_none();
            assert_eq!(text.contains("the whole workspace"), is_everywhere);
            assert_eq!(text.contains("one space"), !is_everywhere);
            assert!(text.find("This token").is_some_and(|at| at < 200));
            assert_eq!(text.contains("change nothing"), reads);
            for part in ["Writing\n", "Undo\n", "Markdown\n"] {
                assert_eq!(text.contains(part), !reads, "{part}");
            }
            assert_eq!(text.contains(READERS), caller.scope >= TokenScope::Full);
            let place = if is_everywhere {
                "the workspace"
            } else {
                "a space"
            };
            writeln!(
                all,
                "=== {}, {place}: {size} characters\n{text}\n",
                caller.scope.as_str()
            )
            .unwrap();
        }
        is_as_committed("instructions.txt", &all);
        // What looks like the name of a tool is one that this token has.
        let everywhere = TokenScope::ALL.iter().map(|scope| caller(*scope));
        for caller in everywhere.chain([TokenScope::Read, TokenScope::Write].map(in_a_space)) {
            for name in instructions(&caller).split('`').skip(1).step_by(2) {
                let is_a_name = name.contains('_')
                    && name.bytes().all(|it| it == b'_' || it.is_ascii_lowercase());
                if is_a_name && name != "undo_version_id" {
                    let is_known = tools.find(name).is_some_and(|tool| tool.is_for(&caller));
                    assert!(
                        is_known || Finder::named(name).is_some(),
                        "{name} is no tool"
                    );
                }
            }
        }
    }
}
