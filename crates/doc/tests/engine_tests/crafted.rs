//! Updates made by hand, byte by byte, the way an attacker would.

use crate::peers::Random;

/// Bytes in the encoding of lib0.
#[derive(Clone, Default)]
pub(crate) struct Bytes(pub(crate) Vec<u8>);

impl Bytes {
    pub(crate) fn uint(mut self, mut value: u64) -> Self {
        while value > 0x7f {
            self.0.push(0x80 | value.to_le_bytes()[0]);
            value >>= 7;
        }
        self.0.push(value.to_le_bytes()[0]);
        self
    }

    pub(crate) fn uints<const N: usize>(self, values: [u64; N]) -> Self {
        values.into_iter().fold(self, Self::uint)
    }

    pub(crate) fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    pub(crate) fn text(self, text: &str) -> Self {
        self.uint(text.len() as u64).raw(text.as_bytes())
    }

    /// The first byte of an item: its kind and its flags.
    pub(crate) fn item(mut self, info: u8) -> Self {
        self.0.push(info);
        self
    }

    /// The parent of an item without neighbours: the root type.
    pub(crate) fn in_root(self) -> Self {
        self.uint(1).text("default")
    }

    /// The parent of an item without neighbours: another item.
    pub(crate) fn in_item(self, client: u64, clock: u64) -> Self {
        self.uints([0, client, clock])
    }
}

pub(crate) const DELETED: u8 = 1;
pub(crate) const STRING: u8 = 4;
pub(crate) const FORMAT: u8 = 6;
pub(crate) const TYPE: u8 = 7;
pub(crate) const ANY: u8 = 8;
pub(crate) const HAS_LEFT: u8 = 0x80;
pub(crate) const HAS_RIGHT: u8 = 0x40;
pub(crate) const HAS_KEY: u8 = 0x20;
pub(crate) const ELEMENT: u64 = 3;
pub(crate) const TEXT: u64 = 6;

pub(crate) fn hex(digits: &str) -> Vec<u8> {
    (0..digits.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap())
        .collect()
}

/// Client 1 writes "x" with a mark `size` in a block: what the start of the mark holds is `json`.
pub(crate) fn marked(json: &str) -> Vec<u8> {
    let update = Bytes::default().uints([1, 4, 1, 0]);
    let update = update.item(TYPE).in_root().uint(ELEMENT).text("textBlock");
    let update = update.item(TYPE).in_item(1, 0).uint(TEXT);
    let update = update.item(FORMAT).in_item(1, 1).text("size").text(json);
    let update = update.item(HAS_LEFT | STRING).uints([1, 2]).text("x");
    update.uint(0).0
}

/// Client 1 puts `depth` elements inside each other.
pub(crate) fn nested(depth: u64) -> Vec<u8> {
    let mut update = Bytes::default().uints([1, depth, 1, 0]);
    for level in 0..depth {
        update = update.item(TYPE);
        update = match level.checked_sub(1) {
            None => update.in_root(),
            Some(parent) => update.in_item(1, parent),
        };
        update = update.uint(ELEMENT).text("a");
    }
    update.uint(0).0
}

/// `client` writes an element next to one of client 1 that has never arrived.
pub(crate) fn too_early(client: u64) -> Vec<u8> {
    let update = Bytes::default().uints([1, 1, client, 0]);
    let update = update.item(HAS_LEFT | TYPE).uints([1, 100]);
    update.uint(ELEMENT).text("a").uint(0).0
}

/// Client 1 writes `count` elements that are all at the same place, so each has to be compared with
/// all others.
pub(crate) fn conflicts(count: u64) -> Vec<u8> {
    let mut update = Bytes::default().uints([1, count, 1, 0]);
    for _ in 0..count {
        update = update.item(TYPE).in_root().uint(ELEMENT).text("a");
    }
    update.uint(0).0
}

/// Changes some bytes of a real message.
pub(crate) fn damage(random: &mut Random, bytes: &[u8], other: &[u8]) -> Vec<u8> {
    const EDGES: [u8; 8] = [0, 1, 2, 3, 7, 0x7f, 0x80, 0xff];
    let mut bytes = bytes.to_vec();
    for _ in 0..=random.below(4) {
        let at = random.below(bytes.len());
        if bytes.is_empty() {
            bytes.push(random.byte());
            continue;
        }
        match random.below(8) {
            0 => bytes[at] ^= 1 << random.below(8),
            1 => bytes[at] = random.byte(),
            2 => bytes[at] = EDGES[random.below(EDGES.len())],
            3 => bytes.insert(at, random.byte()),
            4 => drop(bytes.remove(at)),
            5 => bytes.truncate(at),
            6 => {
                let from = random.below(other.len());
                let to = (from + 1 + random.below(32)).min(other.len());
                drop(bytes.splice(at..at, other[from..to].iter().copied()));
            }
            _ => {
                let large = [u64::from(u32::MAX), (1 << 53) - 1, 1 << 31, u64::MAX];
                let large = Bytes::default().uint(large[random.below(large.len())]);
                drop(bytes.splice(at..=at, large.0));
            }
        }
    }
    bytes
}

