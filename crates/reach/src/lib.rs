//! Whose an address is, and whether this server may connect to it. The only place that decides either, for everything
//! on this server that connects to an address which a member or another site has chosen, and for the address of a
//! provider of language models, which an admin of the server enters.
//!
//! - [`Place`] says whose an address is. Whoever has rules of its own about that, such as the client of the sign-in
//!   provider, asks it.
//! - [`Rules::admit`] is the door for addresses of strangers. It makes a [`Reachable`], which is the only thing that
//!   `zettel-fetch` connects to, out of every address that a name has turned out to have. [`Allowed`] is what the
//!   admin of a server has opened beside what is public.
//! - [`Provider::admit`] is the door for the address of a provider. It asks the same tables and makes an
//!   [`AtProvider`], which is no [`Reachable`] and never becomes one: `provider.rs` says what is different for an
//!   address which an admin of the server chose.
//!
//! An address of IPv6 can stand for one of IPv4, and a number can be written in many ways (`0x7f.1`, `017700000001`,
//! `2130706433`). [`url`] reads all of those as the browser does, so whoever asks has a [`Url`] or an [`IpAddr`], and
//! never looks at the text.

mod allowed;
mod door;
mod provider;
mod range;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

pub use allowed::{Allowed, BadEntry};
pub use door::{Own, Reachable, Refusal, Rules, Scheme, Schemes, Target, Trail, Whereabouts};
pub use provider::{AtProvider, NoProvider, Provider, Shut, Side};
pub use range::{BadRange, Range, ranges};

/// Where an address leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// To a machine that everybody on the internet can reach by it.
    Public,
    /// To this machine: `127.0.0.0/8` and `::1`, written like that.
    ThisMachine,
    /// To a machine in a network of its own: at home, in a company, or of a provider for its customers.
    Private,
    /// To nobody that anybody has a reason to ask: a link between two machines, where clouds give out credentials;
    /// many machines at once; a range that is kept for something else; or one address inside of another.
    Elsewhere,
}

/// The ranges of IPv4 that are not [`Place::Public`], after the registry of IANA for special purposes. The first
/// that fits counts.
const V4: [(Ipv4Addr, u32, Place); 18] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8, Place::Elsewhere), // "this network"; Linux takes 0.0.0.0 for itself
    (Ipv4Addr::new(10, 0, 0, 0), 8, Place::Private),
    (Ipv4Addr::new(100, 64, 0, 0), 10, Place::Private), // behind the NAT of a provider, and Tailscale
    (Ipv4Addr::new(127, 0, 0, 0), 8, Place::ThisMachine),
    (Ipv4Addr::new(168, 63, 129, 16), 32, Place::Elsewhere), // the machines of Azure ask this one
    (Ipv4Addr::new(169, 254, 0, 0), 16, Place::Elsewhere),   // link-local
    (Ipv4Addr::new(172, 16, 0, 0), 12, Place::Private),
    (Ipv4Addr::new(192, 0, 0, 0), 24, Place::Elsewhere), // protocols
    (Ipv4Addr::new(192, 0, 2, 0), 24, Place::Elsewhere), // documentation, like the next two of its kind
    (Ipv4Addr::new(192, 31, 196, 0), 24, Place::Elsewhere),
    (Ipv4Addr::new(192, 52, 193, 0), 24, Place::Elsewhere),
    (Ipv4Addr::new(192, 88, 99, 0), 24, Place::Elsewhere), // 6to4 relays
    (Ipv4Addr::new(192, 168, 0, 0), 16, Place::Private),
    (Ipv4Addr::new(192, 175, 48, 0), 24, Place::Elsewhere),
    (Ipv4Addr::new(198, 18, 0, 0), 15, Place::Elsewhere), // measuring
    (Ipv4Addr::new(198, 51, 100, 0), 24, Place::Elsewhere),
    (Ipv4Addr::new(203, 0, 113, 0), 24, Place::Elsewhere),
    (Ipv4Addr::new(224, 0, 0, 0), 3, Place::Elsewhere), // multicast, reserved and broadcast
];

/// What is taken out of the only range of IPv6 that is given to anybody, `2000::/3`.
const V6: [(Ipv6Addr, u32); 5] = [
    // Teredo, ORCHID and the like. Teredo holds an address of IPv4.
    (Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 23),
    (Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16), // 6to4, which holds an address of IPv4
    (Ipv6Addr::new(0x2620, 0x4f, 0x8000, 0, 0, 0, 0, 0), 48),
    (Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0), 20),
];

