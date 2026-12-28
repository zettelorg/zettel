//! `ztl export`: the pages that somebody can open, as files in one ZIP.
//!
//! The archive is written as it comes in, beside the place where it will be, and is there under its name only
//! when all of it has arrived.

use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use serde::Serialize;
use zettel_api::ExportFormat;
use zettel_ops::Catalog;

use super::login::to_json;
use crate::arguments::{WORKSPACE, is_id};
use crate::client::{Client, ClientError, Incoming};
use crate::credentials::{self, Wanted};
use crate::output::{Form, note};
use crate::path::{ApiPath, Segment};
use crate::problem::Problem;
use crate::profile::Target;
use crate::workspace;

const FILE: &str = "file";
const SPACE: &str = "space";
const PAGE: &str = "page";
const FORMAT: &str = "format";
const OVERWRITE: &str = "overwrite";

/// What the server calls an archive.
const ZIP: &str = "application/zip";
/// What the last 22 bytes of an archive begin with: the end of its directory, which has no comment.
const END: &[u8] = b"PK\x05\x06";
const END_LENGTH: usize = 22;

/// The routes that answer with an export. [`INSTEAD`](super::INSTEAD) names this command for each of them.
pub(super) const ROUTES: [&str; 3] = [
    "download_workspace_export",
    "download_space_export",
    "download_page_export",
];

pub(super) fn command() -> Command {
    let formats = ExportFormat::ALL.iter().map(|format| format.as_str());
    Command::new("export")
        .about("Writes the pages that you can open into one ZIP: a workspace, a space or a page")
        .long_about(
            "Writes the pages that you can open into one ZIP: all of a workspace, or one space, or a page \
             with what is below it.\n\nFolders are as the tree is, with the files of a page beside it, and \
             the folder zettel/ has what Markdown and HTML cannot say, so that Zettel can read the export \
             back. The file is there under its name only when all of it has arrived.",
        )
        .after_help("ztl export family.zip\nztl export --page 0192f3a4-5b6c-7d8e-9f00-112233445566 --format html plan.zip")
        .arg(
            Arg::new(FILE)
                .required(true)
                .value_name("FILE")
                .value_parser(value_parser!(PathBuf))
                .help("Where the ZIP is written"),
        )
        .arg(
            Arg::new(SPACE)
                .long(SPACE)
                .value_name("SPACE")
                .conflicts_with(PAGE)
                .help("Only this space, by its id"),
        )
        .arg(
            Arg::new(PAGE)
                .long(PAGE)
                .value_name("PAGE")
                .help("Only this page and what is below it, by its id"),
        )
        .arg(
            Arg::new(FORMAT)
                .long(FORMAT)
                .value_name("FORMAT")
                .value_parser(PossibleValuesParser::new(formats))
                .help("What the pages are written as: markdown if left out"),
        )
        .arg(
            Arg::new(OVERWRITE)
                .long(OVERWRITE)
                .action(ArgAction::SetTrue)
                .help("Put it in the place of a file that is there"),
        )
}

/// What is exported, and the route that does it.
enum Exported {
    Workspace,
    Space(Segment),
    Page(Segment),
}

impl Exported {
    fn chosen(matches: &ArgMatches) -> Result<Self, Problem> {
        let id = |name: &str| -> Result<Option<Segment>, Problem> {
            let Some(id) = matches.get_one::<String>(name) else {
                return Ok(None);
            };
            if !is_id(id) {
                return Err(Problem::usage(format!("--{name} takes an id, not {id:?}")));
            }
            Ok(Some(Segment::new(id)?))
        };
        Ok(match (id(SPACE)?, id(PAGE)?) {
            (Some(space), _) => Self::Space(space),
            (None, Some(page)) => Self::Page(page),
            (None, None) => Self::Workspace,
        })
    }

    fn route(&self) -> &'static str {
        let [workspace, space, page] = ROUTES;
        match self {
            Self::Workspace => workspace,
            Self::Space(_) => space,
            Self::Page(_) => page,
        }
    }

    /// What stands in the address besides the workspace.
    fn place(self) -> Option<(&'static str, Segment)> {
        match self {
            Self::Workspace => None,
            Self::Space(id) => Some(("space_id", id)),
            Self::Page(id) => Some(("page_id", id)),
        }
    }
}

/// What this command answers.
#[derive(Serialize)]
struct Written {
    file: String,
    bytes: u64,
}