/// Something that was made, and what it is.
pub(crate) struct Made {
    id: [u64; 2],
    role: Role,
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Element,
    Text,
    /// Letters, or the start or end of a mark.
    Letters,
    Value,
    Deleted,
}

/// Well-formed updates of some clients that often make no sense: neighbours that are not next to
/// each other, parents that cannot be parents, values where only elements belong, and now and then
/// something that is not there.
pub(crate) fn nonsense(random: &mut Random) -> Vec<Vec<u8>> {
    more_nonsense(random, 1, &mut Vec::new())
}

/// The same from other clients, `first` and those that follow, about what was `made` before.
pub(crate) fn more_nonsense(random: &mut Random, first: u64, made: &mut Vec<Made>) -> Vec<Vec<u8>> {
    let updates = (first..=first + random.below(3) as u64).map(|client| {
        let count = 1 + random.below(12) as u64;
        let mut update = Bytes::default().uints([1, count, client, 0]);
        let mut clock = 0;
        for _ in 0..count {
            let (role, len) = nonsense_role(random);
            update = nonsense_struct(random, update, role, len, made);
            let id = [client, clock];
            made.push(Made { id, role });
            clock += len;
        }
        if random.chance(60) {
            return update.uint(0).0;
        }
        let deleted = 1 + random.below(3) as u64;
        let update = update.uints([
            1,
            1 + random.below(usize::try_from(client).unwrap()) as u64,
            deleted,
        ]);
        let ranges = (0..deleted).fold(update, |update, _| {
            update.uints([random.below(8) as u64, 1 + random.below(3) as u64])
        });
        ranges.0
    });
    updates.collect()
}

/// What a struct is, and its length in clocks.
fn nonsense_role(random: &mut Random) -> (Role, u64) {
    match random.below(12) {
        0 => (Role::Deleted, 3),
        1..=3 => (Role::Letters, 3),
        4 => (Role::Letters, 1),
        5 => (Role::Value, 1),
        6..=8 => (Role::Text, 1),
        _ => (Role::Element, 1),
    }
}

/// Something that a struct can refer to. Mostly it has one of these roles, if anything has.
fn some_id(random: &mut Random, made: &[Made], roles: [Role; 2]) -> Option<[u64; 2]> {
    if random.chance(1) {
        return Some([2, 30]);
    }
    let fitting: Vec<_> = made.iter().filter(|m| roles.contains(&m.role)).collect();
    if fitting.is_empty() || random.chance(4) {
        return (!made.is_empty()).then(|| made[random.below(made.len())].id);
    }
    Some(fitting[random.below(fitting.len())].id)
}

fn nonsense_struct(
    random: &mut Random,
    update: Bytes,
    role: Role,
    len: u64,
    made: &[Made],
) -> Bytes {
    if role == Role::Deleted && random.chance(50) {
        return update.item(0).uint(len);
    }
    let (kind, parents, neighbours) = match role {
        Role::Element | Role::Text => (TYPE, Role::Element, [Role::Element, Role::Text]),
        Role::Letters => {
            let kind = if len == 1 { FORMAT } else { STRING };
            (kind, Role::Text, [Role::Letters; 2])
        }
        Role::Value => (ANY, Role::Element, [Role::Value; 2]),
        Role::Deleted => (DELETED, Role::Element, [Role::Element, Role::Letters]),
    };
    let mut neighbour = |percent| {
        let wanted = random.chance(percent);
        let id = wanted.then(|| some_id(random, made, neighbours));
        id.flatten()
    };
    let (left, right) = (neighbour(50), neighbour(20));
    let key = (role == Role::Value) != random.chance(2);
    let flag = |set: bool, flag: u8| if set { flag } else { 0 };
    let info = kind
        | flag(left.is_some(), HAS_LEFT)
        | flag(right.is_some(), HAS_RIGHT)
        | flag(key, HAS_KEY);
    let mut update = update.item(info);
    for id in left.iter().chain(&right) {
        update = update.uints(*id);
    }
    if left.is_none() && right.is_none() {
        let is_node = role == Role::Element || role == Role::Text;
        let parent = some_id(random, made, [parents; 2]);
        update = match parent.filter(|_| !is_node || random.chance(60)) {
            Some([client, clock]) => update.in_item(client, clock),
            None => update.in_root(),
        };
        if key {
            update = update.text(["id", "kind"][random.below(2)]);
        }
    }
    match role {
        Role::Element => update.uint(ELEMENT).text("textBlock"),
        Role::Text => update.uint(TEXT),
        Role::Letters if kind == STRING => update.text(["abc", "🔥é"][random.below(2)]),
        Role::Letters => {
            let name = ["bold", "color"][random.below(2)];
            let value = ["null", "{}", r#"{"a":1}"#][random.below(3)];
            update.text(name).text(value)
        }
        Role::Value => update.uints([1, 119]).text("v"),
        Role::Deleted => update.uint(len),
    }
}
