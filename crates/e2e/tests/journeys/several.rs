//! Somebody tidies up: several pages are made with a tag, tagged, moved, thrown away and brought back, each with one
//! request. At a shell, and with an assistant.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::{MovedPages, PageId, TagList, TaggedPages, TokenScope, TrashedPages};
use zettel_e2e::{Assistant, Member, Speaks, Stage, Told};
use zettel_test_support::shell::Shell;

use crate::command_line::{json as answer_of, sign_in};

/// What it is done with.
enum Hand {
    Shell(Shell),
    Assistant(Box<Assistant>),
}

impl Hand {
    /// Runs the command, or calls the tool with these arguments.
    async fn does(&self, line: &str, (tool, arguments): (&'static str, Value)) -> Result<Value> {
        let assistant = match self {
            Self::Shell(shell) => return answer_of(shell, line).await,
            Self::Assistant(assistant) => assistant,
        };
        match assistant.call(tool, arguments).await? {
            Told::Done(done) => Ok(done),
            other @ (Told::Refused(_) | Told::Nothing(_)) => anyhow::bail!("{tool}: {other:?}"),
        }
    }
}

async fn titles_in(member: &Member, parent: PageId) -> Result<Vec<String>> {
    let tree = member.tree().await?;
    let parent = zettel_api::Placement::Child { parent_id: parent };
    let mut inside: Vec<_> = tree.iter().filter(|it| it.placement() == parent).collect();
    inside.sort_by(|one, other| one.sort_key.cmp(&other.sort_key));
    let titles = inside.iter().map(|page| page.title.as_str().to_owned());
    Ok(titles.collect())
}

async fn tidies_up(stage: &Stage, hand: &Hand, tag: &str) -> Result<()> {
    let owner = stage.member(&stage.world.a.owner)?;
    let team = stage.pages.team.id;
    let mut made = Vec::new();
    for title in ["Folder", "One", "Two"] {
        let line = format!(
            "pages create --title {title} --space-id {} --tags {tag}",
            team.0
        );
        let new = json!({ "title": title, "space_id": team, "tags": [tag] });
        // A model gets the path of a page as names, so the two answers are not of one type.
        let page = hand.does(&line, ("create_page", new)).await?;
        made.push(serde_json::from_value::<PageId>(page["id"].clone())?);
    }
    let [folder, one, two] = made[..] else {
        anyhow::bail!("not three pages");
    };
    let both = [two, one];
    let ids = format!("--page-ids {} --page-ids {}", two.0, one.0);

    let line = format!(
        "pages move-several {ids} --parent-page-id {} --yes",
        folder.0
    );
    let to_folder = json!({ "page_ids": both, "parent_page_id": folder });
    let moved = hand.does(&line, ("move_pages", to_folder.clone())).await?;
    let moved: MovedPages = serde_json::from_value(moved)?;
    assert_eq!(moved.now[0].pages.len(), 2);
    assert_eq!(titles_in(&owner, folder).await?, ["Two", "One"]);
    // They stood together, so they go back together, with what the answer says and nothing else. And in again.
    let [was] = moved.was.as_slice() else {
        anyhow::bail!("not one place: {:?}", moved.was);
    };
    assert_eq!(was.page_ids, [one, two]);
    let after = was.after_page_id.context("the folder was before them")?;
    let back = format!(
        "pages move-several --page-ids {} --page-ids {} --space-id {} --after-page-id {} --yes",
        one.0, two.0, team.0, after.0
    );
    let to = serde_json::to_value(was)?;
    hand.does(&back, ("move_pages", to)).await?;
    assert_eq!(titles_in(&owner, folder).await?, Vec::<String>::new());
    hand.does(&line, ("move_pages", to_folder)).await?;
    assert_eq!(titles_in(&owner, folder).await?, ["Two", "One"]);

    let line = format!("tags tag-pages {ids} --add soup --remove {tag}");
    let change = json!({ "page_ids": both, "add": ["soup"], "remove": [tag] });
    let tagged = hand.does(&line, ("tag_pages", change)).await?;
    let tagged: TaggedPages = serde_json::from_value(tagged)?;
    assert!(tagged.pages.iter().all(|page| page.tags.len() == 1));
    let on_page = owner
        .call("list_tags_on_page", &[&one])
        .get::<TagList>()
        .await?
        .items;
    assert_eq!(on_page.len(), 1);

    // The folder takes the others along, and one of them is named all the same.
    let ids = format!("--page-ids {} --page-ids {}", one.0, folder.0);
    let several = json!({ "page_ids": [one, folder] });
    let line = format!("pages trash-several {ids}");
    let trashed = hand.does(&line, ("trash_pages", several.clone())).await?;
    let trashed: TrashedPages = serde_json::from_value(trashed)?;
    assert_eq!(trashed.went_along, [one]);
    assert!(titles_in(&owner, folder).await?.is_empty());
    let line = format!("pages restore-several {ids}");
    let back = hand.does(&line, ("restore_pages", several)).await?;
    let back: MovedPages = serde_json::from_value(back)?;
    assert_eq!(back.went_along, [one]);
    assert_eq!(titles_in(&owner, folder).await?, ["Two", "One"]);
    Ok(())
}

#[tokio::test]
async fn several_pages_take_one_request() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = &stage.world.a.owner;
    let browser = stage.member(owner)?;
    let token = browser.make_token("Claude", TokenScope::Write).await?;
    let secret = token.secret.expose();
    let assistant = Assistant::connect(&stage.server.url(), secret, Speaks::Newest).await?;
    let shell = sign_in(&stage.server, &owner.email, "a").await?;
    for (tag, hand) in [
        ("shell", Hand::Shell(shell)),
        ("assistant", Hand::Assistant(Box::new(assistant))),
    ] {
        let tidied = tidies_up(&stage, &hand, tag).await;
        tidied.with_context(|| format!("with the {tag}"))?;
    }
    stage.end().await
}
