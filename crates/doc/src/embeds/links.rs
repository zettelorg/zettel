//! How the links of each site are read. Each function gives what comes after the origin of the frame, made only of
//! ids whose letters have been looked at and of numbers.

use url::Url;

/// The host without the `www.` that most sites take or leave.
fn host(link: &Url) -> Option<&str> {
    let host = link.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host))
}

/// The parts of the path, without empty ones.
fn parts(link: &Url) -> Vec<&str> {
    let parts = link.path().split('/');
    parts.filter(|part| !part.is_empty()).collect()
}

fn query(link: &Url, name: &str) -> Option<String> {
    let mut pairs = link.query_pairs();
    pairs.find_map(|(known, value)| (known == name).then(|| value.into_owned()))
}

/// Letters and digits, and those of `others`.
fn is_id(text: &str, lengths: std::ops::RangeInclusive<usize>, others: &str) -> bool {
    let is_known = |c: char| c.is_ascii_alphanumeric() || others.contains(c);
    lengths.contains(&text.len()) && text.chars().all(is_known)
}

pub(super) fn youtube(link: &Url) -> Option<String> {
    let parts = parts(link);
    let id = match (host(link)?, parts.as_slice()) {
        ("youtu.be", [id]) => (*id).to_owned(),
        ("youtube.com" | "m.youtube.com" | "music.youtube.com", ["watch"]) => query(link, "v")?,
        (
            "youtube.com" | "m.youtube.com" | "youtube-nocookie.com",
            ["shorts" | "live" | "embed", id],
        ) => (*id).to_owned(),
        _ => return None,
    };
    if !is_id(&id, 11..=11, "-_") {
        return None;
    }
    let start = query(link, "t").or_else(|| query(link, "start"));
    let start = start.and_then(|start| seconds(&start));
    Some(match start {
        Some(start) => format!("/embed/{id}?start={start}"),
        None => format!("/embed/{id}"),
    })
}

