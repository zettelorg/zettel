//! Images that say in another way than with `src` where they are.

use anyhow::Result;
use zettel_import::{Block, ImageSource, Warning};

use crate::support::{blocks, convert, convert_with_attachment, paragraph, warnings};

/// Where the images of a document are: an address, a file of the archive, or the Base64 in it.
fn sources(blocks: &[Block]) -> Vec<String> {
    let images = blocks.iter().filter_map(|block| match block {
        Block::Image(image) => Some(match &image.source {
            ImageSource::Remote(url) => url.to_string(),
            ImageSource::Archive(file) => file.entry.as_str().to_owned(),
            ImageSource::Embedded(embedded) => embedded.base64().to_owned(),
        }),
        Block::Text(_)
        | Block::Code(_)
        | Block::Divider
        | Block::Table(_)
        | Block::File(_)
        | Block::Database { .. } => None,
    });
    images.collect()
}

#[test]
fn an_image_with_srcset_alone_is_its_largest() -> Result<()> {
    let found = blocks(
        "<p>one</p><img srcset=\"https://img.example/s.png 276w, https://img.example/l.png 700w\" sizes=\"700px\">\
         <p>two</p><img alt=\"Cap\" src=\" \" srcset=\"https://img.example/2.png 2x\">",
    )?;
    assert_eq!(
        [&found[0], &found[2]],
        [&paragraph("one"), &paragraph("two")]
    );
    assert_eq!(
        sources(&found),
        ["https://img.example/l.png", "https://img.example/2.png"]
    );
    assert!(matches!(&found[3], Block::Image(image) if image.alt == "Cap"));
    Ok(())
}

#[test]
fn srcset_is_looked_up_like_any_address() -> Result<()> {
    let archive = "<img srcset=\"nowhere.png 1x, Home_photo.png 2x\">";
    assert_eq!(sources(&blocks(archive)?), ["Top/Home_photo.png"]);
    let note = convert_with_attachment("a,b.png", "<img srcset=\"x.png 1w, a,b.png 2w\">")?;
    assert_eq!(sources(&note.document.blocks), ["a,b.png"]);
    let commas = "https://img.example/w_700,h_300/l.png";
    let html = format!("<img srcset=\"https://img.example/w_70,h_30/s.png 70w,{commas} 700w\">");
    assert_eq!(sources(&blocks(&html)?), [commas]);
    // The content of a large one is taken out of the markup before it is parsed.
    let long = "abcd".repeat(1000);
    for html in [
        format!("<img srcset=\"data:image/png;base64,{long} 2x, https://img.example/s.png 1x\">"),
        format!("<img srcset=\"https://img.example/s.png, data:image/png;base64,{long} 2x\">"),
        format!("<img srcset=data:image/png;base64,{long}>"),
    ] {
        assert!(sources(&blocks(&html)?) == [long.as_str()], "{html:.60}");
    }
    Ok(())
}

#[test]
fn src_wins_over_srcset() -> Result<()> {
    let with = |more: &str| {
        convert(&format!(
            "<img src=\"gone.png\" alt=\"a\" {more}><img src=\"Home_photo.png\" {more}>"
        ))
    };
    assert_eq!(with("srcset=\"https://img.example/l.png 9w\"")?, with("")?);
    Ok(())
}

#[test]
fn a_malformed_srcset_is_read_as_far_as_it_goes() -> Result<()> {
    let html = "<img srcset=\",, https://img.example/a.png 300, https://img.example/b.png (1w\">";
    assert_eq!(sources(&blocks(html)?), ["https://img.example/a.png"]);
    let note = convert("<img srcset=\" , \" alt=\"a\">")?;
    let address = String::new();
    assert_eq!(warnings(&note), [Warning::MissingImage { address }]);
    // What is missing is named.
    let note = convert("<img srcset=\"gone.png 2x\" alt=\"a\">")?;
    let address = "gone.png".to_owned();
    assert_eq!(warnings(&note), [Warning::MissingImage { address }]);
    Ok(())
}

#[test]
fn a_picture_has_other_files_for_its_image() -> Result<()> {
    let sources_of = |image: &str| -> Result<Vec<String>> {
        let html = format!(
            "<picture><source srcset=\"https://img.example/s.webp 1w, https://img.example/l.webp 2w\" type=\"image/webp\">\
             <source srcset=\"https://img.example/x.png 9w\">{image}</picture>"
        );
        Ok(sources(&blocks(&html)?))
    };
    assert_eq!(
        sources_of("<img alt=\"a\">")?,
        ["https://img.example/l.webp"]
    );
    assert_eq!(
        sources_of("<img srcset=\"https://img.example/a.png\">")?,
        ["https://img.example/a.png"]
    );
    assert_eq!(
        sources_of("<img src=\"Home_photo.png\">")?,
        ["Top/Home_photo.png"]
    );
    // Without an image nothing was shown, and that is said.
    let note = convert("<picture><source srcset=\"https://img.example/x.png\"></picture>")?;
    let element = "source".to_owned();
    assert_eq!(warnings(&note), [Warning::UnsupportedElement { element }]);
    Ok(())
}

