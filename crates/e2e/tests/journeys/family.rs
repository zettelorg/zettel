//! Three people of a workspace who have it open, and hear what the others do.

use anyhow::Result;
use zettel_api::{PageId, UpdateWorkspace, WorkspaceEvent, WorkspaceSummary};
use zettel_e2e::{Member, Stage, typed};
use zettel_test_support::socket::{Client, Heard};

/// One of the three, with the page open.
pub(crate) struct Reader {
    name: &'static str,
    pub(crate) member: Member,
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
pub(crate) struct Family {
    pub(crate) readers: [Reader; 3],
}

impl Family {
    pub(crate) async fn of(stage: &Stage) -> Result<Self> {
        let a = &stage.world.a;
        Ok(Self {
            readers: [
                Reader::new("owner", stage.member(&a.owner)?).await?,
                Reader::new("member", stage.member(&a.member)?).await?,
                Reader::new("guest", stage.member(&a.guest)?).await?,
            ],
        })
    }

    pub(crate) fn owner(&self) -> &Member {
        &self.readers[0].member
    }

    /// Fails unless this is what each of the three has heard since the last time.
    ///
    /// Nobody can tell from silence that nothing will come. So the owner gives the workspace another name,
    /// which everybody is told, and whatever was said before is all there is. Call it after every single
    /// change: two that come close together may be told as one.
    pub(crate) async fn have_heard(
        &mut self,
        what: &str,
        heard: [&[WorkspaceEvent]; 3],
    ) -> Result<()> {
        let name = UpdateWorkspace { name: typed(what)? };
        let rename = self.owner().call("rename_workspace", &[]).body(&name);
        rename.get::<WorkspaceSummary>().await?;
        for (reader, heard) in self.readers.iter_mut().zip(heard) {
            assert_eq!(reader.heard().await?, heard, "{what}: {}", reader.name);
        }
        Ok(())
    }
}

/// These pages are to be read again.
pub(crate) fn changed(pages: &[PageId]) -> WorkspaceEvent {
    let mut page_ids = pages.to_vec();
    page_ids.sort_by_key(|page| page.0);
    WorkspaceEvent::PagesChanged { page_ids }
}
