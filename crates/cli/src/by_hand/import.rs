//! `ztl import`: a file or a folder with notes goes to the server, which says what it would make of it.

mod folder;

use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Arg, ArgMatches, Command, value_parser};
use reqwest::Method;
use time::OffsetDateTime;
use tokio::time::sleep;
use zettel_api::{EarlierFolderChoice, FileName, Import, ImportStatus};
use zettel_ops::Catalog;

use self::folder::Packed;
use super::login::to_json;
use crate::aftermath::Aftermath;
use crate::arguments::WORKSPACE;
use crate::client::{Client, ClientError, Delivered, GET_IMPORT, Outgoing, Payload, Repeat};
use crate::credentials::{self, Wanted};
use crate::output::{Form, remark};
use crate::path::{ApiPath, Segment};
use crate::problem::Problem;
use crate::profile::Target;
use crate::{done_before, workspace};

const FILE: &str = "file";
const NAME: &str = "name";

/// The route that takes the file. [`INSTEAD`](super::INSTEAD) names this command for it.
const ROUTE: &str = "upload_import";

/// How long to wait before the server is asked again whether it has read the file: longer each time, and never longer
/// than the last of these.
const PAUSES: [Duration; 4] = [
    Duration::from_millis(100),
    Duration::from_millis(300),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

pub(super) fn command() -> Command {
    Command::new("import")
        .about("Sends a folder of notes or an export, and shows what would become of it")
        .long_about(
            "Sends a file or a folder, waits until the server has read it, and shows what it would make of it: how \
             many pages, which tags, and what is left out.\n\nNothing is a page before you say so with \
             `ztl imports start`. The server finds out by itself what it is: a folder with notes in Markdown, also a \
             vault of Obsidian, a ZIP of one, an export of Notion, one of Trilium with its notes as HTML, or one of Zettel, also of \
             another server, which `ztl export` makes. Of a folder, hidden files stay here. It needs \
             `ztl login --password`.",
        )
        .after_help("ztl import ~/Notes\nztl import family.zip\nztl imports start <IMPORT> --parent.in space --parent.space-id <SPACE> --tags cooking --unlinked-attachments append")
        .arg(
            Arg::new(FILE)
                .required(true)
                .value_name("FILE")
                .value_parser(value_parser!(PathBuf))
                .help("The ZIP that was exported, or a folder with notes"),
        )
        .arg(
            Arg::new(NAME)
                .long(NAME)
                .value_name("NAME")
                .help("What the file is called there, if not as it is here"),
        )
}

/// What the file is called in the list of imports.
fn name(file: &Path, given: Option<&String>) -> Result<FileName, Problem> {
    let own = || {
        file.file_name()
            .map(|name| name.to_string_lossy().into_owned())
    };
    let own = || {
        own().map(|name| {
            if file.is_dir() {
                format!("{name}.zip")
            } else {
                name
            }
        })
    };
    let name = given.cloned().or_else(own).unwrap_or_default();
    FileName::try_from(name)
        .map_err(|error| Problem::usage(format!("{error}: say another --{NAME}")))
}

pub(super) async fn run(
    catalog: &Catalog,
    matches: &ArgMatches,
    form: Form,
) -> Result<(), Problem> {
    let file = matches.get_one::<PathBuf>(FILE);
    let file = file.ok_or_else(|| Problem::usage("say the FILE that was exported"))?;
    // `.` has a name as well.
    let whole = std::path::absolute(file).unwrap_or_else(|_nowhere| file.clone());
    let name = name(&whole, matches.get_one(NAME))?;
    let about = tokio::fs::metadata(file).await;
    let about = about.map_err(Problem::here(format!("cannot read {}", file.display())))?;
    if !about.is_file() && !about.is_dir() {
        return Err(Problem::usage(format!("{} is no file", file.display())));
    }
    let operation = catalog.find(ROUTE).ok_or(ClientError::NoRoute(ROUTE))?;
    let target = Target::find(matches)?;
    let credential = credentials::find(&target, Wanted::by(operation))?;
    let client = Client::new(target.server.clone(), credential.clone(), catalog)?;
    let workspace = workspace::id(&client, &target, credential.as_ref()).await?;
    // It is there until the end of this command.
    let packed = match about.is_dir() {
        true => Some(Packed::of(file).await?),
        false => None,
    };
    let (path, bytes) = packed
        .as_ref()
        .map_or((file.as_path(), about.len()), |packed| {
            (packed.path(), packed.bytes())
        });
    let places = [(WORKSPACE, workspace)];
    let mut url = target.server.at(&ApiPath::of(&operation.path, &places)?);
    url.query_pairs_mut().append_pair(NAME, name.as_str());
    let outgoing = Outgoing {
        method: Method::POST,
        url,
        body: Payload::File {
            path: path.to_owned(),
            bytes,
        },
        repeat: Repeat::of(operation),
    };
    let after = Aftermath::of(catalog, operation, &places);
    // Only the file may take long. Whatever else is asked has the time that every request has.
    let uploader = Client::for_an_upload(target.server.clone(), credential, catalog)?;
    let delivered = uploader.exchange(&outgoing).await;
    let reply = match delivered.map_err(|error| after.unanswered(error))? {
        Delivered::Answered(reply) => reply,
        Delivered::DoneBefore(refusal) => {
            let route = Some((catalog.schemas(), operation));
            return done_before::tell(refusal, route, form, &after);
        }
    };
    let import = client.json(&reply)?;
    let import: Import = serde_json::from_str(&import).map_err(|error| {
        let why = error.to_string();
        ClientError::NotUnderstood { id: ROUTE, why }
    })?;
    let [(_, workspace)] = places;
    let import = read(&client, workspace, import).await?;
    may_go_on(&import)?;
    form.answer(&to_json(&import)?)?;
    let id = import.id.0;
    tell_earlier(&import);
    remark(&format!(
        "Nothing is a page yet. `ztl imports start {id}` makes the pages, and `ztl imports cancel {id}` forgets the file."
    ));
    Ok(())
}

/// Says that the folder can have been imported before, because the answer to that is to be given with the start.
fn tell_earlier(import: &Import) {
    let ImportStatus::Ready {
        earlier: Some(earlier),
        ..
    } = &import.status
    else {
        return;
    };
    let day = OffsetDateTime::from(earlier.at).date();
    let notes = earlier.go_on.existing;
    remark(&match earlier.proposal {
        EarlierFolderChoice::GoOn => format!(
            "This looks like the folder that was imported on {day}. The import goes on with that: {notes} notes have their \
             page, and new ones go beside and below those, where whoever can open those can open them. With \
             `--earlier-folder as_new` every note gets a new page."
        ),
        EarlierFolderChoice::AsNew => format!(
            "This can be the folder that was imported on {day}, but most of it says something else. Every note gets a new \
             page. With `--earlier-folder go_on` the {notes} notes that have a page keep it, and new ones go beside and below \
             those, where whoever can open those can open them."
        ),
    });
}

/// Waits until the server has read all of the file.
async fn read(
    client: &Client<'_>,
    workspace: Segment,
    mut import: Import,
) -> Result<Import, Problem> {
    let places = [
        (WORKSPACE, workspace),
        ("import_id", Segment::new(&import.id.0.to_string())?),
    ];
    let longest = PAUSES.last().copied().unwrap_or_default();
    let mut pauses = PAUSES.into_iter().chain(std::iter::repeat(longest));
    let id = import.id.0;
    remark(&format!(
        "The server reads the file. Ctrl-C ends the waiting, and not the reading: `ztl imports get {id}` shows how far it is."
    ));
    while matches!(
        import.status,
        ImportStatus::Uploading | ImportStatus::Analysing
    ) {
        sleep(pauses.next().unwrap_or(longest)).await;
        import = client.send(&GET_IMPORT, &places, &()).await?;
    }
    Ok(import)
}

/// Fails if the import is over already.
fn may_go_on(import: &Import) -> Result<(), Problem> {
    match &import.status {
        ImportStatus::Failed { problem, .. } => Err(Problem::Other(format!(
            "the server cannot import this file: {}",
            problem.as_str()
        ))),
        ImportStatus::Cancelled { .. } => Err(Problem::Other(
            "somebody has cancelled the import".to_owned(),
        )),
        ImportStatus::Uploading
        | ImportStatus::Analysing
        | ImportStatus::Ready { .. }
        | ImportStatus::Running { .. }
        | ImportStatus::Done { .. } => Ok(()),
    }
}
