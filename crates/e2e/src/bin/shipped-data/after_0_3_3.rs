//! What a server writes since the release after 0.3.3: pages that show the rows of a database, formulas, the list of their
//! headings, videos and sound, a public link with the values of a database, an account that was deleted, and an import from Notion
//! whose report says what each warning is about.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{
    AcceptInvite, CreatedInvite, CreatedPublicLink, InviteLifetime, InviteRole, InviteeAccount,
    NewInvite, NewInvitee, PageId, ParentRef, PublicLinkAddress, PublicLinkSettings, PublicReach,
    SpaceKind, SpaceList, ViewId, WorkspaceSummary,
};
use zettel_e2e::{Member, Person, Stage, password, secret_in, shipped, typed, until};
use zettel_test_support::notion::{Packed, export};
use zettel_test_support::vault::File;

use crate::things::{append, import_all, upload};

/// What is left of the account once the server has gone through its workspaces: nothing that says who it was, its private space and
/// the workspace that had nobody else in it, both with the day on which they go, and the page in the trash.
const WHAT_IS_LEFT: &str = "SELECT concat_ws(' ',
      (SELECT count(*) FROM users WHERE deleted_at IS NOT NULL),
      (SELECT count(*) FROM spaces WHERE goes_at IS NOT NULL),
      (SELECT count(*) FROM workspaces WHERE goes_at IS NOT NULL),
      (SELECT count(*) FROM pages WHERE trashed_at IS NOT NULL AND title = $1))";

pub(crate) async fn write(stage: &Stage) -> Result<()> {
    let owner = stage.member(&stage.world.a.owner)?;
    let tree = owner.tree().await?;
    let garden = tree
        .iter()
        .find(|page| page.title.as_str() == shipped::GARDEN.0);
    let garden = garden.context("no garden")?.id;
    keep_a_log(stage, &owner, garden).await?;
    show_values(&owner, garden).await?;
    let pantry = export(&pantry(), 1, Packed::Deflated)?;
    import_all(stage, &owner, ("pantry.zip", pantry), &[]).await?;
    come_and_go(stage, &owner).await
}

/// The owner writes a page with each new kind of block. The garden is there twice: by its board, and by whatever view is its first.
async fn keep_a_log(stage: &Stage, owner: &Member, garden: PageId) -> Result<()> {
    let (title, [speed, on_the_way]) = shipped::LOGBOOK;
    let page = owner.write_page(stage.pages.team.top(), title).await?;
    let read: Value = owner.call("get_database", &[&garden]).get().await?;
    let views = read["views"].as_array().context("no views")?;
    let board = views.iter().find(|view| view["name"] == shipped::BOARD);
    let board: ViewId = serde_json::from_value(board.context("no board")?["id"].clone())?;
    let [video, sound] = [shipped::VIDEO, shipped::SOUND];
    let (video_id, sound_id) = (
        upload(owner, page, video).await?.id.0,
        upload(owner, page, sound).await?.id.0,
    );
    let [in_a_line, alone] = shipped::FORMULAS;
    let (garden, board) = (garden.0, board.0);
    let blocks = [
        "[TOC]".to_owned(),
        format!("# {speed}"),
        format!("It is $`{in_a_line}`$ on average."),
        format!("```math\n{alone}\n```"),
        format!("# {on_the_way}"),
        format!("[{}](zettel:file/{video_id})", video.0),
        format!("[{}](zettel:file/{sound_id})", sound.0),
        format!("[x](zettel:page/{garden} \"database {board}\")"),
        format!("[x](zettel:page/{garden} \"database\")"),
    ];
    append(owner, page, &blocks.join("\n\n")).await
}

async fn show_values(owner: &Member, garden: PageId) -> Result<()> {
    let settings = PublicLinkSettings {
        name: Some(typed(shipped::VALUES_LINK)?),
        shows: PublicReach::PageBelowAndValues,
        ends_at: None,
    };
    let make = owner.call("create_public_link", &[&garden]).body(&settings);
    let made: CreatedPublicLink = make.get().await?;
    ensure!(made.link.address == PublicLinkAddress::Kept, "{made:?}");
    Ok(())
}

/// An export of Notion with a page, which links to a file that is not there, and a database, whose file does not say of what kind its
/// column is.
fn pantry() -> Vec<File> {
    let [page, database, gone] = ['1', '2', '3'].map(|last| format!("{}{last}", "b".repeat(31)));
    let (title, (spices, row, (column, number))) = (shipped::PANTRY, shipped::SPICES);
    let not_there = shipped::NOT_THERE;
    let text = format!(
        "# {title}\n\nMore is in [the cellar]({not_there}%20{gone}.md).\n\n\
         [{spices}]({title}%20{page}/{spices}%20{database}.csv)\n"
    );
    let rows = format!("\u{FEFF}Name,{column}\r\n{row},{number}\r\n");
    vec![
        (format!("{title} {page}.md"), text.into_bytes()),
        (
            format!("{title} {page}/{spices} {database}.csv"),
            rows.into_bytes(),
        ),
    ]
}

/// Ines is invited, writes a page for everybody and one for herself, makes a workspace of her own, and deletes her account.
async fn come_and_go(stage: &Stage, owner: &Member) -> Result<()> {
    let invite = NewInvite {
        role: InviteRole::Member,
        label: typed("Ines")?,
        lifetime: InviteLifetime::Day,
    };
    let made = owner.call("create_invite", &[]).body(&invite);
    let made: CreatedInvite = made.get().await?;
    let ines = Person::stranger(stage.server.url())?;
    let accept = AcceptInvite {
        token: secret_in(&made.link)?,
        account: InviteeAccount::New(NewInvitee {
            email: typed(shipped::LEFT)?,
            display_name: typed("Ines")?,
            password: password()?,
        }),
    };
    let joined = ines.call("accept_invite", &[]).body(&accept);
    let joined: WorkspaceSummary = joined.get().await?;
    let alone = json!({ "name": shipped::LEFT_ALONE, "slug": "alone-at-sea" });
    let alone = ines.call("create_workspace", &[]).body(&alone);
    alone.get::<WorkspaceSummary>().await?;

    let ines = ines.member_of(joined.id);
    let [shared, private] = shipped::LEFT_BEHIND;
    ines.write_page(stage.pages.team.top(), shared).await?;
    let spaces: SpaceList = ines.call("list_spaces", &[]).get().await?;
    let mut spaces = spaces.items.iter();
    let own = spaces.find(|space| matches!(space.kind, SpaceKind::Private { .. }));
    let own = own.context("no private space")?.id;
    let top = ParentRef::Space { space_id: own };
    ines.write_page(top, private).await?;
    ines.person().call("delete_own_account", &[]).done().await?;
    until("the account has left its workspaces", async || {
        let left = stage.db.texts(WHAT_IS_LEFT, &[private]).await?;
        Ok(left == [Some("1 1 1 1".to_owned())])
    })
    .await
}
