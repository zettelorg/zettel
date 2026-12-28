//! The way out: what somebody can open as files in one archive, by `ztl` and by the API, from a server that
//! runs, and opened again. And an export that is on its way when its reader leaves, or the server stops.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read as _};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json as value};
use tokio::net::TcpStream;
use zettel_api::{ApiErrorCode, PageId, ParentRef, TokenScope};
use zettel_e2e::{Member, Stage, refused, shell, until};

use crate::command_line::json;
use crate::files::slow::Slow;
use crate::files::{CHUNK, content, upload};

/// An archive that was opened again.
struct Unpacked {
    /// In the order in which they were written.
    names: Vec<String>,
    entries: BTreeMap<String, Vec<u8>>,
}

impl Unpacked {
    fn read(archive: &[u8]) -> Result<Self> {
        let mut archive = zip::ZipArchive::new(Cursor::new(archive))?;
        let (mut names, mut entries) = (Vec::new(), BTreeMap::new());
        for number in 0..archive.len() {
            let mut entry = archive.by_index(number)?;
            let name = entry.name()?.into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            names.push(name.clone());
            entries.insert(name, bytes);
        }
        Ok(Self { names, entries })
    }

    fn json(&self, name: &str) -> Result<Value> {
        let entry = self.entries.get(name);
        let entry = entry.with_context(|| format!("no {name} in {:?}", self.names))?;
        Ok(serde_json::from_slice(entry)?)
    }

    /// What Zettel reads back, which is written last: an archive without it is not whole.
    fn manifest(&self) -> Result<Value> {
        let last = self.names.last().map(String::as_str);
        ensure!(last == Some("zettel/export.json"), "{:?}", self.names);
        self.json("zettel/export.json")
    }

    /// The pages that have a file for Zettel.
    fn pages(&self) -> Result<BTreeSet<PageId>> {
        let names = self.names.iter();
        let ids =
            names.filter_map(|name| name.strip_prefix("zettel/pages/")?.strip_suffix(".json"));
        ids.map(|id| Ok(PageId(id.parse()?))).collect()
    }

    fn text(&self, name: &str) -> Result<&str> {
        let entry = self.entries.get(name);
        let entry = entry.with_context(|| format!("no {name} in {:?}", self.names))?;
        Ok(std::str::from_utf8(entry)?)
    }
}

/// Every page that somebody can open.
async fn opens(who: &Member) -> Result<BTreeSet<PageId>> {
    Ok(who.tree().await?.into_iter().map(|page| page.id).collect())
}