/// Whatever an image and the sources beside it say of where it is, and in which attribute: it is there, or nobody has said anything.
/// None goes without a word.
#[test]
fn no_way_to_say_an_address_is_forgotten() -> Result<()> {
    const NAMES: [&str; 4] = ["src", "srcset", "data-src", "data-srcset"];
    let written = |values: [Option<&str>; 4]| {
        let pairs = NAMES.iter().zip(values);
        let pairs = pairs.filter_map(|(name, value)| Some(format!(" {name}=\"{}\"", value?)));
        pairs.collect::<String>()
    };
    let says = [None, Some(" "), Some("https://img.example/a.png")];
    let all = (0..81_usize).map(|at| [at / 27, at / 9 % 3, at / 3 % 3, at % 3].map(|it| says[it]));
    let all: Vec<_> = all.collect();
    let has_any = |values: &[Option<&str>; 4]| values.contains(&says[2]);
    // Of the sources one attribute at a time, and two beside each other.
    let sources = all
        .iter()
        .filter(|values| values.iter().flatten().count() <= 1);
    let sources: Vec<_> = sources.collect();
    for image in &all {
        let alone = format!("<p>a</p><img{}>", written(*image));
        let mut cases = vec![(alone, has_any(image))];
        for source in &sources {
            let html = format!(
                "<p>a</p><picture><source><source{}><img{}></picture>",
                written(**source),
                written(*image)
            );
            cases.push((html, has_any(image) || has_any(source)));
        }
        for (html, has_address) in cases {
            let note = convert(&html)?;
            let found = sources_of_note(&note);
            assert_eq!(found, usize::from(has_address), "{html}");
            assert!(note.warnings.is_empty(), "{html}: {:?}", note.warnings);
        }
    }
    // An address that leads nowhere is reported from each of these places.
    for html in [
        "<img data-src=\"\" data-srcset=\"gone.png 2x\">",
        "<picture><source data-srcset=\"gone.png\"><img></picture>",
        "<picture><source src=\"gone.png\"><img src=\"\"></picture>",
    ] {
        let address = "gone.png".to_owned();
        assert_eq!(
            warnings(&convert(html)?),
            [Warning::MissingImage { address }],
            "{html}"
        );
    }
    Ok(())
}

fn sources_of_note(note: &zettel_import::ConvertedNote) -> usize {
    sources(&note.document.blocks).len()
}

/// A page that loads its pictures late shows something tiny until then. That is not the picture.
#[test]
fn a_placeholder_is_not_the_picture() -> Result<()> {
    let tiny = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    let drawn = format!("data:image/svg+xml,{}", "%3Csvg/%3E".repeat(400));
    let real = "https://img.example/real.png";
    for placeholder in [
        tiny,
        &drawn,
        "https://img.example/img/blank.gif?v=2",
        "/Spacer.PNG",
    ] {
        for html in [
            format!("<img src=\"{placeholder}\" data-src=\"{real}\">"),
            format!(
                "<img src=\"{placeholder}\" srcset=\"{placeholder} 1x\" data-srcset=\"{real} 2x\">"
            ),
            format!(
                "<picture><source data-srcset=\"{real}\"><img src=\"{placeholder}\"></picture>"
            ),
        ] {
            assert_eq!(sources(&blocks(&html)?), [real], "{html}");
        }
        // The real one is not in the export, and that is said.
        let note = convert(&format!(
            "<img src=\"{placeholder}\" data-src=\"gone.png\">"
        ))?;
        let address = "gone.png".to_owned();
        assert_eq!(warnings(&note), [Warning::MissingImage { address }]);
    }
    // Without another address it is what there is.
    assert_eq!(sources(&blocks(&format!("<img src=\"{tiny}\">"))?).len(), 1);
    // A page that somebody has saved whole has the picture itself in it, and the address where it was.
    let whole = "A".repeat(4_000);
    let html = format!("<img src=\"data:image/png;base64,{whole}\" data-src=\"{real}\">");
    assert_eq!(sources(&blocks(&html)?), [whole]);
    Ok(())
}

/// The same with a file of the export that has next to nothing in it.
#[test]
fn a_tiny_file_can_be_a_placeholder() -> Result<()> {
    let note = convert_with_attachment(
        "a.png",
        "<img src=\"a.png\" data-src=\"https://img.example/b.png\">",
    )?;
    assert_eq!(
        sources(&note.document.blocks),
        ["https://img.example/b.png"]
    );
    let note = convert_with_attachment("a.png", "<img src=\"a.png\">")?;
    assert_eq!(sources(&note.document.blocks).len(), 1);
    Ok(())
}
