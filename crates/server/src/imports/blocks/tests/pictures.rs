//! Pictures, wherever they are.

use super::*;

#[test]
fn a_picture_is_a_file_with_what_belongs_to_it_below() {
    let link = LinkTarget::External(ExternalUrl::parse("https://a.example/").unwrap());
    let with_all = ImageBlock {
        caption: vec![run("Our dog")],
        width: Some(Width::Pixels(360)),
        link: Some(Arc::new(link)),
        ..image(ImageSource::Archive(file("a/dog.jpg")), "a dog")
    };
    let narrow = ImageBlock {
        width: Some(Width::Percent(3)),
        align: Some(Side::Right),
        ..image(ImageSource::Archive(file("a/dog.jpg")), "")
    };
    let embedded = EmbeddedImage::parse("data:image/png;base64,iVBORw==").unwrap();
    let embedded = image(ImageSource::Embedded(embedded), "");
    let draft = draft([with_all, narrow, embedded].map(Source::Image).into());
    // The same file twice is one.
    let [dog, dot] = &draft.files[..] else {
        panic!("{:?}", draft.files);
    };
    assert_eq!(
        (dog.name.as_str(), dot.name.as_str()),
        ("dog.jpg", "image.png")
    );
    assert_eq!(dot.content, FileContent::Embedded(b"\x89PNG".to_vec()));
    let picture = |file: &WantedFile, alt: &str, width: Option<u8>, align| BlockContent::Image {
        file_id: Some(file.id),
        alt: alt.to_owned(),
        width: width.map(|percent| ImageWidth::try_from(percent).unwrap()),
        align,
    };
    let address = "https://a.example/";
    let href = LinkHref::parse(address).unwrap();
    let expected = [
        picture(dog, "a dog", Some(50), ImageAlign::Start),
        BlockContent::Paragraph {
            text: vec![marked(address, vec![Mark::Link { href }])],
        },
        BlockContent::Paragraph {
            text: vec![marked("Our dog", vec![Mark::Italic])],
        },
        picture(dog, "", Some(10), ImageAlign::End),
        picture(dot, "", None, ImageAlign::Start),
    ];
    let expected: Vec<_> = expected.iter().map(|content| (0, content)).collect();
    assert_eq!(contents(&draft), expected);
    assert_eq!(warned(&draft), []);
}

#[test]
fn a_picture_in_the_text_that_is_too_large_leaves_its_words() {
    let large = STANDARD.encode(vec![0; 1001]);
    let large = EmbeddedImage::parse(&format!("data:image/png;base64,{large}")).unwrap();
    let draft = draft(vec![Source::Image(image(
        ImageSource::Embedded(large),
        "a dog",
    ))]);
    let words = BlockContent::Paragraph {
        text: vec![text("a dog")],
    };
    assert_eq!(contents(&draft), [(0, &words)]);
    assert_eq!(warned(&draft), [(ImportWarning::FilesLeftOut, 1)]);
}

/// Loading it would tell its server who reads the page.
#[test]
fn a_picture_on_the_web_is_a_link() {
    let url = "https://a.example/pixel.gif";
    let remote = |alt| image(ImageSource::Remote(ExternalUrl::parse(url).unwrap()), alt);
    let draft = draft([remote("a cat"), remote(" ")].map(Source::Image).into());
    let href = LinkHref::parse(url).unwrap();
    let line = |text: &str| BlockContent::Paragraph {
        text: vec![marked(text, vec![Mark::Link { href: href.clone() }])],
    };
    assert_eq!(contents(&draft), [(0, &line("a cat")), (0, &line(url))]);
    assert_eq!(draft.files, []);
    assert_eq!(warned(&draft), [(ImportWarning::RemoteImageAsLink, 2)]);
}
