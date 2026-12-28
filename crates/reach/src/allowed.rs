//! What may be reached although it is not public, because the admin of the server has said so.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::str::FromStr;

use url::{Host, Url};

use crate::range::{BadRange, Range};
use crate::{
    Place, are_neighbours, gives_out_credentials, inside, is_local_ending, is_this_machine,
    may_be_public, opens_nothing,
};

const EVERY_ADDRESS: &str = "every-address";

/// Where web servers are. Another port is open only where an entry names it.
const USUAL_PORTS: [u16; 2] = [80, 443];

/// The list of an admin, read once. Empty, only what is public is reached.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowed(Vec<Entry>);

/// One thing that the list can have in it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    what: What,
    /// `:8123` behind it: this port as well.
    port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum What {
    /// `192.168.0.0/16` or `10.0.0.5`: these addresses, whatever name leads there.
    Range(Range),
    Names(Names),
    /// `every-address`: also the addresses that are in no range.
    Every,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Names {
    /// `home.example`: that, and all names below it.
    From(String),
    /// `*.home.example` or `*.lan`: only the names below it.
    Below(String),
}

/// An entry that is none of the things that can be in the list. Each says what was written, and what is right.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadEntry {
    #[error(transparent)]
    HostBits(BadRange),
    #[error(
        "{0:?} is one word. A name has two parts or more, such as nas.lan; all names with one ending are *.lan; and \
         everything is every-address, in small letters"
    )]
    OneWord(String),
    #[error(
        "{0:?} would open the server's network to every name with that ending. A star stands before a name of two \
         parts or more, such as *.home.example, or before an ending that no name of the internet has, such as *.lan"
    )]
    PublicEnding(String),
    /// `127.0.0.0/8`: a range of addresses that each open only by an entry of their own.
    #[error(
        "{0:?} opens nothing. An address of this machine, or one where clouds give out the credentials of a machine, \
         is opened only by an entry that is that one address, such as 127.0.0.1:8096"
    )]
    OpensNothing(String),
    /// `fd00::5:8123`: one address, which looks like another one with a port.
    #[error(
        "{written:?} can be read as one address, or as {place} with the port {port}. Write [{written}] for the one \
         address, or [{place}]:{port} for the port"
    )]
    TwoReadings {
        written: String,
        place: Ipv6Addr,
        port: u16,
    },
    #[error(
        "{0:?} is not an address such as 192.168.1.5, a range such as 192.168.0.0/16, a name such as home.example or \
         *.lan, or the word every-address, each of them with or without a port behind it such as :8123"
    )]
    Unknown(String),
}

/// What may be done with an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Verdict {
    Refused,
    /// The list opens the address, and not this port of it.
    OtherPort,
    /// As anybody on the internet can.
    Public,
    /// It is in the server's own network, and the list opens it: without `https` too.
    Opened,
}

impl Names {
    fn read(entry: &str) -> Result<Self, BadEntry> {
        let unknown = || BadEntry::Unknown(entry.to_owned());
        let (name, is_below) = match entry.strip_prefix("*.") {
            Some(name) => (name, true),
            None => (entry, false),
        };
        let is_number = |part: &&str| part.chars().all(|c| c.is_ascii_digit());
        let is_part = |part: &&str| {
            let is_letter = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
            part.chars().all(is_letter) && part.chars().any(char::is_alphanumeric)
        };
        let parts: Vec<&str> = name.split('.').collect();
        let (last, before) = parts.split_last().ok_or_else(unknown)?;
        // `192.168.1.x` is an address that went wrong, and no name.
        let is_name = parts.iter().all(is_part) && !is_number(last);
        if !is_name || (!before.is_empty() && before.iter().all(is_number)) {
            return Err(unknown());
        }
        // Written as in the address of a link: small letters, and other alphabets as `xn--…`.
        let url = Url::parse(&format!("https://{name}/"));
        let Some(Host::Domain(name)) = url.as_ref().ok().and_then(Url::host) else {
            return Err(unknown());
        };
        match (before.is_empty(), is_below) {
            (false, true) => Ok(Self::Below(name.to_owned())),
            (false, false) => Ok(Self::From(name.to_owned())),
            (true, true) if is_local_ending(name) => Ok(Self::Below(name.to_owned())),
            (true, true) => Err(BadEntry::PublicEnding(entry.to_owned())),
            (true, false) => Err(BadEntry::OneWord(entry.to_owned())),
        }
    }

