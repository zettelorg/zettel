//! The life of a tag, as three people see it who know of different pages. Somebody gives it one at a browser, at a
//! shell, and with an assistant.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{BlockColor, NewTag, PageId, PageList, Tag, TagEdit, TagId, TokenScope};
use zettel_e2e::{Assistant, Member, Speaks, Stage, Told, typed};
use zettel_test_support::shell::Shell;

use zettel_api::WorkspaceEvent::TagsChanged;

use crate::command_line::{json as answer_of, sign_in};
use crate::family::{Family, changed};

/// What the owner does it with.
enum Hand {
    Browser(Member),
    Shell(Shell),
    Assistant(Box<Assistant>),
}

/// Has an assistant call a tool. It is told what a person has to read before they say yes, and nothing happens
/// before that.
async fn with_a_yes(
    assistant: &Assistant,
    tool: &'static str,
    mut arguments: Value,
    says: &str,
) -> Result<Value> {
    let asked = assistant.call(tool, arguments.clone()).await?;
    let (argument, line) = asked.line().with_context(|| format!("{asked:?}"))?;
    ensure!(line == says, "{tool}: {line}");
    arguments[argument] = line.into();
    match assistant.call(tool, arguments).await? {
        Told::Done(done) => Ok(done),
        other @ (Told::Refused(_) | Told::Nothing(_)) => anyhow::bail!("{tool}: {other:?}"),
    }
}

impl Hand {
    async fn make(&self, name: &str) -> Result<TagId> {
        let color = BlockColor::Green;
        let tag: Tag = match self {
            Self::Browser(owner) => {
                let new = NewTag {
                    name: typed(name)?,
                    color,
                };
                owner.call("create_tag", &[]).body(&new).get().await?
            }
            Self::Shell(shell) => {
                let line = format!("tags create --name {name} --color green");
                answer_of(shell, &line).await?
            }
            Self::Assistant(assistant) => {
                let new = json!({ "name": name, "color": color });
                let says = "New tag. The name is seen by 4 people";
                let made = with_a_yes(assistant, "create_tag", new, says).await?;
                serde_json::from_value(made)?
            }
        };
        Ok(tag.id)
    }

    /// `says` is what a person reads who has an assistant do it, here and below.
    async fn put(&self, tag: TagId, page: PageId, says: &str) -> Result<()> {
        match self {
            Self::Browser(owner) => owner.call("tag_page", &[&page, &tag]).done().await?,
            Self::Shell(shell) => {
                let line = format!("tags tag-page {} {}", page.0, tag.0);
                shell.run(&line).await?.printed();
            }
            Self::Assistant(assistant) => {
                let what = json!({ "page_id": page, "tag_id": tag });
                with_a_yes(assistant, "tag_page", what, says).await?;
            }
        }
        Ok(())
    }

    async fn take_off(&self, tag: TagId, page: PageId, says: &str) -> Result<()> {
        match self {
            Self::Browser(owner) => owner.call("untag_page", &[&page, &tag]).done().await?,
            Self::Shell(shell) => {
                let line = format!("tags untag-page {} {}", page.0, tag.0);
                shell.run(&line).await?.printed();
            }
            Self::Assistant(assistant) => {
                let what = json!({ "page_id": page, "tag_id": tag });
                with_a_yes(assistant, "untag_page", what, says).await?;
            }
        }
        Ok(())
    }

    async fn rename(&self, tag: TagId, name: &str, says: &str) -> Result<()> {
        match self {
            Self::Browser(owner) => {
                let edit = TagEdit::Rename { name: typed(name)? };
                let rename = owner.call("change_tag", &[&tag]).body(&edit);
                rename.get::<Tag>().await?;
            }
            Self::Shell(shell) => {
                let line = format!("tags change {} --edit rename --name {name}", tag.0);
                answer_of::<Tag>(shell, &line).await?;
            }
            Self::Assistant(assistant) => {
                let edit = json!({ "edit": "rename", "name": name });
                let what = json!({ "tag_id": tag, "body": edit });
                with_a_yes(assistant, "change_tag", what, says).await?;
            }
        }
        Ok(())
    }

    async fn delete(&self, tag: TagId, says: &str) -> Result<()> {
        match self {
            Self::Browser(owner) => owner.call("delete_tag", &[&tag]).done().await?,
            Self::Shell(shell) => {
                // There is nobody at the terminal who could be asked.
                let line = format!("tags delete {}", tag.0);
                shell.run(&line).await?.failed(2);
                shell.run(&format!("{line} --yes")).await?.printed();
            }
            Self::Assistant(assistant) => {
                let what = json!({ "tag_id": tag });
                with_a_yes(assistant, "delete_tag", what, says).await?;
            }
        }
        Ok(())
    }
}

