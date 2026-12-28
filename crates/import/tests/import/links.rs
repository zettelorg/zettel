//! Links, images and embeds, resolved against the export.

use anyhow::Result;
use zettel_import::{
    Block, EmbeddedImage, FileSource, ImageSource, LinkTarget, NoteLinkText, UnresolvedReason,
    Warning,
};

use crate::support::{blocks, convert, id, only_run, paragraph, target, warnings};

fn note_link(note: &str, text: NoteLinkText) -> Result<LinkTarget> {
    Ok(LinkTarget::Note {
        note: id(note)?,
        text,
    })
}

#[test]
fn every_way_to_point_at_a_note() -> Result<()> {
    for (href, note) in [
        ("Home/50%25%20done.html", "child"),
        ("./Home/../Home/50%25%20done.html", "child"),
        ("Folder/Child.clone.html", "child"),
        ("Folder", "folder"),
        ("Folder/", "folder"),
        ("Picture.jpg", "picture"),
        ("#root/top/home/child", "child"),
        ("#root/top/home/child?viewMode=source", "child"),
        ("#child", "child"),
    ] {
        let blocks = blocks(&format!("<p><a href=\"{href}\">see</a></p>"))?;
        assert_eq!(
            target(only_run(&blocks)?),
            Some(&note_link(note, NoteLinkText::Custom)?),
            "{href}"
        );
    }
    Ok(())
}

#[test]
fn reference_links_follow_the_title() -> Result<()> {
    let child = "Home/50%25%20done.html";
    for html in [
        format!("<a class=\"reference-link\" href=\"{child}\">Child</a>"),
        format!("<a class=\"reference-link\" href=\"{child}\"></a>"),
    ] {
        let blocks = blocks(&html)?;
        let run = only_run(&blocks)?;
        assert_eq!(run.text, "Child");
        assert_eq!(target(run), Some(&note_link("child", NoteLinkText::Title)?));
    }
    Ok(())
}

#[test]
fn attachments_become_file_links() -> Result<()> {
    for href in [
        "1_plan.pdf",
        "api/attachments/attFile/download",
        "#root/top/home?viewMode=attachments&attachmentId=attFile",
    ] {
        let blocks = blocks(&format!("<a href=\"{href}\">plan</a>"))?;
        let Some(LinkTarget::File(file)) = target(only_run(&blocks)?) else {
            anyhow::bail!("{href}: {blocks:?}");
        };
        assert_eq!(file.entry.as_str(), "Top/1_plan.pdf");
        assert_eq!(file.name, "plan.pdf");
        assert_eq!(file.mime, "application/pdf");
        assert!(matches!(&file.source, FileSource::Attachment { id, owner }
                if id.as_str() == "attFile" && owner.as_str() == "home"));
    }
    Ok(())
}

#[test]
fn external_links_are_filtered_by_scheme() -> Result<()> {
    let blocks = blocks("<a href=\"https://a.example/?q=1#x\">a</a>")?;
    assert!(
        matches!(&target(only_run(&blocks)?), Some(LinkTarget::External(url))
            if url.as_str() == "https://a.example/?q=1#x")
    );
    for href in ["javascript:alert(1)", "java&#10;script:alert(1)"] {
        let note = convert(&format!("<a href=\"{href}\">text</a>"))?;
        assert_eq!(note.document.blocks, [paragraph("text")]);
        assert!(
            matches!(warnings(&note).as_slice(), [Warning::LinkRemoved { .. }]),
            "{href}"
        );
    }
    Ok(())
}

#[test]
fn an_address_that_a_page_cannot_have_stands_behind_its_text() -> Result<()> {
    let link = |address: &str, text: &str| format!("<p><a href=\"{address}\">{text}</a></p>");
    for address in ["file:///home/ana/plan.odt", "obsidian://open?vault=garden"] {
        let note = convert(&link(address, "plan"))?;
        assert_eq!(
            note.document.blocks,
            [paragraph(&format!("plan ({address})"))]
        );
        let address = address.to_owned();
        assert_eq!(warnings(&note), [Warning::AddressAsText { address }]);
    }
    // Once is enough.
    let address = "zotero://select/1";
    let note = convert(&link(address, address))?;
    assert_eq!(note.document.blocks, [paragraph(address)]);
    let note = convert(&link(address, ""))?;
    assert_eq!(note.document.blocks, [paragraph(address)]);
    let note = convert(&format!("<p><a href=\"{address}\">x<p>y<p>z"))?;
    let said = note.document.plain_text().matches(address).count();
    assert_eq!(said, 1);
    Ok(())
}

