//! A sign-in provider as a process of its own.

use std::process::Stdio;

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use zettel_api::{SsoRedirect, StartSso};

use crate::programs::program;
use crate::{CallError, Person, Settings, typed};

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
    /// Starts one for the server with these settings. It knows `people`, each written as `name:group,group`, or as
    /// `name:group,group:email` for somebody with an address of their own.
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

    /// What the provider's button on the sign-in page does: where it sends the browser, which is to the provider.
    /// `return_to` is where they want to be afterwards.
    ///
    /// # Errors
    ///
    /// Fails if the server refuses, or does not answer.
    pub async fn button(browser: &Person, return_to: &str) -> Result<String, CallError> {
        let start = StartSso::SignIn {
            return_to: typed(return_to)?,
        };
        let start = browser.call("start_sso_sign_in", &[&"oidc"]).body(&start);
        Ok(start.get::<SsoRedirect>().await?.url)
    }

    /// Somebody signs in at a new browser, by way of the provider. At which browser, and where the server at
    /// `server` sends them in the end.
    ///
    /// # Errors
    ///
    /// Fails if either shows an error page, or they end up at another server.
    pub async fn sign_in(
        &self,
        server: String,
        name: &str,
        return_to: &str,
    ) -> Result<(Person, String)> {
        let browser = Person::stranger(server.clone())?;
        let address = Self::button(&browser, return_to).await?;
        let landed = self.log_in(&browser, &address, name).await?;
        let path = landed.strip_prefix(&server);
        let path = path.with_context(|| format!("another server: {landed}"))?;
        Ok((browser, path.to_owned()))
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
    /// it before they sign in again, or somebody asks.
    ///
    /// # Errors
    ///
    /// Fails if it has ended.
    pub async fn change(&mut self, person: &str) -> Result<()> {
        self.have_done(&format!("person {person}")).await
    }

    /// Tells it to do one of the things that `oidc-provider` lists, such as `deactivate cleo`.
    ///
    /// # Errors
    ///
    /// Fails if it does not know that, or has ended.
    pub async fn have_done(&mut self, what: &str) -> Result<()> {
        let answer = self.tell(what).await?;
        ensure!(answer == "done", "the provider answered {answer}");
        Ok(())
    }

    /// Has it send its list `times` times, whatever becomes of the server meanwhile. How often that went through.
    ///
    /// # Errors
    ///
    /// Fails if it has ended.
    pub async fn keep_sending(&mut self, times: u32) -> Result<u32> {
        Ok(self.tell(&format!("keep-sending {times}")).await?.parse()?)
    }

    /// How often somebody asked for tokens so far.
    ///
    /// # Errors
    ///
    /// Fails if it has ended.
    pub async fn asked(&mut self) -> Result<u32> {
        Ok(self.tell("asked").await?.parse()?)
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