/// The names of the tags that each of the three gets to see.
async fn known(family: &Family, expected: [&[&str]; 3]) -> Result<()> {
    for (reader, expected) in family.readers.iter().zip(expected) {
        let tags: Vec<Tag> = reader.member.call("list_tags", &[]).get().await?;
        let names: Vec<_> = tags.iter().map(|tag| tag.name.as_str()).collect();
        ensure!(names == expected, "{names:?} instead of {expected:?}");
    }
    Ok(())
}

async fn from_beginning_to_end(stage: &Stage, hand: &Hand) -> Result<()> {
    let mut family = Family::of(stage).await?;
    // The guest can read the second one, and not even know of the first.
    let (budget, notes) = (stage.pages.child, stage.pages.extended);
    let tags = [TagsChanged];
    let to_members: [&[_]; 3] = [&tags, &tags, &[]];
    let to_all: [&[_]; 3] = [&tags, &tags, &tags];

    let tag = hand.make("Soup").await?;
    family.have_heard("made", to_members).await?;
    known(&family, [&["Soup"], &["Soup"], &[]]).await?;

    let says = "Put a tag on a page. Read by 4 people: Soup → General / Plan / Budget";
    hand.put(tag, budget, says).await?;
    let only = [changed(&[budget])];
    family.have_heard("hidden", [&only, &only, &[]]).await?;
    known(&family, [&["Soup"], &["Soup"], &[]]).await?;

    let to_notes = "Read by 5 people, 1 of them a guest: Soup → General / Plan / Notes for Gus";
    let says = format!("Put a tag on a page. {to_notes}");
    hand.put(tag, notes, &says).await?;
    let only = [changed(&[notes])];
    family.have_heard("shown", [&only, &only, &only]).await?;
    known(&family, [&["Soup"]; 3]).await?;
    for (reader, count) in family.readers.iter().zip([2, 2, 1]) {
        let pages = reader.member.call("list_tagged_pages", &[&tag]);
        let pages: PageList = pages.get().await?;
        assert_eq!(pages.pages.len(), count);
        let on_page = reader.member.call("list_tags_on_page", &[&notes]);
        assert_eq!(on_page.get::<Vec<TagId>>().await?, [tag]);
    }

    let says = "Rename a tag. The name is seen by 5 people, 1 of them a guest. Now: Soup";
    hand.rename(tag, "Broth", says).await?;
    family.have_heard("renamed", to_all).await?;
    known(&family, [&["Broth"]; 3]).await?;

    let to_notes = "Read by 5 people, 1 of them a guest: Broth → General / Plan / Notes for Gus";
    let says = format!("Take a tag off a page. {to_notes}");
    hand.take_off(tag, notes, &says).await?;
    family
        .have_heard("taken off", [&only, &only, &only])
        .await?;
    known(&family, [&["Broth"], &["Broth"], &[]]).await?;
    // It is no business of the guest any more.
    let says = "Rename a tag. The name is seen by 4 people. Now: Broth";
    hand.rename(tag, "Stew", says).await?;
    family.have_heard("in secret", to_members).await?;

    let to_notes = "Read by 5 people, 1 of them a guest: Stew → General / Plan / Notes for Gus";
    let says = format!("Put a tag on a page. {to_notes}");
    hand.put(tag, notes, &says).await?;
    family.have_heard("back", [&only, &only, &only]).await?;
    let says = "For good: a tag, which goes off 2 of the pages that you can see: Stew";
    hand.delete(tag, says).await?;
    let mut both = [budget, notes];
    both.sort_by_key(|page| page.0);
    let (both, one) = (
        [changed(&both), TagsChanged],
        [changed(&[notes]), TagsChanged],
    );
    family.have_heard("deleted", [&both, &both, &one]).await?;
    known(&family, [&[], &[], &[]]).await
}

#[tokio::test]
async fn three_people_hear_of_the_tags_that_they_can_see() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = &stage.world.a.owner;
    let browser = stage.member(owner)?;
    let token = browser.make_token("Claude", TokenScope::Admin).await?;
    let secret = token.secret.expose();
    let assistant = Assistant::connect(&stage.server.url(), secret, Speaks::Newest).await?;
    let shell = sign_in(&stage.server, &owner.email, "a").await?;
    for (name, hand) in [
        ("a browser", Hand::Browser(browser)),
        ("a shell", Hand::Shell(shell)),
        ("an assistant", Hand::Assistant(Box::new(assistant))),
    ] {
        let lived = from_beginning_to_end(&stage, &hand).await;
        lived.with_context(|| format!("with {name}"))?;
    }
    stage.end().await
}