/// `90`, `90s` or `1h2m3s`, up to a day.
fn seconds(text: &str) -> Option<u32> {
    let (mut all, mut number) = (0_u32, String::new());
    for letter in text.chars() {
        let unit = match letter {
            '0'..='9' => {
                number.push(letter);
                continue;
            }
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        let many: u32 = std::mem::take(&mut number).parse().ok()?;
        all = all.checked_add(many.checked_mul(unit)?)?;
    }
    if !number.is_empty() {
        all = all.checked_add(number.parse().ok()?)?;
    }
    (1..=86_400).contains(&all).then_some(all)
}

pub(super) fn vimeo(link: &Url) -> Option<String> {
    let parts = parts(link);
    let is_number =
        |id: &str| (1..=12).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
    // One that is not listed has a second id, without which it is not shown.
    let (id, unlisted) = match (host(link)?, parts.as_slice()) {
        ("vimeo.com", [id]) => (*id, query(link, "h")),
        ("vimeo.com", [id, unlisted]) => (*id, Some((*unlisted).to_owned())),
        ("player.vimeo.com", ["video", id]) => (*id, query(link, "h")),
        _ => return None,
    };
    if !is_number(id) {
        return None;
    }
    match unlisted {
        None => Some(format!("/video/{id}?dnt=1")),
        Some(unlisted) if is_id(&unlisted, 1..=40, "") => {
            Some(format!("/video/{id}?dnt=1&h={unlisted}"))
        }
        Some(_) => None,
    }
}

/// The part of the world that a map shows, `#map=15/52.3702/4.8952`, as the corners that the frame wants. It shows
/// about as much as the link does in a window of 640 by 480.
pub(super) fn openstreetmap(link: &Url) -> Option<String> {
    if host(link)? != "openstreetmap.org" || !parts(link).is_empty() {
        return None;
    }
    let number = |text: &str, most: f64| {
        let is_plain = is_id(text, 1..=20, ".-") && !text.contains(char::is_alphabetic);
        let number: f64 = is_plain.then(|| text.parse().ok())??;
        (number.abs() <= most).then_some(number)
    };
    let place = link
        .fragment()?
        .split('&')
        .find_map(|it| it.strip_prefix("map="))?;
    let mut place = place.split('/');
    let zoom = number(place.next()?, 19.0).filter(|zoom| *zoom >= 0.0)?;
    let (north, east) = (number(place.next()?, 85.0)?, number(place.next()?, 180.0)?);
    if place.next().is_some() {
        return None;
    }
    let wide = 360.0 / zoom.exp2() * 1.25;
    let high = wide * 0.75 * north.to_radians().cos();
    let (west, right) = ((east - wide).max(-180.0), (east + wide).min(180.0));
    let (south, top) = ((north - high).max(-85.0), (north + high).min(85.0));
    let frame = format!(
        "/export/embed.html?bbox={west:.5}%2C{south:.5}%2C{right:.5}%2C{top:.5}&layer=mapnik"
    );
    let marker = query(link, "mlat").zip(query(link, "mlon"));
    let marker = marker.and_then(|(lat, lon)| Some((number(&lat, 85.0)?, number(&lon, 180.0)?)));
    Some(match marker {
        Some((lat, lon)) => format!("{frame}&marker={lat:.5}%2C{lon:.5}"),
        None => frame,
    })
}

pub(super) fn figma(link: &Url) -> Option<String> {
    if host(link)? != "figma.com" {
        return None;
    }
    let parts = parts(link);
    let (what, key) = match parts.as_slice() {
        // What it was called before.
        ["file", key, ..] => ("design", *key),
        [what @ ("design" | "proto" | "board"), key, ..] => (*what, *key),
        _ => return None,
    };
    if !is_id(key, 10..=64, "") {
        return None;
    }
    let node = query(link, "node-id").filter(|node| is_id(node, 1..=40, "-"));
    Some(match node {
        Some(node) => format!("/{what}/{key}?embed-host=zettel&node-id={node}"),
        None => format!("/{what}/{key}?embed-host=zettel"),
    })
}

pub(super) fn loom(link: &Url) -> Option<String> {
    let parts = parts(link);
    match (host(link)?, parts.as_slice()) {
        ("loom.com", ["share" | "embed", id]) if is_id(id, 32..=32, "") => {
            Some(format!("/embed/{id}"))
        }
        _ => None,
    }
}

pub(super) fn spotify(link: &Url) -> Option<String> {
    if host(link)? != "open.spotify.com" {
        return None;
    }
    let parts = parts(link);
    let parts = match parts.as_slice() {
        [language, rest @ ..] if language.starts_with("intl-") => rest,
        all => all,
    };
    match parts {
        [
            what @ ("track" | "album" | "playlist" | "episode" | "show" | "artist"),
            id,
        ] if is_id(id, 22..=22, "") => Some(format!("/embed/{what}/{id}")),
        _ => None,
    }
}

/// Links of every form, and some that only look like one.
pub(super) const EXAMPLES: [&str; 62] = [
    "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
    "http://youtube.com/watch?list=x&v=aqz-KE-bpKQ&t=90",
    "https://m.youtube.com/watch?v=aqz-KE-bpKQ&t=1h2m3s",
    "https://music.youtube.com/watch?v=aqz-KE-bpKQ",
    "https://youtu.be/aqz-KE-bpKQ?si=abc&t=5s",
    "https://www.youtube.com/shorts/aqz-KE-bpKQ",
    "https://www.youtube.com/live/aqz-KE-bpKQ?start=7",
    "https://www.youtube.com/embed/aqz-KE-bpKQ",
    "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ",
    "https://youtu.be/aqz-KE-bpKQ?t=soon",
    "https://youtu.be/aqz-KE-bpKQ?t=99999999999",
    "https://www.youtube.com/watch",
    "https://www.youtube.com/watch?v=short",
    "https://www.youtube.com/watch?v=aqz-KE-bpK%2F",
    "https://www.youtube.com/watch?v=aqz-KE-bpK\"",
    "https://www.youtube.com/@somebody",
    "https://www.youtube.com.example.org/watch?v=aqz-KE-bpKQ",
    "https://notyoutube.com/watch?v=aqz-KE-bpKQ",
    "https://www.youtube.com:8443/watch?v=aqz-KE-bpKQ",
    "https://ana@www.youtube.com/watch?v=aqz-KE-bpKQ",
    "https://example.org/https://youtu.be/aqz-KE-bpKQ",
    "https://vimeo.com/76979871",
    "https://vimeo.com/76979871/",
    "https://vimeo.com/76979871/8272103f6e",
    "https://player.vimeo.com/video/76979871?h=8272103f6e",
    "https://vimeo.com/76979871/a%26b",
    "https://vimeo.com/about",
    "https://vimeo.com/7697987176979871",
    "https://www.openstreetmap.org/#map=15/52.3702/4.8952",
    "https://openstreetmap.org/#map=0/0/0",
    "https://www.openstreetmap.org/?mlat=52.3702&mlon=4.8952#map=15/52.3702/4.8952&layers=T",
    "https://www.openstreetmap.org/#map=19/-84.9999/179.9999",
    "https://www.openstreetmap.org/?mlat=x&mlon=4#map=15/52.3702/4.8952",
    "https://www.openstreetmap.org/#map=25/52.3702/4.8952",
    "https://www.openstreetmap.org/#map=15/95/4.8952",
    "https://www.openstreetmap.org/#map=15/nan/4.8952",
    "https://www.openstreetmap.org/#map=15/1e1/4.8952",
    "https://www.openstreetmap.org/#map=15/52.3702",
    "https://www.openstreetmap.org/#map=15/52.3702/4.8952/1",
    "https://www.openstreetmap.org/",
    "https://www.openstreetmap.org/node/1#map=15/52.3702/4.8952",
    "https://www.figma.com/design/AbCdEf0123456789/A-name?node-id=1-2&t=x",
    "https://www.figma.com/file/AbCdEf0123456789/A-name",
    "https://figma.com/proto/AbCdEf0123456789",
    "https://www.figma.com/board/AbCdEf0123456789/A-board?node-id=0%3A1",
    "https://www.figma.com/design/short",
    "https://www.figma.com/community/file/1234567890",
    "https://www.figma.com/design/AbCdEf..0123456789",
    "https://www.loom.com/share/0281766fa2d04bb788eaf19e65135184",
    "https://loom.com/embed/0281766fa2d04bb788eaf19e65135184?sid=x",
    "https://www.loom.com/share/0281766fa2d04bb788eaf19e6513518",
    "https://www.loom.com/share/../login",
    "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=x",
    "https://open.spotify.com/intl-de/album/4uLU6hMCjMI75M1A2tKUQC",
    "https://open.spotify.com/playlist/4uLU6hMCjMI75M1A2tKUQC",
    "https://open.spotify.com/show/4uLU6hMCjMI75M1A2tKUQC",
    "https://open.spotify.com/user/4uLU6hMCjMI75M1A2tKUQC",
    "https://open.spotify.com/track/short",
    "https://spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
    "https://example.org/",
    "javascript:alert(1)//youtu.be/aqz-KE-bpKQ",
    "mailto:ana@example.org",
];
