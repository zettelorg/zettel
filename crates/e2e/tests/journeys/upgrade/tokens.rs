//! Tokens for the whole workspace from a server that asked their owners whether AI clients may write with them.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{
    ApiTokenList, ApiTokenSecret, CurrentToken, McpWrites, Page, SpaceList, TokenReach, TokenScope,
};
use zettel_e2e::{Assistant, Person, Settings, Speaks, Told, shipped};
use zettel_test_support::TestDb;

use super::{Shipped, there};

/// The program of the member has a token that writes, and its owner did not tick the box.
const LET_IN: &str = "UPDATE api_tokens SET token_sha256 = sha256($1::text::bytea)
                       WHERE scope = 'write' AND space_id IS NULL AND NOT mcp_writes_everywhere";

/// One like it, of somebody who did.
const AND_ONE_MORE: &str = "INSERT INTO api_tokens
        (workspace_id, id, user_id, name, token_sha256, last_four, scope, expires_at, mcp_writes_everywhere)
    SELECT workspace_id, uuidv7(), user_id, 'Ticked', sha256($1::text::bytea), 'tick', scope, expires_at, TRUE
      FROM api_tokens WHERE scope = 'write'";

/// Whoever did not agree goes on having a token with which AI clients only read, and is told so. Nothing else is taken from
/// it, and the other token is as good as a new one.
#[tokio::test]
async fn ai_clients_write_only_with_the_token_whose_owner_agreed() -> Result<()> {
    let small = Shipped::V0_1;
    let db = TestDb::left_at(Some(small.last())).await?;
    db.load(small.data()).await?;
    // The data has only hashes of secrets.
    let [unticked, ticked] = [1, 2].map(|n| ApiTokenSecret::from_bytes(&[n; 32]));
    let (unticked, ticked) = (unticked.expose(), ticked.expose());
    assert_eq!(db.run(LET_IN, &[unticked]).await?, 1);
    assert_eq!(db.run(AND_ONE_MORE, &[ticked]).await?, 1);
    let settings = Settings::new(&db.url())?.set("ZETTEL_SECRET_KEY", shipped::SECRET_KEY);
    let server = settings.start().await?;

    let refused = TokenReach::Workspace {
        mcp: Some(McpWrites::Refused),
    };
    for (secret, reach) in [(unticked, refused), (ticked, TokenReach::EVERYWHERE)] {
        let program = Person::program(server.url(), secret)?;
        let own: CurrentToken = program.call("get_token", &[]).get().await?;
        assert_eq!(
            (own.token.scope, own.token.reach),
            (TokenScope::Write, reach)
        );
        let program = program.member_of(own.workspace.id);
        let spaces: SpaceList = program.call("list_spaces", &[]).get().await?;
        let space = spaces.items.first().context("no space")?.id;
        let page = |title: &str| json!({ "space_id": space, "title": title });
        // With `ztl` or a script it writes, whatever was said about AI clients.
        let made = program.call("create_page", &[]).body(&page("By a script"));
        made.get::<Page>().await?;

        let assistant = Assistant::connect(&server.url(), secret, Speaks::Newest).await?;
        let read = assistant.call("search_pages", json!({ "text": shipped::WORD }));
        assert_eq!(read.await?.code(), "done");
        let listed = assistant.tools().await?;
        let told = assistant
            .call("create_page", page("By an AI client"))
            .await?;
        match told {
            Told::Refused(why) if reach == refused => {
                ensure!(!listed.contains(&"create_page".to_owned()), "{listed:?}");
                assert_eq!(why["code"], "forbidden");
                let why = why["message"].as_str().context("no words")?;
                ensure!(
                    why.contains("AI clients only read with it: make a new one"),
                    "{why}"
                );
            }
            Told::Done(_) if reach == TokenReach::EVERYWHERE => {
                ensure!(listed.contains(&"create_page".to_owned()), "{listed:?}");
            }
            Told::Done(_) | Told::Refused(_) | Told::Nothing(_) => anyhow::bail!("{told:?}"),
        }
    }

    // Its owner sees which of them it is.
    let (member, me) = there::sign_in(&server, "member-a").await?;
    let [workspace] = &me.workspaces[..] else {
        anyhow::bail!("{me:?}");
    };
    let member = member.member_of(workspace.id);
    let tokens: ApiTokenList = member.call("list_tokens", &[]).get().await?;
    let writes = tokens.items.iter();
    let writes = writes.filter(|token| token.scope == TokenScope::Write);
    let reach: Vec<_> = writes.map(|token| token.reach).collect();
    assert_eq!(reach.len(), 2);
    assert!(reach.contains(&refused) && reach.contains(&TokenReach::EVERYWHERE));
    server.stop().await?;
    db.close().await
}
