//! Somebody in a workspace, and what they do there most.

use std::net::SocketAddr;

use anyhow::{Context as _, Result};
use reqwest::header::HeaderName;
use zettel_api::{
    AccessLevel, CreatedApiToken, GrantChange, Grantee, McpWrites, NewApiToken, NewPage, Page,
    PageId, PageNode, PageOrder, ParentRef, SetGrant, TokenLifetime, TokenReach, TokenScope,
    TreePage, WorkspaceEvent, WorkspaceId,
};
use zettel_test_support::page_client::Address;
use zettel_test_support::socket::{self, Client};
use zettel_test_support::{Browser, PageClient};

use crate::person::Segment;
use crate::{Call, CallError, Person, typed};

/// A [`Person`] in one workspace.
#[derive(Debug)]
pub struct Member {
    person: Person,
    workspace: WorkspaceId,
}

impl Member {
    pub(crate) fn new(person: Person, workspace: WorkspaceId) -> Self {
        Self { person, workspace }
    }

    /// Outside this workspace.
    #[must_use]
    pub fn person(&self) -> &Person {
        &self.person
    }

    /// See [`Person::name_changes`].
    pub fn name_changes(&mut self) {
        self.person.name_changes();
    }

    #[must_use]
    pub fn workspace(&self) -> WorkspaceId {
        self.workspace
    }

    /// The route with this operation id, in this workspace. `path` has what comes after the workspace.
    #[must_use]
    pub fn call(&self, operation: &'static str, path: &[&dyn Segment]) -> Call<'_> {
        let path: Vec<&dyn Segment> = std::iter::once(&self.workspace as &dyn Segment)
            .chain(path.iter().copied())
            .collect();
        self.person.call(operation, &path)
    }

    /// Opens the event socket. The status of the refusal, if there is one.
    ///
    /// # Errors
    ///
    /// Fails if there is no answer.
    pub async fn open_socket(&self) -> Result<Result<Client, u16>> {
        let server = self.address()?;
        let (name, value) = self.person.credential().context("nobody is signed in")?;
        let headers = [
            (HeaderName::from_static(name), value.as_str()),
            (HeaderName::from_static("sec-fetch-site"), "same-origin"),
        ];
        // What the system takes for a client that does not read. Plenty.
        let buffer = 64 * 1024;
        let opened = socket::open(server, self.workspace, &headers, buffer).await?;
        Ok(opened.map_err(|status| status.as_u16()))
    }

    /// Opens the event socket, and is told what happens from now on.
    ///
    /// # Errors
    ///
    /// Fails if it is refused.
    pub async fn listen(&self) -> Result<Client> {
        let opened = self.open_socket().await?;
        let refused = |status| anyhow::anyhow!("the socket was refused with {status}");
        let mut client = opened.map_err(refused)?;
        client.hears(WorkspaceEvent::Ready).await?;
        Ok(client)
    }

    /// Opens a page to write on it, under a client id of its own, and waits until that is possible.
    ///
    /// # Errors
    ///
    /// Fails if it is refused.
    pub async fn open_page(&self, page: PageId, client: u32) -> Result<PageClient> {
        let at = Address {
            server: self.address()?,
            workspace: self.workspace,
            page,
        };
        let (name, value) = self.person.credential().context("nobody is signed in")?;
        let credential = (HeaderName::from_static(name), value.as_str());
        let mut open = PageClient::join_with(at, credential, Browser::new(client)?).await?;
        open.until(|open| open.level().is_some()).await?;
        Ok(open)
    }

    fn address(&self) -> Result<SocketAddr> {
        let server = self.person.server().strip_prefix("http://");
        Ok(server.context("not http")?.parse()?)
    }

    /// Makes a page at the end of `parent`.
    ///
    /// # Errors
    ///
    /// Fails if it is refused, or not answered.
    pub async fn write_page(&self, parent: ParentRef, title: &str) -> Result<PageId, CallError> {
        let page = NewPage {
            parent,
            order: PageOrder::Last,
            title: title.to_owned().try_into().context("a title")?,
            icon: None,
            markdown: None,
        };
        let page: Page = self.call("create_page", &[]).body(&page).get().await?;
        Ok(page.node.id)
    }

    /// Makes an API token for the whole workspace, as the settings page does, and returns its secret. AI
    /// clients may write with it.
    ///
    /// # Errors
    ///
    /// Fails if it is refused, or not answered.
    pub async fn make_token(
        &self,
        name: &str,
        scope: TokenScope,
    ) -> Result<CreatedApiToken, CallError> {
        let mcp = match scope {
            // There is nothing to allow.
            TokenScope::Read => McpWrites::Refused,
            TokenScope::Write | TokenScope::Full | TokenScope::Admin => McpWrites::Allowed,
        };
        let token = NewApiToken {
            name: typed(name)?,
            scope,
            reach: TokenReach::Workspace { mcp },
            lifetime: TokenLifetime::Week,
        };
        self.call("create_token", &[]).body(&token).get().await
    }

    /// Lets somebody do something with a page.
    ///
    /// # Errors
    ///
    /// Fails if it is refused, or not answered.
    pub async fn share(
        &self,
        page: PageId,
        grantee: Grantee,
        level: AccessLevel,
    ) -> Result<(), CallError> {
        let change = GrantChange::Set { level };
        let grant = SetGrant { grantee, change };
        self.call("set_page_access", &[&page])
            .body(&grant)
            .done()
            .await
    }

    /// Every page they can see, to the end of the tree.
    ///
    /// # Errors
    ///
    /// Fails if it is refused, or not answered.
    pub async fn tree(&self) -> Result<Vec<PageNode>, CallError> {
        let mut pages = Vec::new();
        let mut after = None::<PageId>;
        loop {
            let mut call = self.call("list_page_tree", &[]);
            if let Some(after) = after {
                call = call.query("after", after.0.to_string());
            }
            let part: TreePage = call.get().await?;
            pages.extend(part.pages);
            after = part.next;
            if after.is_none() {
                return Ok(pages);
            }
        }
    }

    /// The titles of every page they can see, sorted.
    ///
    /// # Errors
    ///
    /// Fails if it is refused, or not answered.
    pub async fn titles(&self) -> Result<Vec<String>, CallError> {
        let pages = self.tree().await?.into_iter();
        let mut titles: Vec<String> = pages.map(|page| page.title.into()).collect();
        titles.sort();
        Ok(titles)
    }
}
