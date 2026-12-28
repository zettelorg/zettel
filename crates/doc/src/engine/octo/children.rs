//! How many blocks a document has, before an update gets into it.

use super::{OctoEngine, sound};
use crate::engine::error::{ApplyError, Refusal};
use crate::engine::nodes::{NodeKind, Nodes, Parent};
use crate::engine::ranges::Ranges;
use crate::engine::update::{Id, UpdateScan};

impl OctoEngine {
    /// Turns away what adds more blocks than it takes away, if there would be too many. So whatever a document
    /// has already, everybody can go on writing in its blocks, change what kind they are, and delete them.
    pub(super) fn check_children(
        &self,
        found: &UpdateScan<'_>,
        news: &Nodes,
    ) -> Result<(), ApplyError> {
        let added = news.ids().filter(|id| is_child(news, *id)).count();
        if added == 0 {
            return Ok(());
        }
        let max = self.config.limits.document_children;
        let there = usize::try_from(sound(|| Ok(self.root.len()))?).unwrap_or(usize::MAX);
        if there.saturating_add(added) <= max {
            return Ok(());
        }
        let gone = self.children_in(&found.deletions(), news);
        if there.saturating_add(added).saturating_sub(gone) > max && added > gone {
            return Err(Refusal::TooManyBlocks { max }.into());
        }
        Ok(())
    }

    /// How many blocks of the document, and of the new ones, are in what an update deletes.
    fn children_in(&self, deleted: &Ranges, news: &Nodes) -> usize {
        let is_alive = |id: &Id| self.graves.of(*id, &self.nodes).is_none();
        let there = self.nodes.within(deleted).filter(is_alive);
        let there = there.filter(|id| is_child(&self.nodes, *id)).count();
        there
            + news
                .within(deleted)
                .filter(|id| is_child(news, *id))
                .count()
    }
}

/// Whether it is an element or a text right in the document.
fn is_child(nodes: &Nodes, id: Id) -> bool {
    nodes.get(id).is_some_and(|node| match node.kind {
        NodeKind::Element | NodeKind::Text => node.parent == Parent::Document,
        NodeKind::Value(_) | NodeKind::Deleted | NodeKind::Unclear => false,
    })
}
