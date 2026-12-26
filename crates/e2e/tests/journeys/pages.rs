//! The life of a few pages, as three people see it: over HTTP, and on the sockets that they have open.

use anyhow::Result;
use zettel_api::{
    AccessChangeConsent, AccessLevel, ApiErrorCode, GrantChange, Grantee, MovePage, NewSpace, Page,
    PageEdit, PageId, PageOrder, ParentRef, RestorePage, RestrictKeep, RestrictPage, SetGrant,
    Space, TrashPart, UpdateWorkspace, WorkspaceEvent, WorkspaceSummary,
};
use zettel_e2e::{CallError, Member, Stage, refused, typed};
use zettel_test_support::socket::{Client, Heard};

use WorkspaceEvent::{AccessChanged, SpacesChanged};

/// One of the three, with the page open.
struct Reader {
    name: &'static str,
    member: Member,
    socket: Client,
}

impl Reader {
    async fn new(name: &'static str, member: Member) -> Result<Self> {
        let socket = member.listen().await?;
        Ok(Self {
            name,
            member,
            socket,
        })
    }

    /// Everything they heard before the workspace got another name.
    async fn heard(&mut self) -> Result<Vec<WorkspaceEvent>> {
        let mut all = Vec::new();
        loop {
            match self.socket.next().await? {
                Heard::Event(WorkspaceEvent::WorkspaceChanged) => return Ok(all),
                Heard::Event(event) => all.push(event),
                ended @ (Heard::Closed(_) | Heard::Lost) => anyhow::bail!("{ended:?}"),
            }
        }
    }
}

/// The owner, a member and a guest of a workspace.
struct Family {
    readers: [Reader; 3],
}

impl Family {
    fn owner(&self) -> &Member {
        &self.readers[0].member
    }

    /// What each of the three has heard of since the last time, and the titles of the pages that each can
    /// see now, those that were there before all this left out.
    ///
    /// Nobody can tell from silence that nothing will come. So the owner gives the workspace another name,
    /// which everybody is told, and whatever was said before is all there is. Call it after every single
    /// change: two that come close together may be told as one.
    async fn expect(
        &mut self,
        what: &str,
        heard: [&[WorkspaceEvent]; 3],
        titles: [&[&str]; 3],
    ) -> Result<()> {
        let name = UpdateWorkspace { name: typed(what)? };
        let rename = self.owner().call("rename_workspace", &[]).body(&name);
        rename.get::<WorkspaceSummary>().await?;
        for ((reader, heard), titles) in self.readers.iter_mut().zip(heard).zip(titles) {
            assert_eq!(reader.heard().await?, heard, "{what}: {}", reader.name);
            assert_eq!(new_titles(&reader.member).await?, titles, "{what}");
        }
        Ok(())
    }
}

/// The pages of this test begin with a letter that no other has.
async fn new_titles(member: &Member) -> Result<Vec<String>, CallError> {
    let mut titles = member.titles().await?;
    titles.retain(|title| title.starts_with("Z "));
    Ok(titles)
}

fn changed(pages: &[PageId]) -> WorkspaceEvent {
    let mut page_ids = pages.to_vec();
    page_ids.sort_by_key(|page| page.0);
    WorkspaceEvent::PagesChanged { page_ids }
}

fn removed(pages: &[PageId]) -> WorkspaceEvent {
    let mut page_ids = pages.to_vec();
    page_ids.sort_by_key(|page| page.0);
    WorkspaceEvent::PagesRemoved { page_ids }
}

async fn rename(member: &Member, page: PageId, title: &str) -> Result<(), CallError> {
    let title = typed(title)?;
    let edit = PageEdit::SetTitle {
        title,
        expected: None,
    };
    let call = member.call("change_page", &[&page]).body(&edit);
    call.get::<Page>().await?;
    Ok(())
}