    fn has(&self, name: &str) -> bool {
        let (Self::From(top) | Self::Below(top)) = self;
        let is_below = || {
            let above = name.strip_suffix(top.as_str());
            above.is_some_and(|above| above.ends_with('.'))
        };
        match self {
            Self::From(_) => name == top || is_below(),
            Self::Below(_) => is_below(),
        }
    }
}

fn without_dot(name: &str) -> &str {
    name.strip_suffix('.').unwrap_or(name)
}

impl What {
    fn read(place: &str) -> Result<Self, BadEntry> {
        if place == EVERY_ADDRESS {
            return Ok(Self::Every);
        }
        match place.parse::<Range>() {
            Ok(range) => Ok(Self::Range(range)),
            Err(bad @ BadRange::HostBits { .. }) => Err(BadEntry::HostBits(bad)),
            Err(BadRange::NoRange(_)) => Names::read(place).map(Self::Names),
        }
    }
}

/// A port as it is written behind an entry: digits and nothing else, so that it is read as it looks.
fn port_of(text: &str) -> Option<u16> {
    let is_plain = text.bytes().all(|byte| byte.is_ascii_digit()) && !text.starts_with('0');
    text.parse().ok().filter(|_| is_plain)
}

/// What an address of IPv6 without brackets could be as well: `fd00::5:8123` is one address, and looks like
/// `fd00::5` with a port. Whoever wrote it may have meant either, so it is written with brackets.
fn two_readings(entry: &str) -> Option<BadEntry> {
    let (place, port) = entry.rsplit_once(':')?;
    let (place, port) = (place.parse::<Ipv6Addr>().ok()?, port_of(port)?);
    Some(BadEntry::TwoReadings {
        written: entry.to_owned(),
        place,
        port,
    })
}

/// An entry without its port, and the port. `fd00::5` has colons and no port: with one it is `[fd00::5]:8123`, as in
/// a link.
fn port_apart(entry: &str) -> Option<(&str, Option<&str>)> {
    if entry.parse::<Range>().is_ok() {
        return Some((entry, None));
    }
    if let Some(rest) = entry.strip_prefix('[') {
        let (place, after) = rest.split_once(']')?;
        // Only an address has brackets, because only it has colons of its own.
        let is_address = !matches!(place.parse::<Range>(), Err(BadRange::NoRange(_)));
        return match after.strip_prefix(':') {
            Some(port) if is_address => Some((place, Some(port))),
            Some(_) | None => (is_address && after.is_empty()).then_some((place, None)),
        };
    }
    match entry.rsplit_once(':') {
        // An address of IPv6 that is none, or a link. What reads the rest says so.
        Some((place, _)) if place.contains(':') => Some((entry, None)),
        Some((place, port)) => Some((place, Some(port))),
        None => Some((entry, None)),
    }
}

impl FromStr for Entry {
    type Err = BadEntry;

    fn from_str(entry: &str) -> Result<Self, BadEntry> {
        let unknown = || BadEntry::Unknown(entry.to_owned());
        if let Some(bad) = two_readings(entry) {
            return Err(bad);
        }
        let (place, port) = port_apart(entry).ok_or_else(unknown)?;
        let port = match port {
            None => None,
            Some(port) => Some(port_of(port).ok_or_else(unknown)?),
        };
        let what = What::read(place).map_err(|bad| match bad {
            // The whole entry is what the admin wrote.
            BadEntry::Unknown(_) => unknown(),
            bad @ (BadEntry::HostBits(_)
            | BadEntry::OneWord(_)
            | BadEntry::PublicEnding(_)
            | BadEntry::OpensNothing(_)
            | BadEntry::TwoReadings { .. }) => bad,
        })?;
        match &what {
            What::Range(range) if opens_nothing(range) => {
                Err(BadEntry::OpensNothing(entry.to_owned()))
            }
            What::Range(_) | What::Names(_) | What::Every => Ok(Self { what, port }),
        }
    }
}

