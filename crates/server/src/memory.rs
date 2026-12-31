//! How much memory this process may use.
//!
//! A container is killed when it takes more than it may, and everybody on it is out. So the server finds out what
//! that is, and stays below: see `collab/memory`.

use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context as _, ensure};

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

/// Bytes that this process may use in all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Memory(usize);

impl Memory {
    /// Less than this is of no use: a page of a few megabytes could not be opened.
    const LEAST: Self = Self(256 * MIB);
    /// For a system that does not tell.
    const UNKNOWN: Self = Self(1024 * MIB);

    #[must_use]
    pub const fn from_mib(mib: usize) -> Self {
        Self(mib * MIB)
    }

    #[must_use]
    pub const fn bytes(self) -> usize {
        self.0
    }

    /// What is left of it when somebody has taken so many bytes.
    #[must_use]
    pub(crate) const fn without(self, bytes: usize) -> Self {
        Self(self.0.saturating_sub(bytes))
    }

    /// Reads a setting such as `800MiB` or `2GiB`, or `2Gi` as Kubernetes writes it, or `2g` as Docker does.
    pub(crate) fn parse(raw: &str) -> anyhow::Result<Self> {
        let raw = raw.trim();
        let digits = raw.trim_end_matches(|c: char| !c.is_ascii_digit());
        let unit = raw[digits.len()..].trim().to_ascii_lowercase();
        let unit = match unit.as_str() {
            "m" | "mb" | "mi" | "mib" => MIB,
            "g" | "gb" | "gi" | "gib" => 1024 * MIB,
            _ => 0,
        };
        ensure!(
            unit > 0,
            "ZETTEL_MEMORY={raw:?} must be a number with MiB or GiB, such as 2GiB"
        );
        let number: usize = digits
            .parse()
            .with_context(|| format!("ZETTEL_MEMORY={raw:?} must begin with a whole number"))?;
        let bytes = number.checked_mul(unit).map(Self);
        let bytes = bytes.filter(|bytes| *bytes >= Self::LEAST);
        bytes.with_context(|| format!("ZETTEL_MEMORY={raw:?} must be at least 256MiB"))
    }

    /// The limit of the container that this process is in, or of any group around it, or else what the machine
    /// has.
    #[must_use]
    pub fn of_this_process() -> Self {
        Self::found_below(Path::new("/"))
    }

    /// The limit that the system tells, if this is more.
    pub(crate) fn is_more_than(self) -> Option<usize> {
        limit_below(Path::new("/")).filter(|limit| self.0 > *limit)
    }

    /// The same with `/proc` and `/sys` in another folder.
    fn found_below(root: &Path) -> Self {
        let limit = limit_below(root);
        limit.map_or(Self::UNKNOWN, |bytes| Self(bytes).max(Self::LEAST))
    }
}

/// What the groups around the process may use, or else what the machine has, as far as the system tells.
fn limit_below(root: &Path) -> Option<usize> {
    let groups = fs::read_to_string(root.join("proc/self/cgroup")).unwrap_or_default();
    let limits = groups.lines().filter_map(|line| limit_of(root, line));
    let machine = fs::read_to_string(root.join("proc/meminfo"));
    let machine = machine.ok().and_then(|text| total(&text));
    limits.chain(machine).min()
}

/// The least limit of the group that a line of `/proc/self/cgroup` names, and of those around it.
fn limit_of(root: &Path, line: &str) -> Option<usize> {
    let mut parts = line.splitn(3, ':').skip(1);
    let (controllers, group) = (parts.next()?, parts.next()?);
    // Version 2 has one tree for everything, which is named by nothing.
    let (tree, file) = if controllers.is_empty() {
        ("sys/fs/cgroup", "memory.max")
    } else if controllers.split(',').any(|name| name == "memory") {
        ("sys/fs/cgroup/memory", "memory.limit_in_bytes")
    } else {
        return None;
    };
    // In a container the path can be the one that the machine has for it, which is not there. The container's
    // own limit is at the top then.
    let group: PathBuf = Path::new(group)
        .components()
        .filter(|part| matches!(part, Component::Normal(_)))
        .collect();
    let around = group.ancestors().map(|group| root.join(tree).join(group));
    let limits = around.filter_map(|group| fs::read_to_string(group.join(file)).ok());
    // No limit is `max`, or a number that is larger than any machine.
    limits.filter_map(|limit| limit.trim().parse().ok()).min()
}

