//! What a server of 0.3.1 left and an older one did not write.

use anyhow::{Result, ensure};
use zettel_api::{CommentSaid, MarkdownBody, ThreadAnchor, ThreadList};
use zettel_e2e::shipped;

use super::there::There;

impl There<'_> {
    /// The link of the time without a key.
    pub(super) async fn plain_link(&self) -> Result<()> {
        self.opens(shipped::PLAIN_LINK).await
    }

    /// What is sealed is sealed still and opens, and what is stored as it is stays so and opens too.
    pub(super) async fn addresses(&self) -> Result<()> {
        let verified = self.server.settings().run(&["verify"]).await?;
        for line in [
            "Addresses of public links, sealed: 1. All of them open.",
            "Addresses of public links, stored as they are: 1. All of them open.",
        ] {
            ensure!(verified.out.contains(line), "{line}: {verified:?}");
        }
        Ok(())
    }

    /// One comment stands on its words, and the other is there with the words that it was about, which are gone.
    async fn talked_about(&self, title: &str) -> Result<()> {
        let page = self.page(title)?;
        let read: MarkdownBody = self.member.call("read_page", &[&page]).get().await?;
        let (_, [line, _]) = shipped::TALKED_ABOUT;
        ensure!(read.markdown.trim() == line, "it says {:?}", read.markdown);
        let threads: ThreadList = self.member.call("list_threads", &[&page]).get().await?;
        let mut found = Vec::new();
        for thread in &threads.items {
            let (stands, quote) = match &thread.anchor {
                ThreadAnchor::Text { quote } => (true, quote),
                ThreadAnchor::Detached { quote } => (false, quote),
                ThreadAnchor::Page => anyhow::bail!("{thread:?}"),
            };
            let CommentSaid::Text { markdown, .. } = &thread.first.said else {
                anyhow::bail!("{thread:?}");
            };
            let quote = quote.clone().map(String::from).unwrap_or_default();
            found.push((stands, quote, markdown.trim().to_owned()));
        }
        found.sort_unstable();
        let expected = [(false, shipped::ON_LOST_WORDS), (true, shipped::ON_WORDS)];
        let expected =
            expected.map(|(stands, (quote, says))| (stands, quote.to_owned(), says.to_owned()));
        ensure!(found == expected, "{found:?}");
        Ok(())
    }

    pub(super) async fn on_words(&self) -> Result<()> {
        self.talked_about(shipped::TALKED_ABOUT.0).await
    }

    /// The copy that came with an export has the same comments. They were the owner's own, so they have no name before
    /// them.
    pub(super) async fn moved(&self) -> Result<()> {
        self.talked_about(shipped::COPY).await
    }
}
