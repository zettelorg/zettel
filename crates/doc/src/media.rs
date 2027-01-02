//! What a file really is, by its first bytes.
//!
//! What a browser or an archive says about a file is only a claim, and a wrong one is an attack: a
//! page of HTML that is served as a picture runs its scripts. So a file is what its bytes say, or
//! unknown.

use zettel_api::FileKind;

/// The formats we know. Everything else, HTML included, is only offered as a download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaType {
    Png,
    Jpeg,
    Gif,
    WebP,
    Avif,
    Bmp,
    Svg,
    Mp4,
    /// The film of an iPhone. Safari plays it, and others play what they know of what is in it.
    QuickTime,
    WebM,
    Mp3,
    /// Sound alone in the boxes of MP4, as a recorded memo is.
    M4a,
    Ogg,
    Wav,
    Flac,
    Pdf,
    Zip,
    Unknown,
}

impl MediaType {
    /// The MIME type to store and to serve the file with.
    #[must_use]
    pub const fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::WebP => "image/webp",
            Self::Avif => "image/avif",
            Self::Bmp => "image/bmp",
            Self::Svg => "image/svg+xml",
            Self::Mp4 => "video/mp4",
            Self::QuickTime => "video/quicktime",
            Self::WebM => "video/webm",
            Self::Mp3 => "audio/mpeg",
            Self::M4a => "audio/mp4",
            Self::Ogg => "audio/ogg",
            Self::Wav => "audio/wav",
            Self::Flac => "audio/flac",
            Self::Pdf => "application/pdf",
            Self::Zip => "application/zip",
            Self::Unknown => "application/octet-stream",
        }
    }
}

impl MediaType {
    const ALL: [Self; 18] = [
        Self::Png,
        Self::Jpeg,
        Self::Gif,
        Self::WebP,
        Self::Avif,
        Self::Bmp,
        Self::Svg,
        Self::Mp4,
        Self::QuickTime,
        Self::WebM,
        Self::Mp3,
        Self::M4a,
        Self::Ogg,
        Self::Wav,
        Self::Flac,
        Self::Pdf,
        Self::Zip,
        Self::Unknown,
    ];

    /// What [`Self::mime`] gave. A type that this version does not know is unknown.
    #[must_use]
    pub fn from_mime(mime: &str) -> Self {
        let known = Self::ALL.into_iter().find(|media| media.mime() == mime);
        known.unwrap_or(Self::Unknown)
    }

    /// How such a file is shown.
    #[must_use]
    pub const fn kind(self) -> FileKind {
        match self {
            Self::Png
            | Self::Jpeg
            | Self::Gif
            | Self::WebP
            | Self::Avif
            | Self::Bmp
            | Self::Svg => FileKind::Image,
            Self::Mp4 | Self::QuickTime | Self::WebM => FileKind::Video,
            Self::Mp3 | Self::M4a | Self::Ogg | Self::Wav | Self::Flac => FileKind::Audio,
            Self::Pdf | Self::Zip | Self::Unknown => FileKind::Document,
        }
    }
}

/// The endings of names that the common browsers open as a page when the file is on a disk: a document of markup,
/// in which a script can run or which looks like a page of somebody's own, and not a text or a download.
///
/// They are the endings that the browsers' own tables give to the types that they show so, and nothing that one
/// trial happened to find. To compare them again:
///
/// - Which types: Chromium shows `text/html`, `text/xml` and the `kSupportedNonImageTypes` of
///   `third_party/blink/common/mime_util/mime_util.cc` as markup (`application/xml`, `application/xhtml+xml`,
///   `image/svg+xml`, `application/rss+xml`, `application/atom+xml`, and `multipart/related` and `message/rfc822`
///   as a kept page). Firefox shows `gHTMLTypes`, `gXMLTypes` and `gSVGTypes` of `layout/build/nsContentDLF.cpp`,
///   which adds `application/rdf+xml` and `application/mathml+xml`.
/// - Which endings: `kPrimaryMappings` and `kSecondaryMappings` of Chromium's `net/base/mime_util.cc`, and
///   `defaultMimeEntries` and `extraMimeEntries` of Firefox's `uriloader/exthandler/nsExternalHelperAppService.cpp`.
///   For an ending that is not in their own table both ask the system, which on Linux is freedesktop's
///   `shared-mime-info` (`data/freedesktop.org.xml.in`): its endings for the same types are here too.
/// - `hta` is in no table of a browser: Windows runs it as an application of HTML.
///
/// Every other type of `text/` is shown as plain text, and whatever a browser does not show it downloads.
pub const PAGE_ENDINGS: [&str; 26] = [
    // text/html
    "htm", "html", "shtm", "shtml", "ehtml", // application/xhtml+xml
    "xht", "xhtm", "xhtml", // image/svg+xml
    "svg", "svgz", // text/xml and application/xml
    "xml", "xsl", "xslt", "xbl", "xsd", "rng",
    // application/rss+xml and application/atom+xml
    "rss", "atom", // application/rdf+xml and application/mathml+xml
    "rdf", "rdfs", "owl", "mml",
    // multipart/related and message/rfc822: a page that was kept with all its parts
    "mht", "mhtml", "eml", // Windows
    "hta",
];

