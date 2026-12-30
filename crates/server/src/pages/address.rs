//! Where a browser opens a page.

use zettel_api::{PageId, WorkspaceSlug};
use zettel_db::Scope;

use crate::AppState;

/// The addresses of pages, as one caller is told them.
#[derive(Debug, Clone)]
pub(crate) struct PageAddresses {
    /// The address of the server, or nothing.
    here: String,
}

impl PageAddresses {
    /// Who is told of nobody is not told where the server is either: a path leads to the page as well.
    pub(crate) fn told_to(scope: &Scope, state: &AppState) -> Self {
        let here = scope
            .names_people()
            .then(|| state.config().public_url.link(""));
        Self {
            here: here.unwrap_or_default(),
        }
    }

    pub(crate) fn of(&self, workspace: &WorkspaceSlug, page: PageId) -> String {
        let (here, workspace) = (&self.here, workspace.as_str());
        format!("{here}/w/{workspace}/p/{}", page.0.simple())
    }
}
