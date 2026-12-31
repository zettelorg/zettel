//! A folder with notes as one ZIP, which is what the server takes.

use std::ffi::OsStr;
use std::fs::{self, File, FileType};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use time::OffsetDateTime;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::files::Part;
use crate::output::{note, remark};
use crate::problem::Problem;

/// By this folder the server knows a vault of Obsidian. Of what is in it nothing is sent.
const OF_OBSIDIAN: &str = ".obsidian";

/// A file of this size and more can be larger than the older kind of ZIP takes.
const LARGE: u64 = 1 << 31;

/// How many names of files are said that stay here.
const NAMED: usize = 20;

/// A ZIP that is there for as long as this is, in the folder for such files, and no longer than this program.
#[derive(Debug)]
pub(super) struct Packed {
    part: Part,
    bytes: u64,
}

impl Packed {
    /// Packs everything in a folder but what is hidden and what is no file: a link could lead out of it.
    pub(super) async fn of(folder: &Path) -> Result<Self, Problem> {
        remark(&format!("Packing {}.", folder.display()));
        let from = folder.to_owned();
        let packed = tokio::task::spawn_blocking(move || Self::pack(&from)).await;
        packed.unwrap_or_else(|gone| {
            let gone = io::Error::other(gone);
            Err(Problem::here(format!("cannot pack {}", folder.display()))(
                gone,
            ))
        })
    }

    pub(super) fn path(&self) -> &Path {
        self.part.path()
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    fn pack(folder: &Path) -> Result<Self, Problem> {
        let temporary = std::env::temp_dir();
        let failed = || Problem::here(format!("cannot write into {}", temporary.display()));
        let (part, file) = Part::begin(&temporary, ".zip").map_err(failed())?;
        let mut packing = Packing {
            zip: ZipWriter::new(file),
            open: vec![(folder.to_owned(), String::new())],
            files: 0,
            hidden: 0,
            left_out: Vec::new(),
        };
        while let Some((folder, inside)) = packing.open.pop() {
            packing
                .folder(&folder, &inside)
                .map_err(Problem::here(format!("cannot read {}", folder.display())))??;
        }
        let whole = packing.zip.finish().map_err(io::Error::from);
        let whole = whole.and_then(|file| {
            file.sync_all()?;
            Ok(file.metadata()?.len())
        });
        let bytes = whole.map_err(failed())?;
        remark(&format!(
            "{}, {} as one ZIP.",
            match packing.files {
                1 => "1 file".to_owned(),
                files => format!("{files} files"),
            },
            size(bytes)
        ));
        if packing.hidden > 0 {
            note(&format!(
                "Left out: {} hidden files and folders.",
                packing.hidden
            ));
        }
        packing.left_out.sort_unstable();
        tell_left_out(&packing.left_out);
        Ok(Self { part, bytes })
    }
}

/// So much, for a person.
fn size(bytes: u64) -> String {
    const KIB: u64 = 1 << 10;
    match bytes / KIB {
        0 => format!("{bytes} bytes"),
        kib if kib < KIB => format!("{kib} KiB"),
        kib => format!("{} MiB", kib / KIB),
    }
}

fn tell_left_out(names: &[String]) {
    if names.is_empty() {
        return;
    }
    let shown: Vec<&str> = names.iter().take(NAMED).map(String::as_str).collect();
    let more = match names.len() - shown.len() {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    note(&format!(
        "Left out, because they are links or have names that no ZIP can have: {}{more}.",
        shown.join(", ")
    ));
}

struct Packing {
    zip: ZipWriter<File>,
    /// Folders that are still to be gone through, each with its name in the ZIP and a `/` behind it.
    open: Vec<(PathBuf, String)>,
    files: usize,
    hidden: usize,
    /// What somebody would miss, by its path in the folder.
    left_out: Vec<String>,
}

impl Packing {
    /// Fails for the folder itself, and then for a file in it.
    fn folder(&mut self, folder: &Path, inside: &str) -> io::Result<Result<(), Problem>> {
        let mut entries: Vec<fs::DirEntry> = fs::read_dir(folder)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        let mut entries = entries.iter();
        Ok(entries.try_for_each(|entry| {
            let failed = Problem::here(format!("cannot pack {}", entry.path().display()));
            self.entry(entry, inside).map_err(failed)
        }))
    }

    fn entry(&mut self, entry: &fs::DirEntry, inside: &str) -> io::Result<()> {
        let name = entry.file_name();
        let shown = format!("{inside}{}", name.to_string_lossy());
        match Kind::of(&name, entry.file_type()?) {
            Kind::Settings => {
                let marker = format!("{shown}/app.json");
                self.zip.start_file(marker, SimpleFileOptions::default())?;
            }
            Kind::Hidden => self.hidden += 1,
            Kind::Odd => self.left_out.push(shown),
            Kind::Folder => self.open.push((entry.path(), format!("{shown}/"))),
            Kind::File => {
                add(&mut self.zip, &shown, &entry.path())?;
                self.files += 1;
            }
        }
        Ok(())
    }
}

/// What there is in a folder.
enum Kind {
    Settings,
    Hidden,
    File,
    Folder,
    /// No file, or one with a name that no ZIP can have.
    Odd,
}

impl Kind {
    fn of(name: &OsStr, about: FileType) -> Self {
        if name == OF_OBSIDIAN && about.is_dir() {
            return Self::Settings;
        }
        if name.as_encoded_bytes().starts_with(b".") {
            return Self::Hidden;
        }
        if name.to_str().is_none_or(|name| name.contains('\\')) {
            return Self::Odd;
        }
        match (about.is_dir(), about.is_file()) {
            (true, _) => Self::Folder,
            (false, true) => Self::File,
            (false, false) => Self::Odd,
        }
    }
}

fn add(zip: &mut ZipWriter<File>, name: &str, path: &Path) -> io::Result<()> {
    let mut file = File::open(path)?;
    let about = file.metadata()?;
    let mut options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(about.len() >= LARGE);
    if let Some(changed) = about.modified().ok().and_then(changed) {
        options = options.last_modified_time(changed);
    }
    zip.start_file(name, options)?;
    io::copy(&mut file, zip)?;
    Ok(())
}

/// A time as a ZIP says it: without a zone, for which the server takes UTC. It knows none before 1980.
fn changed(time: SystemTime) -> Option<DateTime> {
    let time = OffsetDateTime::from(time);
    let year = u16::try_from(time.year()).ok()?;
    let day = (time.month().into(), time.day());
    let (hour, minute, second) = time.to_hms();
    DateTime::from_date_and_time(year, day.0, day.1, hour, minute, second).ok()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[test]
    fn a_size_is_short() {
        let sizes = [900, 2_048, 1 << 20, 5_000_000_000].map(size);
        assert_eq!(sizes, ["900 bytes", "2 KiB", "1 MiB", "4768 MiB"]);
    }

    #[test]
    fn a_time_is_the_same_in_a_zip() {
        for (seconds, expected) in [
            (951_825_600, (2000, 2, 29, 12)),
            (1_735_689_600, (2025, 1, 1, 0)),
            (1_798_761_599, (2026, 12, 31, 23)),
        ] {
            let time = changed(UNIX_EPOCH + Duration::from_secs(seconds)).unwrap();
            let found = (time.year(), time.month(), time.day(), time.hour());
            assert_eq!(found, expected);
        }
        assert_eq!(changed(UNIX_EPOCH), None);
    }
}