/// Whether the common browsers open a file of this name as a page when it is clicked on a disk.
///
/// There nothing says what a file is but its name, and a browser believes the ending whatever the bytes are:
/// a picture that is called `.html` is read as HTML. So this is a rule about names, and [`sniff`], which is
/// about bytes, cannot answer it. A server says the type by itself and never asks this.
///
/// It is not about what a system does with a file that somebody opens by itself, such as a program or a
/// shortcut: a browser downloads those or shows them as text.
#[must_use]
pub fn runs_from_disk(name: &str) -> bool {
    // Windows takes no dot or space at the end of a name for a part of it.
    let name = name.trim_end_matches(['.', ' ']);
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    PAGE_ENDINGS
        .iter()
        .any(|page| ending.eq_ignore_ascii_case(page))
}

/// How much of a file [`sniff`] looks at. More does no harm.
pub const SNIFF_BYTES: usize = 512;

/// The format of a file that begins with `head`. Give it the first [`SNIFF_BYTES`], or the whole file
/// if it is shorter.
#[must_use]
pub fn sniff(head: &[u8]) -> MediaType {
    let head = head.get(..SNIFF_BYTES).unwrap_or(head);
    by_signature(head)
        .or_else(|| by_container(head))
        .or_else(|| is_mp3(head).then_some(MediaType::Mp3))
        .or_else(|| is_bmp(head).then_some(MediaType::Bmp))
        .or_else(|| is_svg(head).then_some(MediaType::Svg))
        .unwrap_or(MediaType::Unknown)
}

fn by_signature(head: &[u8]) -> Option<MediaType> {
    const SIGNATURES: [(&[u8], MediaType); 11] = [
        (b"\x89PNG\r\n\x1a\n", MediaType::Png),
        (b"\xff\xd8\xff", MediaType::Jpeg),
        (b"GIF87a", MediaType::Gif),
        (b"GIF89a", MediaType::Gif),
        (b"OggS\0", MediaType::Ogg),
        (b"fLaC", MediaType::Flac),
        (b"%PDF-", MediaType::Pdf),
        (b"PK\x03\x04", MediaType::Zip),
        // Without any file, and in several parts.
        (b"PK\x05\x06", MediaType::Zip),
        (b"PK\x07\x08", MediaType::Zip),
        // Tags in front of the sound.
        (b"ID3", MediaType::Mp3),
    ];
    let mut known = SIGNATURES.iter();
    let (_, media) = known.find(|(signature, _)| head.starts_with(signature))?;
    Some(*media)
}

/// Formats that share a container and name themselves inside of it.
fn by_container(head: &[u8]) -> Option<MediaType> {
    if head.starts_with(b"RIFF") {
        return match head.get(8..12)? {
            b"WEBP" => Some(MediaType::WebP),
            b"WAVE" => Some(MediaType::Wav),
            _ => None,
        };
    }
    if head.starts_with(b"\x1a\x45\xdf\xa3") {
        return is_webm(head).then_some(MediaType::WebM);
    }
    if head.get(4..8)? == b"ftyp" {
        return by_brand(head);
    }
    None
}

/// The container of WebM is that of Matroska, which browsers do not play. The name of the format is
/// the content of element 0x4282, after a length in one byte.
fn is_webm(head: &[u8]) -> bool {
    head.windows(7).any(|bytes| bytes == b"\x42\x82\x84webm")
}