#[tokio::test]
async fn what_somebody_can_open_is_exported_and_opened_again() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (member, guest) = (stage.member(&a.member)?, stage.member(&a.guest)?);
    let space = ParentRef::Space {
        space_id: stage.pages.team.id,
    };
    let trip = member.write_page(space, "Trip").await?;
    let below = ParentRef::Page { page_id: trip };
    let list = member.write_page(below, "Packing list").await?;
    let map = content(CHUNK + 1);
    let file = upload(&member, trip, map.clone()).await?;

    // A program with a token, at a shell.
    let token = member.make_token("Backup", TokenScope::Write).await?;
    let home = shell()?;
    let login = format!("login --server {} --token-file -", stage.server.url());
    let signed_in = home.run_with(&login, token.secret.expose()).await?;
    ensure!(signed_in.code == 0, "{signed_in:?}");
    let page = trip.0.to_string();
    let write = [
        "pages",
        "write",
        &page,
        "--mode",
        "append",
        "--markdown",
        "Bring the map.",
    ];
    let written = home.run_words(&write, "").await?;
    ensure!(written.code == 0, "{written:?}");

    let to = home.path("family.zip");
    let said: Value = json(&home, &format!("export {}", to.display())).await?;
    let archive = std::fs::read(&to)?;
    assert_eq!(
        said,
        value!({ "file": to.display().to_string(), "bytes": archive.len() })
    );
    let export = Unpacked::read(&archive)?;
    let manifest = export.manifest()?;
    assert_eq!(manifest["format"], "zettel-export");
    assert_eq!(manifest["version"], 1);
    assert_eq!(manifest["content"], "markdown");
    assert_eq!(manifest["exported"], value!({ "what": "workspace" }));
    assert_eq!(manifest["left_out"], value!([]));
    // All that they can open, and nothing else.
    let theirs = opens(&member).await?;
    assert_eq!(export.pages()?, theirs);
    assert_eq!(manifest["counts"]["pages"], theirs.len());
    assert_eq!(manifest["counts"]["files"], 1);
    assert_eq!(manifest["counts"]["file_bytes"], map.len());

    // The page as people read it, as Zettel reads it, and its file in the folder for the files of the page.
    let record = export.json(&format!("zettel/pages/{}.json", trip.0))?;
    assert_eq!(record["title"], "Trip");
    let path = record["path"].as_str().context("no path")?;
    assert!(path.ends_with("/Trip.md"), "{path}");
    let markdown = export.text(path)?;
    assert!(markdown.starts_with("---\ntitle: \"Trip\"\n"), "{markdown}");
    assert!(markdown.contains("Bring the map."), "{markdown}");
    assert_eq!(record["content"]["state"], "whole");
    let [stored] = &record["files"].as_array().context("no files")?[..] else {
        anyhow::bail!("{record}");
    };
    assert_eq!(stored["id"], file.id.0.to_string());
    let beside = stored["path"].as_str().context("no path")?;
    assert_eq!(beside, path.replace("Trip.md", "Trip/_files/whole.bin"));
    assert!(
        export.entries.get(beside) == Some(&map),
        "the file is not as it was sent"
    );
    let below = export.json(&format!("zettel/pages/{}.json", list.0))?;
    assert_eq!(
        below["path"],
        path.replace("Trip.md", "Trip/Packing list.md")
    );
    assert_eq!(below["parent_id"], page);

    // The same to read in a browser, of one page with what is below it.
    let line = format!(
        "export --overwrite --format html --page {page} {}",
        to.display()
    );
    json::<Value>(&home, &line).await?;
    let export = Unpacked::read(&std::fs::read(&to)?)?;
    assert_eq!(export.manifest()?["content"], "html");
    assert_eq!(export.pages()?, BTreeSet::from([trip, list]));
    assert!(export.text("Trip.html")?.contains("Bring the map."));
    assert!(export.text("index.html")?.contains("Packing list"));

    // A guest gets their pages, by the API, and nothing of a page that they cannot open.
    let hers = opens(&guest).await?;
    ensure!(!hers.is_empty() && !hers.contains(&trip), "{hers:?}");
    let archive = guest.call("download_workspace_export", &[]).bytes().await?;
    let export = Unpacked::read(&archive)?;
    assert_eq!(export.pages()?, hers);
    assert_eq!(export.manifest()?["left_out"], value!([]));
    assert!(
        !export.names.iter().any(|name| name.contains("Trip")),
        "{:?}",
        export.names
    );
    let closed = guest.call("download_page_export", &[&trip]).bytes().await;
    assert_eq!(refused(closed)?, ApiErrorCode::NotFound);
    let nowhere = guest.call("download_page_export", &[&PageId::generate()]);
    assert_eq!(refused(nowhere.bytes().await)?, ApiErrorCode::NotFound);
    stage.end().await
}

/// 80 MiB. Somebody who reads four a second has half of it when they are looked at again, and the network
/// holds some more.
const SIZE: usize = 320 * CHUNK;
const MOST: usize = SIZE / 4 * 3;

#[tokio::test]
async fn an_export_ends_soon_after_its_reader_has_left() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let (owner, leaves) = (stage.member(&a.owner)?, stage.member(&a.member)?);
    upload(&owner, stage.pages.root, content(SIZE)).await?;
    let mut exports = Vec::new();
    for who in [&leaves, &owner] {
        let mut export = Slow::export(who).await?;
        assert_eq!(export.status().await?, 200);
        export.trickle(CHUNK).await?;
        exports.push(export);
    }
    owner.call("remove_member", &[&a.member.id]).done().await?;
    let [mut gone, mut still_there] = <[Slow; 2]>::try_from(exports).ok().context("two")?;
    let (gone, still) = tokio::try_join!(gone.trickle(SIZE), still_there.trickle(MOST))?;
    assert!(gone < MOST, "{gone} bytes after leaving");
    assert!(still >= MOST, "{still} bytes for the owner");
    stage.end().await
}

#[tokio::test]
async fn a_server_that_is_told_to_stop_does_not_wait_for_an_export() -> Result<()> {
    let mut stage = Stage::new().await?;
    let owner = stage.member(&stage.world.a.owner)?;
    upload(&owner, stage.pages.root, content(SIZE)).await?;
    let mut export = Slow::export(&owner).await?;
    assert_eq!(export.status().await?, 200);
    export.trickle(CHUNK).await?;
    let address = stage.server.settings().address();
    let began = Instant::now();
    stage.server.terminate()?;
    until("it is closed", async || {
        Ok(TcpStream::connect(address).await.is_err())
    })
    .await?;
    // Whoever reads it sees that it is not whole: the connection ends in the middle.
    let got = export.rest().await?;
    assert!(got < SIZE, "{got} bytes");
    let ended = stage.server.ends().await?;
    assert!(ended.success(), "{ended}");
    assert!(
        began.elapsed() < Duration::from_secs(8),
        "{:?}",
        began.elapsed()
    );
    stage.db.close().await
}