/// `MemTotal` of `/proc/meminfo`.
fn total(meminfo: &str) -> Option<usize> {
    let line = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    let kib: usize = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kib.checked_mul(KIB)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A folder with these files in it, and nothing else.
    struct Root(PathBuf);

    impl Root {
        fn new(files: &[(&str, &str)]) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("zettel-memory-{}-{number}", std::process::id());
            let root = std::env::temp_dir().join(name);
            for (path, text) in files {
                let path = root.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            Self(root)
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const MACHINE: (&str, &str) = (
        "proc/meminfo",
        "MemTotal:       16384000 kB\nMemFree: 1 kB\n",
    );
    const MACHINE_BYTES: usize = 16_384_000 * KIB;

    fn found(files: &[(&str, &str)]) -> usize {
        let root = Root::new(files);
        Memory::found_below(&root.0).bytes()
    }

    #[test]
    fn the_least_limit_around_the_process_counts() {
        let v2 = ("proc/self/cgroup", "0::/user.slice/zettel.service\n");
        let own = "sys/fs/cgroup/user.slice/zettel.service/memory.max";
        let around = "sys/fs/cgroup/user.slice/memory.max";
        let cases = [
            (vec![MACHINE, v2, (own, "1073741824\n")], 1 << 30),
            (
                vec![MACHINE, v2, (own, "max\n"), (around, "2147483648\n")],
                2 << 30,
            ),
            (vec![MACHINE, v2, (own, "max\n")], MACHINE_BYTES),
            (vec![MACHINE, v2, (own, "99999999999999\n")], MACHINE_BYTES),
            // In a container, which sees its own group as the top.
            (
                vec![
                    MACHINE,
                    ("proc/self/cgroup", "0::/\n"),
                    ("sys/fs/cgroup/memory.max", "536870912\n"),
                ],
                512 * MIB,
            ),
            // Version 1, with a path that only the machine has.
            (
                vec![
                    MACHINE,
                    (
                        "proc/self/cgroup",
                        "5:cpu,cpuacct:/x\n4:memory:/docker/abc\n0::/x\n",
                    ),
                    ("sys/fs/cgroup/memory/memory.limit_in_bytes", "805306368\n"),
                ],
                768 * MIB,
            ),
            (vec![MACHINE], MACHINE_BYTES),
            (vec![], 1 << 30),
            // It would not run at all with what is left of so little.
            (vec![MACHINE, v2, (own, "1048576\n")], 256 * MIB),
        ];
        for (files, expected) in cases {
            assert_eq!(found(&files), expected, "{files:?}");
        }
    }

    #[test]
    fn a_setting_has_a_unit_and_is_not_too_little() {
        for (raw, mib) in [
            ("800MiB", 800),
            ("2G", 2048),
            (" 2 GiB ", 2048),
            ("512MB", 512),
            ("2Gi", 2048),
            ("512Mi", 512),
            ("2g", 2048),
            ("800m", 800),
        ] {
            assert_eq!(Memory::parse(raw).unwrap(), Memory::from_mib(mib), "{raw}");
        }
        for raw in [
            "2",
            "GiB",
            "-1GiB",
            "1.5GiB",
            "100MiB",
            "2TiB",
            "99999999999999999999GiB",
            "99999999999999999GiB",
        ] {
            let error = Memory::parse(raw).unwrap_err().to_string();
            assert!(error.contains("ZETTEL_MEMORY"), "{raw}: {error}");
        }
    }

    #[test]
    fn this_machine_tells() {
        assert!(Memory::of_this_process() >= Memory::LEAST);
        assert_eq!(Memory(0).is_more_than(), None);
        assert!(Memory(usize::MAX).is_more_than().is_some());
    }
}