/// Files made of boxes begin with one that lists what they are compatible with: four letters each,
/// after its length, its name, the main brand and a version.
fn by_brand(head: &[u8]) -> Option<MediaType> {
    let length = head.first_chunk().map(|bytes| u32::from_be_bytes(*bytes))?;
    let end = usize::try_from(length)
        .unwrap_or(usize::MAX)
        .min(head.len());
    let main = head.get(8..12)?;
    let (others, _) = head.get(16..end).unwrap_or_default().as_chunks::<4>();
    let brands = || std::iter::once(main).chain(others.iter().map(<[u8; 4]>::as_slice));
    if brands().any(|brand| matches!(brand, b"avif" | b"avis")) {
        return Some(MediaType::Avif);
    }
    // Whoever writes only sound says so first: what else it is compatible with is in every such file.
    if matches!(main, b"M4A " | b"M4B ") {
        return Some(MediaType::M4a);
    }
    if main == b"qt  " {
        return Some(MediaType::QuickTime);
    }
    let is_mp4 = |brand: &[u8]| {
        matches!(
            brand,
            b"isom"
                | b"iso2"
                | b"iso4"
                | b"iso5"
                | b"iso6"
                | b"mp41"
                | b"mp42"
                | b"avc1"
                | b"M4V "
                | b"M4A "
                | b"dash"
                | b"MSNV"
        )
    };
    // Photos of the HEIF family are made of the same boxes.
    let is_image = matches!(main, b"mif1" | b"msf1" | b"heic" | b"heix" | b"hevc");
    (!is_image && brands().any(is_mp4)).then_some(MediaType::Mp4)
}

/// The header of a frame: eleven bits that are set, then the version, the layer, the bit rate and the
/// sampling rate, each with a value that nothing uses.
fn is_mp3(head: &[u8]) -> bool {
    let Some([0xff, second, third]) = head.first_chunk() else {
        return false;
    };
    let is_frame = second & 0b1110_0000 == 0b1110_0000;
    let has_version = second & 0b0001_1000 != 0b0000_1000;
    let is_layer_3 = second & 0b0000_0110 == 0b0000_0010;
    let has_bit_rate = !matches!(third >> 4, 0 | 0b1111);
    let has_sampling_rate = third & 0b0000_1100 != 0b0000_1100;
    is_frame && has_version && is_layer_3 && has_bit_rate && has_sampling_rate
}

/// Two letters are too little to go by. Four bytes are reserved and zero, and the second header
/// begins with its length.
fn is_bmp(head: &[u8]) -> bool {
    let is_reserved = head.get(6..10) == Some(&[0; 4]);
    let header = head.get(14..18).and_then(|bytes| bytes.first_chunk());
    let length = header.map(|bytes| u32::from_le_bytes(*bytes));
    head.starts_with(b"BM")
        && is_reserved
        && matches!(length, Some(12 | 40 | 52 | 56 | 64 | 108 | 124))
}

/// Whether the first element is `<svg>`. HTML can have one further down.
fn is_svg(head: &[u8]) -> bool {
    // A character can be cut in half at the end.
    let head = String::from_utf8_lossy(head);
    let mut rest = head.trim_start_matches('\u{feff}').trim_start();
    while let Some(after) = after_prolog(rest) {
        rest = after.trim_start();
    }
    rest.strip_prefix("<svg").is_some_and(|after| {
        after.starts_with(|c: char| c.is_whitespace() || matches!(c, '>' | '/'))
    })
}

/// What comes after an XML declaration, a comment or the document type of SVG.
fn after_prolog(text: &str) -> Option<&str> {
    if let Some(declaration) = text.strip_prefix("<?xml") {
        return declaration.split_once("?>").map(|(_, after)| after);
    }
    if let Some(comment) = text.strip_prefix("<!--") {
        return comment.split_once("-->").map(|(_, after)| after);
    }
    let document_type = text.strip_prefix("<!DOCTYPE svg")?;
    let end = document_type.find(['[', '>'])?;
    let (_, after) = document_type.split_at(end);
    let end = if after.starts_with('[') { "]>" } else { ">" };
    after.split_once(end).map(|(_, after)| after)
}