/// Some addresses from a first one on, as the tables below have them.
#[derive(Clone, Copy)]
struct Block {
    first: IpAddr,
    length: u32,
}

impl Block {
    const fn v4([a, b, c, d]: [u8; 4], length: u32) -> Self {
        let first = IpAddr::V4(Ipv4Addr::new(a, b, c, d));
        Self { first, length }
    }

    const fn v6([a, b, c, d, e, f, g, h]: [u16; 8], length: u32) -> Self {
        let first = IpAddr::V6(Ipv6Addr::new(a, b, c, d, e, f, g, h));
        Self { first, length }
    }

    fn has(self, ip: IpAddr) -> bool {
        match (self.first, ip) {
            (IpAddr::V4(first), IpAddr::V4(ip)) => {
                let rest = 32 - self.length;
                ip.to_bits().checked_shr(rest) == first.to_bits().checked_shr(rest)
            }
            (IpAddr::V6(first), IpAddr::V6(ip)) => within(ip, first, self.length),
            (IpAddr::V4(_), IpAddr::V6(_)) | (IpAddr::V6(_), IpAddr::V4(_)) => false,
        }
    }

    /// Whether all of `range` is in it.
    fn holds(self, range: &Range) -> bool {
        let range = range.net();
        u32::from(range.prefix_len()) >= self.length && self.has(range.network())
    }
}

/// The addresses that are kept for this machine: `127.0.0.0/8` and `::1`.
const LOOPBACK: [Block; 2] = [
    Block::v4([127, 0, 0, 0], 8),
    Block::v6([0, 0, 0, 0, 0, 0, 0, 1], 128),
];

/// The addresses that stand for no machine: `0.0.0.0/8` and `::`. Linux takes them for itself, so whatever is asked
/// there is asked of this machine ([`is_this_machine`]), and nobody is entered by one of them ([`is_nobodys`]). No
/// other table has them.
const NO_MACHINE: [Block; 2] = [Block::v4([0, 0, 0, 0], 8), Block::v6([0; 8], 128)];

/// The addresses at which many answer at once: multicast, and the broadcast of IPv4.
const MANY: [Block; 3] = [
    Block::v4([224, 0, 0, 0], 4),
    Block::v4([255, 255, 255, 255], 32),
    Block::v6([0xff00, 0, 0, 0, 0, 0, 0, 0], 8),
];

/// Where clouds give out the credentials of a machine to whoever asks from it. All link-local addresses count: that
/// is where most of them do.
const CREDENTIALS: [Block; 8] = [
    Block::v4([169, 254, 0, 0], 16),
    Block::v4([100, 100, 100, 200], 32),
    Block::v4([168, 63, 129, 16], 32),
    Block::v4([192, 0, 0, 192], 32),
    Block::v6([0xfe80, 0, 0, 0, 0, 0, 0, 0], 10),
    // All that Amazon has there: `fd00:ec2::254` for a machine, `fd00:ec2::23` for a pod.
    Block::v6([0xfd00, 0xec2, 0, 0, 0, 0, 0, 0], 32),
    Block::v6([0xfd00, 0x42, 0, 0, 0, 0, 0, 0x42], 128), // Scaleway
    Block::v6([0xfd20, 0xce, 0, 0, 0, 0, 0, 0x254], 128), // Google
];

/// How a network that has only IPv6 reaches the rest: the last 32 bits are the address of IPv4.
const NAT64: Ipv6Addr = Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0, 0);
/// The same for a network that chooses where in the address the other one is (RFC 8215).
const NAT64_OF_ONES_OWN: Ipv6Addr = Ipv6Addr::new(0x64, 0xff9b, 1, 0, 0, 0, 0, 0);
/// Teredo: a tunnel through IPv4, with the address of its server and, turned over, that of its user.
const TEREDO: Ipv6Addr = Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0);

impl Place {
    #[must_use]
    pub fn of(ip: IpAddr) -> Self {
        match unwrapped(ip) {
            IpAddr::V4(ip) => Self::of_v4(ip),
            IpAddr::V6(ip) => Self::of_v6(ip),
        }
    }

