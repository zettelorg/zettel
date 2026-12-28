//! A range of addresses as somebody writes it in a setting. Every setting that has ranges reads them here.

use std::net::IpAddr;
use std::str::FromStr;

use ipnet::IpNet;

/// `192.168.0.0/16`, `fd00::/8`, or one address such as `10.0.0.5`. It is written from its first address on: what
/// comes after the length is nothing, so nobody opens or trusts more than they meant to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Range(IpNet);

/// Why a text is no [`Range`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadRange {
    /// `10.1.2.3/8`: one address with the length of a range.
    #[error(
        "{written:?} is one address with the length of a range: write {range} for the range, or {one} for the one \
         address"
    )]
    HostBits {
        written: String,
        range: IpNet,
        one: IpAddr,
    },
    #[error(
        "{0:?} is not a range such as 192.168.0.0/16 or fd00::/8, or one address such as 10.0.0.5"
    )]
    NoRange(String),
}

impl FromStr for Range {
    type Err = BadRange;

    fn from_str(text: &str) -> Result<Self, BadRange> {
        if let Ok(one) = text.parse::<IpAddr>() {
            // As every address is judged: `::ffff:10.0.0.5` is `10.0.0.5`.
            return Ok(Self(IpNet::from(crate::unwrapped(one))));
        }
        let Ok(written) = text.parse::<IpNet>() else {
            return Err(BadRange::NoRange(text.to_owned()));
        };
        let range = written.trunc();
        if range == written {
            Ok(Self(range))
        } else {
            Err(BadRange::HostBits {
                written: text.to_owned(),
                range,
                one: written.addr(),
            })
        }
    }
}

impl Range {
    #[must_use]
    pub fn contains(&self, ip: IpAddr) -> bool {
        self.0.contains(&ip)
    }

    /// Whether it is this one address and no other.
    #[must_use]
    pub fn is(&self, ip: IpAddr) -> bool {
        self.0 == IpNet::from(ip)
    }

    /// For whoever has ranges of other kinds as well.
    #[must_use]
    pub fn net(&self) -> IpNet {
        self.0
    }
}

/// The ranges in a list with commas. One that is none stops it: nothing works with half of a list.
///
/// # Errors
///
/// The first entry that is no range.
pub fn ranges(list: &str) -> Result<Vec<Range>, BadRange> {
    let entries = list.split(',').map(str::trim);
    let entries = entries.filter(|entry| !entry.is_empty());
    entries.map(str::parse).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_is_written_from_its_first_address() {
        for (text, expected) in [
            ("192.168.0.0/16", "192.168.0.0/16"),
            ("10.0.0.5", "10.0.0.5/32"),
            ("10.0.0.5/32", "10.0.0.5/32"),
            ("fd00::/8", "fd00::/8"),
            ("::1", "::1/128"),
            ("0.0.0.0/0", "0.0.0.0/0"),
        ] {
            let range: Range = text.parse().unwrap();
            assert_eq!(range.net().to_string(), expected, "{text}");
        }
        for (text, right) in [
            (
                "10.1.2.3/8",
                "write 10.0.0.0/8 for the range, or 10.1.2.3 for",
            ),
            (
                "192.168.1.5/16",
                "write 192.168.0.0/16 for the range, or 192.168.1.5 for",
            ),
            ("fd00::1/8", "write fd00::/8 for the range, or fd00::1 for"),
        ] {
            let error = text.parse::<Range>().unwrap_err().to_string();
            assert!(
                error.starts_with(&format!("{text:?} is one address")),
                "{error}"
            );
            assert!(error.contains(right), "{error}");
        }
        for text in [
            "",
            "nas.lan",
            "10.0.0.0/33",
            "10.0.0/8",
            "10.0.0.0/8 fd00::/8",
            "127.1",
        ] {
            let error = text.parse::<Range>().unwrap_err();
            assert_eq!(error, BadRange::NoRange(text.to_owned()));
        }
    }

    #[test]
    fn one_address_is_only_itself() {
        let one: Range = "10.0.0.5".parse().unwrap();
        assert!(one.is("10.0.0.5".parse().unwrap()) && one.contains("10.0.0.5".parse().unwrap()));
        assert!(!one.contains("10.0.0.6".parse().unwrap()));
        let many: Range = "10.0.0.0/8".parse().unwrap();
        assert!(
            many.contains("10.0.0.5".parse().unwrap()) && !many.is("10.0.0.5".parse().unwrap())
        );
    }

    #[test]
    fn a_list_with_a_wrong_entry_is_no_list() {
        let read = ranges(" 10.0.0.0/8, fd00::/8,,127.0.0.1 ").unwrap();
        let shown: Vec<String> = read.iter().map(|range| range.net().to_string()).collect();
        assert_eq!(shown, ["10.0.0.0/8", "fd00::/8", "127.0.0.1/32"]);
        assert!(ranges("10.0.0.0/8, proxy").is_err());
    }
}
