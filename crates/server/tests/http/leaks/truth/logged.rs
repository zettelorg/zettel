//! What an admin of a workspace may know beside the pages that they can open: above all what its log says.

use std::collections::BTreeSet;

use serde::Deserialize;
use uuid::Uuid;
use zettel_api::AuditAction;

use super::super::known::{Known, ids_in, marks};
use super::super::people::Caller;
use super::Truth;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct LogLine {
    workspace: Uuid,
    id: Uuid,
    actor: Option<Uuid>,
    action: AuditAction,
    subject: Option<Uuid>,
    detail: Option<String>,
}

/// The link that a line names by its id: one whose address was shown again, or made anew, or that has another keeper. A
/// page has several, so the line says which. The link may have ended since. An admin had its id from the list
/// of links while it was there, and the id opens nothing.
fn link_named(line: &LogLine) -> BTreeSet<Uuid> {
    let about_one = [
        AuditAction::PublicLinkAddressShown,
        AuditAction::PublicLinkRenewed,
        AuditAction::PublicLinkTaken,
    ];
    let detail = line.detail.as_deref();
    let detail = detail.filter(|_| about_one.contains(&line.action));
    detail.map(ids_in).unwrap_or_default()
}

impl Truth {
    /// The log, invites to the workspace, and lists that nobody has. An admin reads the name of a space they
    /// cannot open only where the log has a line about what they did with it themselves.
    pub(super) fn known_to_admins(&self, workspace: Uuid, caller: &Caller, known: &mut Known) {
        for line in self.log.iter().filter(|it| it.workspace == workspace) {
            known.ids.insert(line.id);
            let detail = line.detail.as_deref().unwrap_or_default();
            let reads_it = |page: Uuid| {
                let page = self.page(page);
                page.is_some_and(|page| self.on_page(caller, page) > 0)
            };
            // They knew of every tag, and of every property of the workspace. That of a database is for whoever can
            // open it.
            let was_known = line.action == AuditAction::TagDeleted
                || (matches!(
                    line.action,
                    AuditAction::PropertyDeleted | AuditAction::OptionDeleted
                ) && (line.subject).is_some_and(|id| id == workspace || reads_it(id)));
            if line.actor == Some(caller.user) || was_known {
                known.marks.extend(marks(detail));
            }
            // They meant a link that they have taken back, and not one that ended because of something else.
            let is_consequence =
                line.action == AuditAction::PublicLinkEnded && detail != "withdrawn";
            let is_own = line.actor == Some(caller.user) && !is_consequence;
            // Neither a page nor a space, so somebody who was there, or a thing without a title.
            let is_plain = marks(detail).is_empty()
                && (line.subject).is_some_and(|id| !self.hides(workspace, caller, id));
            if is_plain || is_own || was_known {
                known.ids.extend(line.subject);
            }
            known.ids.extend(link_named(line));
        }
        let offered = self.connections.iter().filter(|it| it.0 == workspace);
        known.ids.extend(offered.map(|it| it.1));
        let invites = self.invites.iter();
        let invites = invites.filter(|it| it.workspace == workspace && it.page.is_none());
        known.ids.extend(invites.map(|invite| invite.id));
        // Of every page, also one that they cannot open and that is not named.
        let links = self.public_links.iter();
        let links = links.filter(|link| link.workspace == workspace);
        known.ids.extend(links.map(|link| link.id));
        // Where it is, so that they can go there once they have taken it over, but not what it is called.
        for list in self.lists.iter().filter(|it| it.workspace == workspace) {
            if self.is_orphaned(list) {
                known.ids.insert(list.id);
                known.ids.insert(list.page.unwrap_or(list.space));
            }
        }
    }
}