#[test]
fn links_out_of_the_export_become_text_and_are_listed() -> Result<()> {
    for href in [
        "#root/elsewhere/missing1",
        "../../../../etc/passwd",
        "Nowhere.html",
        "api/images/missing1/x.png",
    ] {
        let note = convert(&format!("<p><a href=\"{href}\">text</a></p>"))?;
        assert_eq!(note.document.blocks, [paragraph("text")], "{href}");
        let [link] = note.unresolved_links.items.as_slice() else {
            anyhow::bail!("{href}: {:?}", note.unresolved_links);
        };
        assert_eq!((link.address.as_str(), link.text.as_str()), (href, "text"));
        assert_eq!(link.reason, UnresolvedReason::NotInExport);
    }
    Ok(())
}

#[test]
fn anchors_lead_to_the_page_or_nowhere() -> Result<()> {
    let note = convert("<a href=\"Home/50%25%20done.html#part\">there</a>")?;
    assert_eq!(
        target(only_run(&note.document.blocks)?),
        Some(&note_link("child", NoteLinkText::Custom)?)
    );
    assert_eq!(warnings(&note), [Warning::AnchorLost]);

    let note = convert("<a id=\"here\"></a><a href=\"#here\">up</a>")?;
    assert_eq!(note.document.blocks, [paragraph("up")]);
    assert_eq!(warnings(&note), [Warning::AnchorLost]);
    Ok(())
}

#[test]
fn images_come_from_attachments_notes_the_web_or_themselves() -> Result<()> {
    let source = |src: &str| -> Result<ImageSource> {
        let blocks = blocks(&format!("<img src=\"{src}\">"))?;
        match blocks.as_slice() {
            [Block::Image(image)] => Ok(image.source.clone()),
            other => anyhow::bail!("{src}: {other:?}"),
        }
    };
    for (src, entry) in [
        ("Home_photo.png", "Top/Home_photo.png"),
        (
            "api/attachments/attImage/image/photo.png",
            "Top/Home_photo.png",
        ),
        ("Picture.jpg", "Top/Picture.jpg"),
        ("api/images/picture/Picture.jpg", "Top/Picture.jpg"),
    ] {
        assert!(
            matches!(source(src)?, ImageSource::Archive(file) if file.entry.as_str() == entry),
            "{src}"
        );
    }
    assert!(matches!(
        source("https://a.example/i.png")?,
        ImageSource::Remote(_)
    ));
    let data = "data:image/png;base64,AAAA";
    assert_eq!(
        source(data)?,
        ImageSource::Embedded(EmbeddedImage::parse(data)?)
    );
    Ok(())
}

#[test]
fn a_missing_image_leaves_its_alternative_text() -> Result<()> {
    let note = convert("<p>a <img src=\"nope.png\" alt=\"chart\"> b</p>")?;
    assert_eq!(note.document.blocks, [paragraph("a chart b")]);
    let address = "nope.png".to_owned();
    assert_eq!(warnings(&note), [Warning::MissingImage { address }]);
    Ok(())
}

#[test]
fn notes_shown_inline_become_links() -> Result<()> {
    let note = convert("<section class=\"include-note\" data-note-id=\"child\">&nbsp;</section>")?;
    let run = only_run(&note.document.blocks)?;
    assert_eq!(target(run), Some(&note_link("child", NoteLinkText::Title)?));
    assert!(run.text.starts_with("Child"));
    assert_eq!(
        warnings(&note),
        [Warning::IncludedNoteAsLink { note: id("child")? }]
    );

    Ok(())
}

#[test]
fn embeds_and_previews_become_links() -> Result<()> {
    for html in [
        "<figure class=\"media\"><oembed url=\"https://v.example/1\"></oembed></figure>",
        "<iframe src=\"https://v.example/1\"></iframe>",
        "<video><source src=\"https://v.example/1\"></video>",
        "<section class=\"link-embed\" data-url=\"https://v.example/1\"></section>",
    ] {
        let note = convert(html)?;
        let run = only_run(&note.document.blocks)?;
        assert_eq!(run.text, "https://v.example/1", "{html}");
        assert!(
            matches!(target(run), Some(LinkTarget::External(_))),
            "{html}"
        );
    }
    Ok(())
}

#[test]
fn links_to_attachments_without_content_are_listed() -> Result<()> {
    for href in [
        "gone.pdf",
        "api/attachments/attGone/download",
        "#root/x?attachmentId=nobody",
    ] {
        let note = convert(&format!("<p><a href=\"{href}\">text</a></p>"))?;
        assert_eq!(note.document.blocks, [paragraph("text")], "{href}");
        let reasons: Vec<_> = note
            .unresolved_links
            .items
            .iter()
            .map(|l| l.reason)
            .collect();
        assert_eq!(reasons, [UnresolvedReason::FileMissing], "{href}");
        let address = href.to_owned();
        assert_eq!(warnings(&note), [Warning::MissingAttachment { address }]);
    }
    Ok(())
}
