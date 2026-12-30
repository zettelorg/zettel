//! What goes into an export, and where: the tree as its reader has it becomes the plan of the archive.
//!
//! It is read by the one query that shows the tree to everybody (`Db::tree_page`), so an export has the pages that
//! its reader can open, and knows of no others.

use time::OffsetDateTime;
use zettel_api::{
    ExportFormat, FileName, PageNode, Placement, Space, SpaceId, SpaceName, TreePage,
};
use zettel_db::{PageAccess, Refusal, Scope};
use zettel_export::{Exported, Folder, Head, Leaf, Plan, WorkspaceRecord};

use super::room::Kept;
use crate::app_error::AppError;
use crate::{AppState, Lane, VERSION};

/// About what an export keeps for a page until its end, without its title: its entry in the plan, and two in
/// the directory of the archive. The plan says what it really is, once it is made.
pub(super) const FOR_A_PAGE: usize = 320;

/// What somebody may export, because they can open it.
#[derive(Debug)]
pub(super) enum Wanted {
    Workspace,
    Space(SpaceId),
    /// With what is below it.
    Page(Box<PageAccess>),
}

impl Wanted {
    /// A space that `scope` can open.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] for any other.
    pub(super) async fn space(
        state: &AppState,
        scope: &Scope,
        space: SpaceId,
    ) -> Result<Self, AppError> {
        let spaces = state.db().spaces(scope).await?;
        let is_open = spaces.iter().any(|open| open.id == space);
        Ok(is_open
            .then_some(Self::Space(space))
            .ok_or(Refusal::NO_SPACE)?)
    }

    fn exported(&self) -> Exported {
        match self {
            Self::Workspace => Exported::Workspace,
            Self::Space(space_id) => Exported::Space {
                space_id: *space_id,
            },
            Self::Page(page) => Exported::Page {
                page_id: page.page_id(),
            },
        }
    }

    /// Whether a page of the tree can be in the export. What is below a page is in its space, and has no space
    /// for a reader for whom the page has none.
    fn may_have(&self, node: &PageNode) -> bool {
        match self {
            Self::Workspace => true,
            Self::Space(space) => node.space_id == Some(*space),
            Self::Page(page) => node.space_id == page.space_id(),
        }
    }
}

/// An export before its first byte.
#[derive(Debug)]
pub(super) struct Begun {
    pub(super) plan: Plan,
    pub(super) head: Head,
    /// What the archive is called.
    pub(super) name: FileName,
}

/// Reads the tree and makes the plan. What that takes is in `kept` afterwards.
///
/// # Errors
///
/// As [`Kept::grow_to`], when the tree is more than there is memory for.
pub(super) async fn begin(
    state: &AppState,
    scope: &Scope,
    (wanted, format): (&Wanted, ExportFormat),
    kept: &mut Kept,
) -> Result<Begun, AppError> {
    let db = state.db();
    let asked = tokio::try_join!(db.workspace(scope), db.spaces(scope), db.tags(scope));
    let (workspace, spaces, tags) = asked?;
    let leaves = leaves(state, scope, wanted, kept).await?;
    let named: Vec<(SpaceId, SpaceName)> = spaces.iter().map(named).collect();
    let exported = wanted.exported();
    let plan = move || Plan::new(exported, format, &named, leaves);
    let plan = state.cpu().run(Lane::Bulk, plan).await?;
    kept.grow_to(plan.weight() + plan.directory_weight())
        .await?;
    let title = match wanted {
        Wanted::Workspace => workspace.name.as_str(),
        Wanted::Space(space) => {
            let space = spaces.iter().find(|open| open.id == *space);
            space.map_or("", |space| space.name.as_str())
        }
        Wanted::Page(_) => plan.at(0).map_or("", |(place, _)| plan.title(place)),
    };
    let name = archive_name(title)?;
    let head = Head {
        exported,
        workspace: WorkspaceRecord {
            id: workspace.id,
            name: workspace.name,
        },
        spaces,
        tags,
        exported_at: OffsetDateTime::now_utc().into(),
        app_version: VERSION.to_owned(),
    };
    Ok(Begun { plan, head, name })
}

fn named(space: &Space) -> (SpaceId, SpaceName) {
    (space.id, space.name.clone())
}

/// The pages of the tree that can be in the export, a part of the tree at a time.
async fn leaves(
    state: &AppState,
    scope: &Scope,
    wanted: &Wanted,
    kept: &mut Kept,
) -> Result<Vec<Leaf>, AppError> {
    let (mut leaves, mut bytes, mut after) = (Vec::new(), 0_usize, None);
    loop {
        // The rows of a database are pages as well, and the tree of the sidebar leaves them out.
        let TreePage { pages, next } = state.db().every_page(scope, after).await?;
        for node in pages.into_iter().filter(|node| wanted.may_have(node)) {
            bytes += FOR_A_PAGE + 2 * node.title.as_str().len();
            leaves.push(leaf(node));
        }
        // Before the next part is asked for: what is not counted is never there.
        kept.grow_to(bytes).await?;
        match next {
            Some(next) => after = Some(next),
            None => return Ok(leaves),
        }
    }
}

fn leaf(node: PageNode) -> Leaf {
    Leaf {
        id: node.id,
        space: node.space_id,
        above: match node.placement {
            Placement::Child { parent_id } => Some(parent_id),
            Placement::Root | Placement::Detached => None,
        },
        position: node.position,
        title: node.title,
    }
}

/// The name of the archive, as the names in it are made: safe wherever it is saved.
fn archive_name(title: &str) -> Result<FileName, AppError> {
    const ENDING: &str = ".zip";
    let name = Folder::default().folder(title);
    let name = format!("{}{ENDING}", name.as_str());
    FileName::try_from(name).map_err(|error| AppError::Internal(anyhow::anyhow!(error)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_is_called_after_what_is_in_it() {
        for (title, expected) in [
            ("Family", "Family.zip"),
            ("", "Untitled.zip"),
            ("a/b: c", "a_b_ c.zip"),
            ("..", "Untitled.zip"),
            ("con", "con_.zip"),
        ] {
            assert_eq!(archive_name(title).unwrap().as_str(), expected, "{title:?}");
        }
        let long = archive_name(&"x".repeat(500)).unwrap();
        assert!(long.as_str().len() <= 100, "{long:?}");
    }
}
