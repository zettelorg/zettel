//! `zettel verify`: says whether every page opens, every file is whole, and every key of a provider and every
//! address of a public link that is kept opens.

use std::io::Write as _;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use zettel_api::{WorkspaceId, WorkspaceSlug};
use zettel_db::{Db, is_unreadable};
use zettel_server::verify::{News, Verified, verify};
use zettel_server::{Config, SecretKeys};

use super::words;

/// 1 is for damage that was found, and for nothing else.
const DAMAGED: u8 = 1;
const COULD_NOT_LOOK: u8 = 2;

const USAGE: &str = "usage: zettel verify, or zettel verify --workspace <its address>";

/// Between two lines that say how far it is.
const PROGRESS_EVERY: Duration = Duration::from_secs(5);

/// How many damaged things are named. A database that has lost more is not repaired page by page.
const NAMED: u32 = 100;

/// What was found goes to stdout, and how far it is to stderr.
pub(crate) async fn run(arguments: &[String]) -> ExitCode {
    match look(arguments).await {
        Ok(found) if found.is_whole() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(DAMAGED),
        Err(error) => {
            let is_damaged = is_unreadable(error.as_ref());
            let advice = if is_damaged { words::DISK_FAILS } else { "" };
            // Nothing can be done if that fails too.
            let _ = write!(
                std::io::stderr(),
                "This could not be looked at to the end: {error:#}\n{advice}"
            );
            ExitCode::from(if is_damaged { DAMAGED } else { COULD_NOT_LOOK })
        }
    }
}

async fn look(arguments: &[String]) -> Result<Verified> {
    let slug = read(arguments)?;
    let url = Config::database_url_from_env()?;
    let secret_key = Config::secret_key_from_env()?;
    let db = zettel_db::connect_to_inspect(url.expose()).await?;
    let looked = look_through(&db, slug, secret_key.as_ref()).await;
    db.close().await;
    looked
}

fn read(arguments: &[String]) -> Result<Option<WorkspaceSlug>> {
    match arguments {
        [] => Ok(None),
        [option, slug] if option == "--workspace" => Ok(Some(slug.clone().try_into()?)),
        _ => bail!(USAGE),
    }
}

async fn look_through(
    db: &Db,
    slug: Option<WorkspaceSlug>,
    secret_key: Option<&SecretKeys>,
) -> Result<Verified> {
    let workspace = match slug {
        None => None,
        Some(slug) => Some(find(db, &slug).await?),
    };
    let mut teller = Teller::new();
    let found = verify(db, workspace, secret_key, |news| teller.tell(&news)).await?;
    teller.outcome?;
    write!(std::io::stdout(), "{}", words::summary(&found))?;
    Ok(found)
}

async fn find(db: &Db, slug: &WorkspaceSlug) -> Result<WorkspaceId> {
    let found = db.workspace_at(slug).await?;
    found.with_context(|| format!("there is no workspace with the address {:?}", slug.as_str()))
}

/// Writes what is found, as it is found.
struct Teller {
    last_progress: Instant,
    named: u32,
    /// Of what the server makes anew by itself. It takes no place from what somebody has to mend.
    meanings: u32,
    /// Whether everything could be written. What was found is of no use if nobody reads it.
    outcome: std::io::Result<()>,
}

impl Teller {
    fn new() -> Self {
        Self {
            last_progress: Instant::now(),
            named: 0,
            meanings: 0,
            outcome: Ok(()),
        }
    }

    fn tell(&mut self, news: &News) {
        let line = words::line(news);
        match news {
            News::DamagedMeaning { .. } => {
                self.meanings += 1;
                if self.meanings <= NAMED {
                    self.write(&line);
                }
            }
            News::Tables { .. } | News::Pages { .. } | News::Files { .. } => {
                if self.last_progress.elapsed() >= PROGRESS_EVERY {
                    self.last_progress = Instant::now();
                    // Somebody who does not want to know has closed it.
                    let _ = writeln!(std::io::stderr(), "{line}");
                }
            }
            News::DamagedTable { .. }
            | News::DamagedPage { .. }
            | News::DamagedFile { .. }
            | News::DamagedKey { .. }
            | News::DamagedAddress { .. }
            | News::DamagedComment(_)
            | News::DamagedDatabase(_) => {
                self.named += 1;
                if self.named <= NAMED {
                    self.write(&line);
                } else if self.named == NAMED + 1 {
                    self.write("There is more that is damaged, and only counted from here on.");
                }
            }
        }
    }

    fn write(&mut self, line: &str) {
        let written = writeln!(std::io::stdout(), "{line}");
        if self.outcome.is_ok() {
            self.outcome = written;
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;
    use zettel_api::PageId;

    use super::*;

    #[test]
    fn what_the_server_makes_anew_takes_no_place_from_what_is_damaged() {
        let mut teller = Teller::new();
        let page = PageId(Uuid::nil());
        for _ in 0..=NAMED {
            teller.tell(&News::DamagedMeaning { page });
        }
        assert_eq!((teller.meanings, teller.named), (NAMED + 1, 0));
    }
}