    fn of_v4(ip: Ipv4Addr) -> Self {
        let bits = ip.to_bits();
        let mut ranges = V4.iter();
        let found = ranges.find(|(range, length, _)| {
            let rest = 32 - length;
            bits >> rest == range.to_bits() >> rest
        });
        found.map_or(Self::Public, |(_, _, place)| *place)
    }

    fn of_v6(ip: Ipv6Addr) -> Self {
        if ip.is_loopback() {
            return Self::ThisMachine;
        }
        if ip.is_unique_local() {
            return Self::Private;
        }
        if within(ip, NAT64, 96) {
            // A network without IPv4 has every name of the other half of the internet lead to one of these.
            return match Self::of_v4(last_half(ip)) {
                Self::Public => Self::Public,
                Self::ThisMachine | Self::Private | Self::Elsewhere => Self::Elsewhere,
            };
        }
        let is_given = within(ip, Ipv6Addr::new(0x2000, 0, 0, 0, 0, 0, 0, 0), 3);
        let is_taken_out = V6.iter().any(|(range, length)| within(ip, *range, *length));
        // The rest: `::`, IPv4 inside of IPv6 (`::ffff:0:0:0/96`, `::/96`), link-local, site-local, multicast, and
        // all that nobody has been given yet.
        if is_given && !is_taken_out {
            Self::Public
        } else {
            Self::Elsewhere
        }
    }

    /// Goes by the name or the number in the address alone. `None` for a name that has to be looked up first.
    #[must_use]
    pub fn of_url(url: &Url) -> Option<Self> {
        match url.host()? {
            Host::Domain("localhost") => Some(Self::ThisMachine),
            Host::Domain(_) => None,
            Host::Ipv4(ip) => Some(Self::of_v4(ip)),
            Host::Ipv6(ip) => Some(Self::of(ip.into())),
        }
    }
}

fn within(ip: Ipv6Addr, range: Ipv6Addr, length: u32) -> bool {
    let rest = 128 - length;
    ip.to_bits() >> rest == range.to_bits() >> rest
}

/// The address of IPv4 in the last 32 bits.
fn last_half(ip: Ipv6Addr) -> Ipv4Addr {
    let [.., a, b, c, d] = ip.octets();
    Ipv4Addr::new(a, b, c, d)
}

