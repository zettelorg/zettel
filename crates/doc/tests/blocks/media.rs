//! What a file is, by its first bytes.

use zettel_api::FileKind;
use zettel_doc::media::{MediaType, PAGE_ENDINGS, SNIFF_BYTES, runs_from_disk, sniff};

/// The first bytes of a real file of each format, as common programs write them.
fn heads() -> Vec<(&'static str, MediaType, Vec<u8>)> {
    let bmp = |header: u8| {
        let mut head = b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0".to_vec();
        head.extend([header, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1, 0, 24, 0]);
        head
    };
    let text = |text: &str| text.as_bytes().to_vec();
    vec![
        ("png", MediaType::Png, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06".to_vec()),
        ("jfif", MediaType::Jpeg, b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01".to_vec()),
        ("exif", MediaType::Jpeg, b"\xff\xd8\xff\xe1\x1c\x45Exif\0\0MM\0*".to_vec()),
        ("gif 87", MediaType::Gif, b"GIF87a\x01\0\x01\0\x80\0\0".to_vec()),
        ("gif 89", MediaType::Gif, b"GIF89a\x01\0\x01\0\x80\0\0".to_vec()),
        ("webp", MediaType::WebP, b"RIFF\x24\0\0\0WEBPVP8 \x18\0\0\0".to_vec()),
        ("avif", MediaType::Avif, b"\0\0\0\x20ftypavif\0\0\0\0avifmif1miafMA1B\0\0".to_vec()),
        ("avif, image first", MediaType::Avif, b"\0\0\0\x1cftypmif1\0\0\0\0mif1avifmiaf".to_vec()),
        ("bmp", MediaType::Bmp, bmp(40)),
        ("bmp version 5", MediaType::Bmp, bmp(124)),
        ("svg", MediaType::Svg, text("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\"/>")),
        ("svg, white space", MediaType::Svg, text("\u{feff}\n\t <svg>")),
        (
            "svg, whole prolog",
            MediaType::Svg,
            text(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- Inkscape <html> -->\n<!DOCTYPE svg \
                 PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/svg11.dtd\" [\n<!ENTITY a \
                 \"b\">\n]>\n<svg\nid=\"a\">",
            ),
        ),
        ("mp4", MediaType::Mp4, b"\0\0\0\x20ftypisom\0\0\x02\0isomiso2avc1mp41\0\0\0\x08free".to_vec()),
        ("mp4, other brand first", MediaType::Mp4, b"\0\0\0\x18ftypXAVC\0\0\0\0mp42iso2".to_vec()),
        ("mov", MediaType::QuickTime, b"\0\0\0\x14ftypqt  \0\0\x02\0qt  ".to_vec()),
        ("m4a", MediaType::M4a, b"\0\0\0\x1cftypM4A \0\0\x02\0M4A isomiso2".to_vec()),
        (
            "webm",
            MediaType::WebM,
            b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\xf7\x81\x01\x42\xf2\x81\x04\x42\xf3\x81\x08\x42\x82\x84webm\x42\x87\x81\x04".to_vec(),
        ),
        ("mp3, tags", MediaType::Mp3, b"ID3\x04\0\0\0\0\0\x23TSSE".to_vec()),
        ("mp3, 128 kbit/s", MediaType::Mp3, b"\xff\xfb\x90\x64\0\0\0\0".to_vec()),
        ("mp3, version 2", MediaType::Mp3, b"\xff\xf3\x40\xc4\0\0\0\0".to_vec()),
        ("ogg", MediaType::Ogg, b"OggS\0\x02\0\0\0\0\0\0\0\0\x2a\x9b\x0f\x1dOpusHead".to_vec()),
        ("wav", MediaType::Wav, b"RIFF\x24\x08\0\0WAVEfmt \x10\0\0\0\x01\0".to_vec()),
        ("flac", MediaType::Flac, b"fLaC\0\0\0\x22\x10\0\x10\0".to_vec()),
        ("pdf", MediaType::Pdf, b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec()),
        ("zip", MediaType::Zip, b"PK\x03\x04\x14\0\0\0\x08\0".to_vec()),
        ("empty zip", MediaType::Zip, b"PK\x05\x06\0\0\0\0\0\0\0\0".to_vec()),
    ]
}

fn assert_unknown(what: &str, head: &[u8]) {
    assert_eq!(
        sniff(head),
        MediaType::Unknown,
        "{what}: {:?}",
        String::from_utf8_lossy(head)
    );
}

#[test]
fn each_format_is_known_by_its_first_bytes() {
    for (what, media, mut head) in heads() {
        assert_eq!(sniff(&head), media, "{what}");
        // Whatever follows.
        head.resize(SNIFF_BYTES * 2, 0xff);
        assert_eq!(sniff(&head), media, "{what}, longer");
    }
}

/// HTML can run scripts, so it must never pass for a picture.
#[test]
fn html_is_unknown() {
    for html in [
        "<!DOCTYPE html><html><svg></svg></html>",
        "\n\n  <!doctype html>\n<svg onload=alert(1)>",
        "\u{feff}<html>",
        "  <script>alert(1)</script>",
        "<!-- <svg> --><html>",
        "<?xml version=\"1.0\"?><html xmlns=\"http://www.w3.org/1999/xhtml\">",
        "<svgx>",
        "text with an <svg> in it",
        "<!DOCTYPE svg [ <!ENTITY a \"]>\"> ]><html>",
    ] {
        assert_unknown("html", html.as_bytes());
    }
}

/// A file that breaks off is what it began as, or unknown, and never another format.
#[test]
fn truncated_files_are_never_something_else() {
    for (what, media, head) in heads() {
        for end in 0..head.len() {
            let cut = sniff(&head[..end]);
            assert!(
                cut == media || cut == MediaType::Unknown,
                "{what}, {end} bytes: {cut:?}"
            );
        }
    }
    assert_unknown("nothing", &[]);
}

#[test]
fn look_alikes_are_unknown() {
    let cases: [(&str, &[u8]); 12] = [
        (
            "a photo of a phone",
            b"\0\0\0\x24ftypheic\0\0\0\0mif1heicisomMiHEMiPr\0\0\0\0",
        ),
        ("quicktime", b"\0\0\0\x14ftypqt  \0\0\x02\0qt  "),
        (
            "matroska",
            b"\x1a\x45\xdf\xa3\xa3\x42\x82\x88matroska\x42\x87\x81\x04",
        ),
        ("avi", b"RIFF\x24\0\0\0AVI LIST"),
        ("a text", b"BM is short for a benchmark, and more"),
        ("utf-16", b"\xff\xfeh\0i\0"),
        ("aac", b"\xff\xf1\x50\x80\x02\x1f\xfc"),
        ("mpeg layer 2", b"\xff\xfd\x90\x04"),
        ("all ones", b"\xff\xff\xff\xff"),
        ("a program", b"MZ\x90\0\x03\0\0\0"),
        ("another program", b"\x7fELF\x02\x01\x01\0"),
        ("a later pdf", b"\n\n%PDF-1.7"),
    ];
    for (what, head) in cases {
        assert_unknown(what, head);
    }
}

/// The name of a file and what the browser says about it are not even asked for.
#[test]
fn a_zip_that_claims_to_be_a_picture_is_a_zip() {
    let mut picture =
        b"PK\x03\x04\x14\0\0\0\x08\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x09\0\0\0a.png".to_vec();
    picture.extend(b"\x89PNG\r\n\x1a\n");
    assert_eq!(sniff(&picture), MediaType::Zip);
    assert_eq!(sniff(&picture).mime(), "application/zip");
    let mut late = vec![b' '; SNIFF_BYTES];
    late.extend(b"<svg>");
    assert_unknown("too late", &late);
}

#[test]
fn mime_types_are_ones_that_browsers_know() {
    let mimes: Vec<_> = heads().iter().map(|(_, media, _)| media.mime()).collect();
    assert!(mimes.iter().all(|mime| *mime != MediaType::Unknown.mime()));
    assert_eq!(MediaType::Unknown.mime(), "application/octet-stream");
    assert_eq!(MediaType::Svg.mime(), "image/svg+xml");
}

#[test]
fn what_is_stored_says_how_a_file_is_shown() {
    for (what, media, _) in heads() {
        assert_eq!(MediaType::from_mime(media.mime()), media, "{what}");
        let kind = match media.mime().split_once('/') {
            Some(("image", _)) => FileKind::Image,
            Some(("audio", _)) => FileKind::Audio,
            Some(("video", _)) => FileKind::Video,
            _ => FileKind::Document,
        };
        assert_eq!(media.kind(), kind, "{what}");
    }
    assert_eq!(MediaType::from_mime("text/html"), MediaType::Unknown);
}

/// On a disk a browser goes by the name alone. Every ending is named here once more, with the type that the
/// browsers' tables give it (`PAGE_ENDINGS` says which tables), so that one that is taken out or added is seen.
#[test]
fn a_browser_runs_from_a_disk_what_is_named_as_a_page() {
    let by_type: [(&str, &[&str]); 8] = [
        ("text/html", &["htm", "html", "shtm", "shtml", "ehtml"]),
        ("application/xhtml+xml", &["xht", "xhtm", "xhtml"]),
        ("image/svg+xml", &["svg", "svgz"]),
        (
            "application/xml",
            &["xml", "xsl", "xslt", "xbl", "xsd", "rng"],
        ),
        ("a feed", &["rss", "atom"]),
        ("XML that Firefox shows", &["rdf", "rdfs", "owl", "mml"]),
        ("a kept page", &["mht", "mhtml", "eml"]),
        ("an application of HTML", &["hta"]),
    ];
    let named: Vec<&str> = by_type
        .iter()
        .flat_map(|(_, endings)| endings.iter().copied())
        .collect();
    assert_eq!(named, PAGE_ENDINGS);
    let document = include_str!("../../../../docs/export.md");
    for (kind, endings) in by_type {
        for ending in endings {
            // As it is, in other letters, after another ending, and as Windows reads a name.
            for name in [
                format!("x.{ending}"),
                format!("x.{}", ending.to_uppercase()),
                format!("a.jpg.{ending}"),
                format!("x.{ending}."),
                format!("x.{ending} "),
                format!("x.{ending}. ."),
                format!(".{ending}"),
            ] {
                assert!(runs_from_disk(&name), "{kind}: {name:?}");
            }
            for name in [
                format!("x.{ending}.txt"),
                format!("x.{ending}.jpg"),
                (*ending).to_owned(),
                format!("x.{ending}x"),
                format!("x.{ending}\u{200d}"),
                format!("x. {ending}"),
            ] {
                assert!(!runs_from_disk(&name), "{kind}: {name:?}");
            }
            let written = format!("`.{ending}`");
            assert!(
                document.contains(&written),
                "docs/export.md does not name {written}"
            );
        }
    }
    for inert in [
        "x.png", "x.pdf", "x.md", "x.js", "x.url", "x.opml", "x", "", "x.ht ml",
    ] {
        assert!(!runs_from_disk(inert), "{inert}");
    }
}
