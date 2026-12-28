//! A sign-in provider as a process of its own.

use std::process::Stdio;

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::programs::program;
use crate::{Person, Settings};

/// What an operator copies from the provider into the settings of the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderIdentity {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
}

/// The program `oidc-provider`. It is killed when this is dropped.
#[derive(Debug)]
pub struct Provider {
    identity: ProviderIdentity,
    child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
}

impl Provider {
    /// Starts one for the server with these settings. It knows `people`, each written as `name:group,group`.
    ///
    /// # Errors
    ///
    /// Fails if it does not start.
    pub async fn start(server: &Settings, people: &[&str]) -> Result<Self> {
        let redirect = format!("http://{}/api/auth/sso/oidc/callback", server.address());
        let mut child = Command::new(program("oidc-provider")?)
            .arg(redirect)
            .args(people)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let input = child.stdin.take().context("no standard input")?;
        let output = child.stdout.take().context("no standard output")?;
        let mut output = BufReader::new(output).lines();
        let first = output.next_line().await?;
        let identity = serde_json::from_str(&first.context("it says nothing")?)?;
        Ok(Self {
            identity,
            child,
            input,
            output,
        })
    }

    /// The settings of a server that uses it.
    #[must_use]
    pub fn known_to(&self, settings: Settings) -> Settings {
        settings
            .set("ZETTEL_OIDC_ISSUER", &self.identity.issuer)
            .set("ZETTEL_OIDC_CLIENT_ID", &self.identity.client_id)
            .set("ZETTEL_OIDC_CLIENT_SECRET", &self.identity.client_secret)
    }

    /// Somebody at their browser is sent to the provider with `address`, logs in there, and is sent back.
    /// Where the server sends them then.
    ///
    /// # Errors
    ///
    /// Fails if either shows an error page.
    pub async fn log_in(&self, browser: &Person, address: &str, name: &str) -> Result<String> {
        let page = format!("{address}&login_hint={name}");
        let back = browser.follow(&page).await?;
        browser.follow(&back).await
    }

    /// Somebody logs out at the provider, which tells the server.
    ///
    /// # Errors
    ///
    /// Fails if the server does not accept that.
    pub async fn log_out(&mut self, name: &str, server: &Settings) -> Result<()> {
        let told = format!("http://{}/api/auth/sso/oidc/logout", server.address());
        let status = self.tell(&format!("logout {name} {told}")).await?;
        ensure!(status == "204", "the server answered {status}");
        Ok(())
    }

    /// Changes the groups of somebody, written as `name:group,group`. As with a real provider, nobody hears of
    /// it before they sign in again.
    ///
    /// # Errors
    ///
    /// Fails if it has ended.
    pub async fn change(&mut self, person: &str) -> Result<()> {
        let answer = self.tell(&format!("person {person}")).await?;
        ensure!(answer == "done", "the provider answered {answer}");
        Ok(())
    }

    async fn tell(&mut self, line: &str) -> Result<String> {
        self.input.write_all(format!("{line}\n").as_bytes()).await?;
        self.output.next_line().await?.context("it has ended")
    }

    /// Ends it, as if it had crashed.
    ///
    /// # Errors
    ///
    /// Fails if it has ended.
    pub async fn kill(mut self) -> Result<()> {
        Ok(self.child.kill().await?)
    }
}