/// The 32 bits of `bits` that end `after` bits before its end, as an address of IPv4.
fn four_at(bits: u128, after: u32) -> Ipv4Addr {
    let [.., a, b, c, d] = (bits >> after).to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

/// The address as the system connects to it. `::ffff:a.b.c.d` is the address of IPv4 written as one of IPv6: the
/// system takes it for `a.b.c.d`, so everything here judges it as that. This is the one place that says so.
#[must_use]
pub fn unwrapped(ip: IpAddr) -> IpAddr {
    ip.to_canonical()
}

/// The address itself, [`unwrapped`], and every address of IPv4 that it holds in one of the ways that a network may
/// take it out again. A rule about an address is a rule about all of these.
#[must_use]
pub fn inside(ip: IpAddr) -> Vec<IpAddr> {
    let ip = unwrapped(ip);
    let mut all = vec![ip];
    let IpAddr::V6(v6) = ip else {
        return all;
    };
    let bits = v6.to_bits();
    // `::a.b.c.d` and `::ffff:0:a.b.c.d`; NAT64; ISATAP.
    let is_at_the_end = (bits >> 48 == 0 && !v6.is_loopback() && !v6.is_unspecified())
        || within(v6, Ipv6Addr::new(0, 0, 0, 0, 0xffff, 0, 0, 0), 96)
        || within(v6, NAT64, 96)
        || matches!(v6.segments(), [.., 0 | 0x200, 0x5efe, _, _]);
    if is_at_the_end {
        all.push(four_at(bits, 0).into());
    }
    if within(v6, NAT64_OF_ONES_OWN, 48) {
        // Wherever a prefix of 48, 56, 64 or 96 bits puts it (RFC 6052). The eight bits after the first 64 are
        // left out of it.
        let closed_up = (bits >> 64 << 56) | (bits & ((1 << 56) - 1));
        all.push(four_at(bits, 0).into());
        for length in [48, 56, 64] {
            all.push(four_at(closed_up, 88 - length).into());
        }
    }
    if within(v6, Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16) {
        all.push(four_at(bits, 80).into()); // 6to4
    }
    if within(v6, TEREDO, 32) {
        all.push(four_at(bits, 64).into());
        all.push(four_at(!bits, 0).into());
    }
    all
}

fn is_in(blocks: &[Block], ip: IpAddr) -> bool {
    let mut held = inside(ip).into_iter();
    held.any(|ip| blocks.iter().any(|block| block.has(ip)))
}

/// Whether clouds give out the credentials of a machine there, to any program on it that asks. In any form.
#[must_use]
pub fn gives_out_credentials(ip: IpAddr) -> bool {
    is_in(&CREDENTIALS, ip)
}

/// Whether no machine of anybody is at an address: it stands for none, or for many at once. By the address as the
/// system connects to it, and not by what it holds: a network that reaches IPv4 through a prefix of its own
/// (`64:ff9b:1::/48`) has addresses with nothing but zeros where another prefix would have the address inside.
#[must_use]
pub fn is_nobodys(ip: IpAddr) -> bool {
    let ip = unwrapped(ip);
    let mut blocks = NO_MACHINE.iter().chain(&MANY);
    blocks.any(|block| block.has(ip))
}

/// Whether an address is this machine's, whatever else it has: one that is kept for it, or one that stands for no
/// machine, which Linux takes for itself. In any form.
#[must_use]
pub fn is_this_machine(ip: IpAddr) -> bool {
    is_in(&LOOPBACK, ip) || is_in(&NO_MACHINE, ip)
}

/// Whether a range of more than one address has only addresses of this machine in it, or only such that give out
/// credentials. The list of an admin opens each of those by itself alone, so such a range opens nothing.
pub(crate) fn opens_nothing(range: &Range) -> bool {
    let net = range.net();
    let mut blocks = LOOPBACK.iter().chain(&NO_MACHINE).chain(&CREDENTIALS);
    net.prefix_len() < net.max_prefix_len() && blocks.any(|block| block.holds(range))
}

/// Whether two machines are likely to be in one network, although both have public addresses: the /24 of IPv4 and
/// the /48 of IPv6, which is the most that a home or a small company gets. Of two different kinds, never.
#[must_use]
pub fn are_neighbours(one: IpAddr, other: IpAddr) -> bool {
    match (one, other) {
        (IpAddr::V4(one), IpAddr::V4(other)) => one.to_bits() >> 8 == other.to_bits() >> 8,
        (IpAddr::V6(one), IpAddr::V6(other)) => within(one, other, 48),
        (IpAddr::V4(_), IpAddr::V6(_)) | (IpAddr::V6(_), IpAddr::V4(_)) => false,
    }
}

/// How names end that are no names of the internet, so that only a network of its own knows such a name, or nobody
/// does. Most of these endings are kept from ever being given to anybody. `lan`, `intranet` and `localdomain` are
/// not: nobody has given them out. Of `.arpa` only `home.arpa` is one: the rest of it is looked up on the internet,
/// and whoever holds a range of addresses answers for the names of that range below `in-addr.arpa`.
const LOCAL_NAMES: [&str; 14] = [
    "alt",
    "corp",
    "example",
    "home",
    "home.arpa",
    "internal",
    "intranet",
    "invalid",
    "lan",
    "local",
    "localdomain",
    "localhost",
    "onion",
    "test",
];

/// Whether no name of the internet ends like this.
#[must_use]
pub fn is_local_ending(ending: &str) -> bool {
    LOCAL_NAMES.iter().any(|it| ending.eq_ignore_ascii_case(it))
}

/// Whether `name` is one of those endings, or a name below one.
fn ends_locally(name: &str) -> bool {
    LOCAL_NAMES.iter().any(|ending| {
        let at = name.len().checked_sub(ending.len());
        let parts = at.and_then(|at| name.split_at_checked(at));
        parts.is_some_and(|(before, end)| {
            end.eq_ignore_ascii_case(ending) && (before.is_empty() || before.ends_with('.'))
        })
    })
}

/// Whether a name can be one of the internet: it has more than one word, and does not end as only a network of its
/// own ends. Asking for another one would only tell the network of the server that somebody asks, and whoever chose
/// the name how the network answers.
#[must_use]
pub fn may_be_public(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    name.contains('.') && !ends_locally(name)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
