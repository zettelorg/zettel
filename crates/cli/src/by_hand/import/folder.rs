//! A folder with notes as one ZIP, which is what the server takes.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use time::OffsetDateTime;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::output::{note, remark};
use crate::problem::Problem;

/// By this folder the server knows a vault of Obsidian. Of what is in it nothing is sent.
const OF_OBSIDIAN: &str = ".obsidian";

/// A file of this size and more can be larger than the older kind of ZIP takes.
const LARGE: u64 = 1 << 31;

/// A ZIP that is there for as long as this is, in the folder for such files.
#[derive(Debug)]
pub(super) struct Packed {
    path: PathBuf,
    bytes: u64,
}

impl Drop for Packed {
    fn drop(&mut self) {
        // The system does it as well, later.
        let _is_gone = fs::remove_file(&self.path);
    }
}

impl Packed {
    /// Packs everything in a folder but what is hidden and what is no file: a link could lead out of it.
    pub(super) async fn of(folder: &Path) -> Result<Self, Problem> {
        remark(&format!("Packing {}.", folder.display()));
        let from = folder.to_owned();
        let packed = tokio::task::spawn_blocking(move || Self::pack(&from)).await;
        let packed = packed.unwrap_or_else(|gone| Err(io::Error::other(gone)));
        packed.map_err(Problem::here(format!("cannot pack {}", folder.display())))
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    fn pack(folder: &Path) -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!("ztl-{}.zip", Uuid::new_v4()));
        let mut packed = Self { path, bytes: 0 };
        let mut packing = Packing {
            zip: ZipWriter::new(new_file(&packed.path)?),
            open: vec![(folder.to_owned(), String::new())],
            left_out: 0,
        };
        while let Some((folder, inside)) = packing.open.pop() {
            let mut entries: Vec<fs::DirEntry> =
                fs::read_dir(&folder)?.collect::<Result<_, _>>()?;
            entries.sort_by_key(fs::DirEntry::file_name);
            for entry in entries {
                packing.entry(&entry, &inside)?;
            }
        }
        packing.zip.finish()?.sync_all()?;
        packed.bytes = fs::metadata(&packed.path)?.len();
        if packing.left_out > 0 {
            let count = packing.left_out;
            note(&format!(
                "Left out: {count} hidden files, links and the like."
            ));
        }
        Ok(packed)
    }
}

struct Packing {
    zip: ZipWriter<File>,
    /// Folders that are still to be gone through, each with its name in the ZIP and a `/` behind it.
    open: Vec<(PathBuf, String)>,
    left_out: usize,
}

impl Packing {
    fn entry(&mut self, entry: &fs::DirEntry, inside: &str) -> io::Result<()> {
        let about = entry.file_type()?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| !name.contains('\\')) else {
            self.left_out += 1;
            return Ok(());
        };
        let path = format!("{inside}{name}");
        if name == OF_OBSIDIAN && about.is_dir() {
            let marker = format!("{path}/app.json");
            self.zip.start_file(marker, SimpleFileOptions::default())?;
        } else if name.starts_with('.') || !(about.is_dir() || about.is_file()) {
            self.left_out += 1;
        } else if about.is_dir() {
            self.open.push((entry.path(), format!("{path}/")));
        } else {
            add(&mut self.zip, &path, &entry.path())?;
        }
        Ok(())
    }
}

/// One that nobody else can read, whatever their rights in that folder are.
fn new_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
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
