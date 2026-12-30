//! A sign-in provider as a program of its own: `crates/oidc-mock`, with accounts and a line to talk to it.
//!
//! `oidc-provider <redirect address> <person>…` says on its first line who it is, as JSON. A person is written
//! `<name>[:<group>,…[:<email>]]`, and has `<name>@example.test` without an address. Then it reads lines.
//! `logout <name> <address>`: that person has logged out here, and the server at that address is told. It answers
//! with the status. `person <person>`: that person is as written from now on, of which nobody is told.
//! `deactivate <name>`: that person is gone, of which nobody is told either. `lose-answers`: whatever is asked of its
//! token endpoint is done, and nobody hears the answer, until `behave`. `no-grace`: a refresh token that was used is good
//! for nothing at once. `list <address> <secret>`: from now on it keeps its list of people and groups at that address (SCIM),
//! and sends all of it. `sync`: it sends it once more, as authentik does every few hours. They answer `done`.
//! `keep-sending <times>` sends it as often as that, whatever comes of it, and answers how often it worked. `asked`: how often its token endpoint was asked. It ends when nobody can say anything to it any more.

use std::io::Write as _;

use anyhow::{Context as _, Result};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, BufReader};
use zettel_e2e::ProviderIdentity;
use zettel_oidc_mock::{CLIENT_ID, Ended, Listing, Misbehaviour, MockProvider, Outgoing, Persona};

fn person(argument: &str) -> Persona {
    let mut parts = argument.splitn(3, ':');
    let name = parts.next().unwrap_or_default();
    let groups = parts.next().unwrap_or_default().split(',');
    let groups = groups.filter(|group| !group.is_empty());
    let mut person = Persona {
        groups: groups.map(str::to_owned).collect(),
        ..Persona::new(name)
    };
    if let Some(email) = parts.next() {
        email.clone_into(&mut person.email);
    }
    person
}

fn say(line: &str) -> Result<()> {
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{line}")?;
    Ok(stdout.flush()?)
}

/// Where the list goes.
struct Target {
    address: String,
    secret: String,
    list: Listing,
}

impl Target {
    async fn synchronise(&mut self, provider: &MockProvider) -> Result<()> {
        let client = reqwest::Client::new();
        let (address, secret) = (self.address.clone(), self.secret.clone());
        let mut send = async |it: Outgoing| {
            let method = reqwest::Method::from_bytes(it.method.as_bytes())?;
            let request = client
                .request(method, format!("{address}{}", it.path))
                .bearer_auth(&secret)
                .header("content-type", "application/scim+json");
            let request = match it.body {
                Some(body) => request.body(body.to_string()),
                None => request,
            };
            let answer = request.send().await?;
            let status = answer.status().as_u16();
            let body = answer.text().await?;
            let body = if body.is_empty() {
                Value::Null
            } else {
                serde_json::from_str(&body)?
            };
            Ok((status, body))
        };
        self.list
            .synchronise(&provider.everybody(), &mut send)
            .await
    }
}

async fn obey(provider: &MockProvider, target: &mut Option<Target>, line: &str) -> Result<String> {
    let words: Vec<&str> = line.split(' ').collect();
    match (&words[..], target) {
        (["list", address, secret], target) => {
            let target = target.insert(Target {
                address: (*address).to_owned(),
                secret: (*secret).to_owned(),
                list: Listing::new(),
            });
            target.synchronise(provider).await?;
            Ok("done".to_owned())
        }
        (["sync"], Some(target)) => {
            target.synchronise(provider).await?;
            Ok("done".to_owned())
        }
        (["keep-sending", times], Some(target)) => {
            let mut worked = 0;
            for _ in 0..times.parse::<u32>()? {
                worked += u32::from(target.synchronise(provider).await.is_ok());
            }
            Ok(worked.to_string())
        }
        (words, _) => obey_about_people(provider, words).await,
    }
}

async fn obey_about_people(provider: &MockProvider, words: &[&str]) -> Result<String> {
    match words[..] {
        ["logout", name, server] => Ok(log_out(provider, name, server).await?.to_string()),
        ["person", described] => {
            provider.welcome(person(described));
            Ok("done".to_owned())
        }
        ["deactivate", name] => {
            provider.deactivate(&Persona::new(name));
            Ok("done".to_owned())
        }
        ["lose-answers"] => {
            provider.misbehave(Misbehaviour::LosesTheAnswer);
            Ok("done".to_owned())
        }
        ["behave"] => {
            provider.behave();
            Ok("done".to_owned())
        }
        ["no-grace"] => {
            provider.give_no_grace();
            Ok("done".to_owned())
        }
        ["asked"] => Ok(provider.requests().token.to_string()),
        _ => anyhow::bail!("not something to do: {words:?}"),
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
    let mut target = None;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        say(&obey(&provider, &mut target, &line).await?)?;
    }
    Ok(())
}
