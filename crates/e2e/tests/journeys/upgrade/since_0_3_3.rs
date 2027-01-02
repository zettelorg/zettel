//! What a server of 0.3.3 left and an older one had no table for.

use anyhow::{Context as _, Result, ensure};
use zettel_ai_mock::MEANING;
use zettel_api::MeaningOverview;
use zettel_e2e::shipped;

use super::there::There;

/// Each model of which something is stored: how many pages it has not read of those that it may, and whether it is known to be
/// done with them.
const READ: &str = "SELECT concat_ws(' ', (
             SELECT count(*) FROM pages p JOIN spaces s ON s.id = p.space_id AND s.assistant = 'open'
              WHERE p.trashed_at IS NULL AND NOT EXISTS (
                    SELECT 1 FROM page_meaning r WHERE r.page_id = p.id AND r.made_by = m.made_by)),
           EXISTS (SELECT 1 FROM meaning_done d WHERE d.made_by = m.made_by AND d.workspace_id = m.workspace_id))
       FROM page_meaning m GROUP BY made_by, workspace_id";

impl There<'_> {
    /// The model that an admin has chosen is still the one that answers, and nothing is lost of what it has made. Nobody is at its
    /// address any more, so nothing of it could be made again.
    pub(super) async fn own_model(&self) -> Result<()> {
        let now = self.root.call("get_meaning_overview", &[]);
        let now: MeaningOverview = now.get().await?;
        let model = now.model.context("no model was chosen")?;
        ensure!(
            model.model.as_str() == MEANING && model.connection_name.as_str() == shipped::AT_HOME,
            "{model:?}"
        );
        let read = self.db.texts(READ, &[]).await?;
        ensure!(read == [Some("0 t".to_owned())], "{read:?}");
        Ok(())
    }
}
