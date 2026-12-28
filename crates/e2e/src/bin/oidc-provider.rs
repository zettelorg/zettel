//! A sign-in provider as a program of its own: `crates/oidc-mock`, with accounts and a line to talk to it.
//!
//! `oidc-provider <redirect address> <name>[:<group>,…]…` says on its first line who it is, as JSON. Then it
//! reads lines. `logout <name> <address>`: that person has logged out here, and the server at that address is told.
//! It answers with the status. `person <name>[:<group>,…]`: that person is in these groups from now on, of which
//! nobody is told. It answers `done`. It ends when nobody can say anything to it any more.

use std::io::Write as _;

use anyhow::{Context as _, Result};
use tokio::io::{AsyncBufReadExt as _, BufReader};
use zettel_e2e::ProviderIdentity;
use zettel_oidc_mock::{CLIENT_ID, Ended, MockProvider, Persona};

fn person(argument: &str) -> Persona {
    let (name, groups) = argument.split_once(':').unwrap_or((argument, ""));
    let groups = groups.split(',').filter(|group| !group.is_empty());
    Persona {
        groups: groups.map(str::to_owned).collect(),
        ..Persona::new(name)
    }
}

fn say(line: &str) -> Result<()> {
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{line}")?;
    Ok(stdout.flush()?)
}

async fn obey(provider: &MockProvider, line: &str) -> Result<String> {
    let words: Vec<&str> = line.split(' ').collect();
    match words[..] {
        ["logout", name, server] => Ok(log_out(provider, name, server).await?.to_string()),
        ["person", described] => {
            provider.welcome(person(described));
            Ok("done".to_owned())
        }
        _ => anyhow::bail!("not something to do: {line}"),
    }
}

async fn log_out(provider: &MockProvider, name: &str, server: &str) -> Result<u16> {
    let token = provider.logout_token(Ended::SessionOf(&Persona::new(name)))?;
    let told = reqwest::Client::new()
        .post(server)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(format!("logout_token={token}"));
    Ok(told.send().await?.status().as_u16())
}

#[tokio::main]
async fn main() -> Result<()> {
    zettel_tls::use_ring();
    let mut arguments = std::env::args().skip(1);
    let provider = MockProvider::start().await?;
    provider.allow_redirect(&arguments.next().context("no redirect address")?);
    for argument in arguments {
        provider.welcome(person(&argument));
    }
    say(&serde_json::to_string(&ProviderIdentity {
        issuer: provider.issuer().to_owned(),
        client_id: CLIENT_ID.to_owned(),
        client_secret: provider.client_secret().to_owned(),
    })?)?;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        say(&obey(&provider, &line).await?)?;
    }
    Ok(())
}