pub(super) async fn run(
    catalog: &Catalog,
    matches: &ArgMatches,
    form: Form,
) -> Result<(), Problem> {
    let to = matches.get_one::<PathBuf>(FILE);
    let to = to.ok_or_else(|| Problem::usage("say the FILE that the ZIP is written to"))?;
    let exported = Exported::chosen(matches)?;
    let format = matches.get_one::<String>(FORMAT);
    let format = format.map(|word| ExportFormat::try_from(word.as_str()));
    let format = format
        .transpose()
        .map_err(|unknown| Problem::usage(unknown.to_string()))?;
    if !matches.get_flag(OVERWRITE) && to.symlink_metadata().is_ok() {
        return Err(Problem::usage(format!(
            "there is a file {} already: say --{OVERWRITE} to put the export in its place",
            to.display()
        )));
    }
    let id = exported.route();
    let operation = catalog.find(id).ok_or(ClientError::NoRoute(id))?;
    let target = Target::find(matches)?;
    let credential = credentials::find(&target, Wanted::by(operation))?;
    let client = Client::new(target.server.clone(), credential.clone(), catalog)?;
    let workspace = workspace::id(&client, &target, credential.as_ref()).await?;
    let places: Vec<_> = [(WORKSPACE, workspace)]
        .into_iter()
        .chain(exported.place())
        .collect();
    let path = ApiPath::of(&operation.path, &places)?;
    let mut url = target.server.at(&path);
    if let Some(format) = format {
        url.query_pairs_mut().append_pair(FORMAT, format.as_str());
    }
    let mut incoming = client.download(&url, ZIP).await?;
    let mut unfinished = Unfinished::begin(to)?;
    let bytes = match receive(&mut incoming, &mut unfinished).await {
        Ok(bytes) => bytes,
        Err(problem) => {
            note("The export did not arrive whole, and nothing of it was kept.");
            return Err(problem);
        }
    };
    unfinished.keep()?;
    let file = to.display().to_string();
    form.answer(&to_json(&Written { file, bytes })?)
}

/// Writes all that comes in, and says how much it was. Fails if it is not an archive to its end.
async fn receive(incoming: &mut Incoming, unfinished: &mut Unfinished) -> Result<u64, Problem> {
    let mut bytes = 0_u64;
    let mut end = Vec::new();
    while let Some(piece) = incoming.piece().await? {
        let piece = piece.as_ref();
        unfinished.write(piece)?;
        bytes = bytes.saturating_add(u64::try_from(piece.len()).unwrap_or(u64::MAX));
        end.extend_from_slice(piece);
        let surplus = end.len().saturating_sub(END_LENGTH);
        end.drain(..surplus);
    }
    if end.len() == END_LENGTH && end.starts_with(END) {
        return Ok(bytes);
    }
    Err(Problem::Other(
        "what the server sent is not a whole archive".to_owned(),
    ))
}

/// The archive while it is written, beside the place where it will be. It is gone again unless it is kept.
struct Unfinished {
    file: File,
    path: PathBuf,
    to: PathBuf,
    is_kept: bool,
}

impl Unfinished {
    /// Only its owner reads it: it has what they can open, and others on this machine may not.
    fn begin(to: &Path) -> Result<Self, Problem> {
        let mut name = to.file_name().unwrap_or_default().to_owned();
        name.push(".part");
        let path = to.with_file_name(name);
        let mut options = OpenOptions::new();
        let options = options.write(true).create(true).truncate(true).mode(0o600);
        let file = options.open(&path);
        let file = file.map_err(Problem::here(format!("cannot write {}", path.display())))?;
        Ok(Self {
            file,
            path,
            to: to.to_owned(),
            is_kept: false,
        })
    }

    fn write(&mut self, piece: &[u8]) -> Result<(), Problem> {
        let written = self.file.write_all(piece);
        written.map_err(Problem::here(format!(
            "cannot write {}",
            self.path.display()
        )))
    }

    /// Gives it its name, once it is on the disk.
    fn keep(mut self) -> Result<(), Problem> {
        let stored = self.file.sync_all();
        let stored = stored.and_then(|()| fs::rename(&self.path, &self.to));
        stored.map_err(Problem::here(format!("cannot write {}", self.to.display())))?;
        self.is_kept = true;
        Ok(())
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if !self.is_kept {
            // Whoever finds it later sees by its name what it is.
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use zettel_ops::Answer;

    use super::*;
    use crate::by_hand::{INSTEAD, Instead};

    #[test]
    fn every_export_of_the_server_is_this_command() {
        let catalog = crate::document::catalog().unwrap();
        let exports = catalog
            .operations()
            .iter()
            .filter(|it| it.id.as_str().ends_with("_export"));
        let exports: BTreeSet<&str> = exports.map(|it| it.id.as_str()).collect();
        assert_eq!(exports, BTreeSet::from(ROUTES));
        for id in ROUTES {
            let operation = catalog.find(id).unwrap();
            assert!(matches!(operation.answer, Answer::Bytes(_)), "{id}");
            let formats = operation.parameters.iter().find(|it| it.name == FORMAT);
            assert!(formats.is_some(), "{id} takes no format");
            assert!(INSTEAD.contains(&(id, Instead::Command("export"))), "{id}");
        }
    }
}
