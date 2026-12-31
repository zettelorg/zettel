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
        Block::Text(_) | Block::Code(_) | Block::Divider | Block::Table(_) | Block::File(_) => None,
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
