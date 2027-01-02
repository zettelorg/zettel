//! What a server of 0.3.0 left and an older one had no table for, or wrote nothing into.

use anyhow::{Context as _, Result, ensure};
use zettel_api::{
    AiConversationList, MemberList, NotificationAbout, NotificationList, PagePublicLinks,
    PublicLink, PublicLinkAddress, PublicLinkSecret, PublicPage, ShownAddress, SsoRuleList,
    WorkspaceRole,
};
use zettel_e2e::{Person, shipped};

use super::there::There;

impl There<'_> {
    /// Whoever made the page was told of the question on it, and whoever asked of the answer. The guest, who had the
    /// last word, was told of nothing.
    pub(super) async fn told(&self) -> Result<()> {
        let page = self.page("Notes for Gus")?;
        let mut told = Vec::new();
        for who in [&self.owner, &self.member, &self.guest] {
            let list: NotificationList = who.call("list_notifications", &[]).get().await?;
            let of_comments = list.items.into_iter();
            // Of a mention in a page somebody is told since 0.3.2.
            let of_comments =
                of_comments.filter(|it| !matches!(it.about, NotificationAbout::PageMention { .. }));
            told.push(of_comments.collect::<Vec<_>>());
        }
        let [[of_question], [of_answer], []] = [&told[0][..], &told[1][..], &told[2][..]] else {
            anyhow::bail!("{told:?}");
        };
        ensure!(
            matches!(of_question.about, NotificationAbout::PageComment { .. }),
            "{of_question:?}"
        );
        ensure!(
            matches!(of_answer.about, NotificationAbout::Reply { .. }),
            "{of_answer:?}"
        );
        ensure!(
            [of_question, of_answer]
                .iter()
                .all(|it| it.page.page_id == page),
            "{told:?}"
        );
        Ok(())
    }

    /// The owner copies the address of this link to the plan once more, and it opens the plan.
    pub(super) async fn opens(&self, name: &str) -> Result<()> {
        let plan = self.page("Plan")?;
        let list = self.owner.call("list_page_public_links", &[&plan]);
        let links = list.get::<PagePublicLinks>().await?.items;
        let called = |link: &&PublicLink| {
            let known = link.settings.name.as_ref();
            known.is_some_and(|known| known.as_str() == name)
        };
        let link = links.iter().find(called).context("the link is gone")?;
        ensure!(link.address == PublicLinkAddress::Kept, "{link:?}");
        let read = self
            .owner
            .call("read_public_link_address", &[&plan, &link.id]);
        let ShownAddress::Address { address } = read.get().await? else {
            anyhow::bail!("its address does not open");
        };
        let secret = address.expose().split_once("/shared/");
        let (_, secret) = secret.context("no link")?;
        let secret: PublicLinkSecret = secret.to_owned().try_into()?;
        let visitor = Person::stranger(self.server.url())?;
        let page: PublicPage = visitor.call("open_public_link", &[&secret]).get().await?;
        ensure!(page.page.page_id == plan, "{page:?}");
        Ok(())
    }

    pub(super) async fn kept_link(&self) -> Result<()> {
        self.opens(shipped::KEPT_LINK).await
    }

    pub(super) async fn conversation(&self) -> Result<()> {
        let list = self.member.call("list_assistant_conversations", &[]);
        let begun = list.get::<AiConversationList>().await?.items;
        let titles: Vec<_> = begun.iter().map(|it| it.title.as_str()).collect();
        ensure!(titles == [shipped::CONVERSATION], "{begun:?}");
        Ok(())
    }

    /// She has never signed in, and is a member as the rule for her group made her.
    pub(super) async fn listed(&self) -> Result<()> {
        let members: MemberList = self.owner.call("list_members", &[]).get().await?;
        let mut members = members.items.iter();
        let she = members.find(|member| member.email.as_str() == shipped::LISTED);
        let she = she.context("she is not a member")?;
        ensure!(she.role == WorkspaceRole::Member, "{she:?}");
        Ok(())
    }

    pub(super) async fn rule(&self) -> Result<()> {
        let list = self.root.call("list_sso_rules", &[]);
        let rules = list.get::<SsoRuleList>().await?.items;
        let is_it = |rule: String| rule.contains(shipped::RULED_GROUP);
        ensure!(
            rules.iter().any(|it| is_it(it.rule.to_string())),
            "{rules:?}"
        );
        Ok(())
    }
}