impl FromStr for Allowed {
    type Err = BadEntry;

    /// Reads a list with commas. One entry that is none stops it: a server does not start with half of a list.
    fn from_str(list: &str) -> Result<Self, BadEntry> {
        let entries = list.split(',').map(str::trim);
        let entries = entries.filter(|entry| !entry.is_empty());
        entries.map(str::parse).collect::<Result<_, _>>().map(Self)
    }
}

impl Entry {
    fn has_port(&self, port: u16) -> bool {
        USUAL_PORTS.contains(&port) || self.port == Some(port)
    }
}

/// Whether only an entry that is exactly this address opens it: where clouds give out the credentials of a machine,
/// and this machine itself, with the server's own port and whatever else listens there. `own` is the address that
/// this machine would ask from, which is the address itself if it is one of its own.
fn is_named_alone(ip: IpAddr, own: Option<IpAddr>) -> bool {
    gives_out_credentials(ip) || is_this_machine(ip) || own == Some(ip)
}

impl Allowed {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn has_a_range(&self) -> bool {
        let mut entries = self.0.iter();
        entries.any(|entry| matches!(entry.what, What::Range(_)))
    }

    fn has_every(&self) -> bool {
        let mut entries = self.0.iter();
        entries.any(|entry| entry.what == What::Every)
    }

    fn has_name(&self, name: &str) -> bool {
        let name = without_dot(name);
        self.0.iter().any(|entry| match &entry.what {
            What::Names(names) => names.has(name),
            What::Range(_) | What::Every => false,
        })
    }

    /// How to ask for the addresses of a name, or `None` if nobody is to be asked.
    ///
    /// With a dot at the end it is the whole name. Without it a system tries the domains of its own network first,
    /// so `example.org` could become `example.org.cluster.local`.
    pub(crate) fn lookup(&self, name: &str) -> Option<String> {
        let name = without_dot(name);
        let is_whole = name.contains('.');
        let leads_somewhere = self.has_every() || self.has_name(name);
        let may_lead_there = (is_whole || name == "localhost") && self.has_a_range();
        if !(leads_somewhere || may_lead_there || may_be_public(name)) {
            return None;
        }
        Some(if is_whole {
            format!("{name}.")
        } else {
            name.to_owned()
        })
    }

    /// What may be done at `to`, which is what the link names or what its `name` leads to, with the port of the
    /// link. `own` is the address that this machine would ask from.
    pub(crate) fn judge(&self, to: SocketAddr, name: Option<&str>, own: Option<IpAddr>) -> Verdict {
        let ip = to.ip();
        let place = Place::of(ip);
        let is_alone = is_named_alone(ip, own);
        let is_own_network = own.is_some_and(|own| {
            let (ours, theirs) = (inside(own), inside(ip));
            let mut pairs = ours
                .iter()
                .flat_map(|one| theirs.iter().map(move |other| (one, other)));
            Place::of(own) == Place::Public
                && pairs.any(|(one, other)| are_neighbours(*one, *other))
        });
        if place == Place::Public && !is_own_network && !is_alone {
            return Verdict::Public;
        }
        let opens = |entry: &&Entry| match &entry.what {
            // A range that goes past such an address does not mean it.
            What::Range(range) if is_alone => range.is(ip),
            What::Range(range) => range.contains(ip),
            What::Every => !is_alone,
            // A name says whose machine it is. It is no reason to talk to this one, or to where nobody is.
            What::Names(names) => {
                !is_alone
                    && matches!(place, Place::Private | Place::Public)
                    && name.is_some_and(|name| names.has(without_dot(name)))
            }
        };
        let verdict = |entry: &Entry| {
            if entry.has_port(to.port()) {
                Verdict::Opened
            } else {
                Verdict::OtherPort
            }
        };
        let verdicts = self.0.iter().filter(opens).map(verdict);
        verdicts.max().unwrap_or(Verdict::Refused)
    }
}

#[cfg(test)]
#[path = "allowed_tests.rs"]
mod tests;