#[tokio::test]
async fn three_people_hear_of_exactly_what_they_can_see() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let mut family = Family {
        readers: [
            Reader::new("owner", stage.member(&a.owner)?).await?,
            Reader::new("member", stage.member(&a.member)?).await?,
            Reader::new("guest", stage.member(&a.guest)?).await?,
        ],
    };
    let owner = stage.member(&a.owner)?;
    let member = stage.member(&a.member)?;
    let guest = stage.member(&a.guest)?;

    let kitchen = NewSpace {
        name: typed("Kitchen")?,
        icon: None,
        everyone: Some(AccessLevel::Edit),
    };
    let kitchen: Space = owner.call("create_space", &[]).body(&kitchen).get().await?;
    let new_space = [AccessChanged, SpacesChanged];
    let nobody: [&[&str]; 3] = [&[], &[], &[]];
    let heard: [&[_]; 3] = [&new_space, &new_space, &[]];
    family.expect("a space", heard, nobody).await?;

    // A tree: "Everyone" is the members, and not the guest.
    let top = ParentRef::Space {
        space_id: kitchen.id,
    };
    let recipes = owner.write_page(top, "Z recipes").await?;
    let new = [changed(&[recipes])];
    let (heard, seen): ([&[_]; 3], &[&str]) = ([&new, &new, &[]], &["Z recipes"]);
    family.expect("a page", heard, [seen, seen, &[]]).await?;
    let below_recipes = ParentRef::Page { page_id: recipes };
    let soup = member.write_page(below_recipes, "Z soup").await?;
    let new = [changed(&[soup])];
    let (heard, seen): ([&[_]; 3], &[&str]) = ([&new, &new, &[]], &["Z recipes", "Z soup"]);
    family.expect("below it", heard, [seen, seen, &[]]).await?;
    let below_soup = ParentRef::Page { page_id: soup };
    let broth = member.write_page(below_soup, "Z broth").await?;
    let new = [changed(&[broth])];
    let all: &[&str] = &["Z broth", "Z recipes", "Z soup"];
    let soups: &[&str] = &["Z broth", "Z soup"];
    let heard: [&[_]; 3] = [&new, &new, &[]];
    family.expect("and below", heard, [all, all, &[]]).await?;

    // The guest is let in half way down, and sees nothing of what is above.
    let to_guest = Grantee::User {
        user_id: a.guest.id,
    };
    owner.share(soup, to_guest, AccessLevel::Edit).await?;
    let shared = [changed(&[soup, broth]), AccessChanged];
    let heard = [&shared[..], &shared[..], &shared[..]];
    family.expect("shared", heard, [all, all, soups]).await?;

    rename(&guest, broth, "Z stock").await?;
    let edited = [changed(&[broth])];
    let heard = [&edited[..], &edited[..], &edited[..]];
    let all: &[&str] = &["Z recipes", "Z soup", "Z stock"];
    let soups: &[&str] = &["Z soup", "Z stock"];
    family.expect("renamed", heard, [all, all, soups]).await?;
    rename(&owner, recipes, "Z cookbook").await?;
    let edited = [changed(&[recipes])];
    let all: &[&str] = &["Z cookbook", "Z soup", "Z stock"];
    let heard = [&edited[..], &edited[..], &[]];
    family.expect("above", heard, [all, all, soups]).await?;

    // Soup moves out from under the cookbook, with what is below it.
    let up = MovePage {
        parent: top,
        order: PageOrder::First,
        access_change: AccessChangeConsent::Ask,
    };
    let moved: Page = owner.call("move_page", &[&soup]).body(&up).get().await?;
    assert_eq!(moved.node.space_id, Some(kitchen.id));
    let edited = [changed(&[soup])];
    let heard = [&edited[..], &edited[..], &edited[..]];
    family.expect("moved", heard, [all, all, soups]).await?;

    // The owner keeps it for herself. Whoever loses it is told so, and hears no more of it.
    let restrict = RestrictPage {
        keep: RestrictKeep::OnlyMe,
    };
    let restrict = owner.call("restrict_page", &[&soup]).body(&restrict);
    restrict.done().await?;
    let heard: [&[_]; 3] = [&[], &[AccessChanged], &[AccessChanged]];
    let rest: &[&str] = &["Z cookbook"];
    family.expect("restricted", heard, [all, rest, &[]]).await?;
    rename(&owner, broth, "Z secret").await?;
    let edited = [changed(&[broth])];
    let hers: &[&str] = &["Z cookbook", "Z secret", "Z soup"];
    let heard: [&[_]; 3] = [&edited, &[], &[]];
    family.expect("in secret", heard, [hers, rest, &[]]).await?;
    for reader in [&member, &guest] {
        let hidden = reader.call("get_page", &[&soup]).get::<Page>().await;
        assert_eq!(refused(hidden)?, ApiErrorCode::NotFound);
    }

    let open = owner.call("inherit_page_access", &[&soup]);
    open.done().await?;
    // For the member they are pages like any other in the space now.
    let heard: [&[_]; 3] = [&shared, &shared[..1], &[]];
    family
        .expect("open again", heard, [hers, hers, &[]])
        .await?;
    owner.share(soup, to_guest, AccessLevel::View).await?;
    let heard = [&shared[..], &shared[..], &shared[..]];
    let soups: &[&str] = &["Z secret", "Z soup"];
    family.expect("a guest", heard, [hers, hers, soups]).await?;

    // Into the trash and back, together with what is below it.
    let trash = member.call("trash_page", &[&soup]);
    trash.done().await?;
    let gone = [removed(&[soup, broth])];
    let heard = [&gone[..], &gone[..], &gone[..]];
    family
        .expect("in the trash", heard, [rest, rest, &[]])
        .await?;
    let trashed: TrashPart = member.call("list_trashed_pages", &[]).get().await?;
    assert!(trashed.pages.iter().any(|page| page.id == soup));
    let back = member.call("restore_page", &[&soup]);
    let back = back.body(&RestorePage::Original);
    back.get::<Page>().await?;
    let back = &shared[..1];
    let heard = [back, back, back];
    family
        .expect("restored", heard, [hers, hers, soups])
        .await?;

    // Only what is in the trash can be deleted, and then it is gone for its owner as well.
    let delete = || owner.call("delete_page", &[&soup]);
    assert_eq!(refused(delete().done().await)?, ApiErrorCode::Conflict);
    owner.call("trash_page", &[&soup]).done().await?;
    let heard = [&gone[..], &gone[..], &gone[..]];
    family.expect("trashed", heard, [rest, rest, &[]]).await?;
    // It leaves the trash of everybody who saw it there.
    delete().done().await?;
    family.expect("deleted", heard, [rest, rest, &[]]).await?;
    let left: TrashPart = owner.call("list_trashed_pages", &[]).get().await?;
    assert!(left.pages.iter().all(|page| page.id != soup));
    for page in [soup, broth] {
        let gone = owner.call("get_page", &[&page]).get::<Page>().await;
        assert_eq!(refused(gone)?, ApiErrorCode::NotFound);
    }

    // The guest is taken off everything, so there is nothing left that would tell them anything.
    let remove = SetGrant {
        grantee: to_guest,
        change: GrantChange::Remove,
    };
    let notes = stage.pages.extended;
    let remove = owner.call("set_page_access", &[&notes]).body(&remove);
    remove.done().await?;
    assert_eq!(guest.tree().await?, []);
    let shared = [changed(&[notes]), AccessChanged];
    let gone = [removed(&[notes]), AccessChanged];
    let heard = [&shared[..], &shared[..], &gone[..]];
    family.expect("the end", heard, [rest, rest, &[]]).await?;
    drop(family);
    stage.end().await
}
