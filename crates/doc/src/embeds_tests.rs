use super::*;

fn frame(href: &str) -> Option<String> {
    embed_of(&LinkHref::parse(href).ok()?).map(|embed| embed.frame)
}

#[test]
fn the_links_of_each_site_become_its_frames() {
    for (href, expected) in [
        (
            "https://www.youtube.com/watch?v=aqz-KE-bpKQ&t=1h2m3s",
            "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ?start=3723",
        ),
        (
            "https://youtu.be/aqz-KE-bpKQ",
            "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ",
        ),
        (
            "https://vimeo.com/76979871/8272103f6e",
            "https://player.vimeo.com/video/76979871?dnt=1&h=8272103f6e",
        ),
        (
            "https://www.openstreetmap.org/?mlat=52&mlon=4#map=10/52/4",
            "https://www.openstreetmap.org/export/embed.html?bbox=3.56055%2C51.79708%2C4.43945%2C52.20292&layer=mapnik&marker=52.00000%2C4.00000",
        ),
        (
            "https://www.figma.com/file/AbCdEf0123456789/x?node-id=1-2",
            "https://embed.figma.com/design/AbCdEf0123456789?embed-host=zettel&node-id=1-2",
        ),
        (
            "https://www.loom.com/share/0281766fa2d04bb788eaf19e65135184",
            "https://www.loom.com/embed/0281766fa2d04bb788eaf19e65135184",
        ),
        (
            "https://open.spotify.com/intl-de/track/4uLU6hMCjMI75M1A2tKUQC",
            "https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC",
        ),
    ] {
        assert_eq!(frame(href).as_deref(), Some(expected), "{href}");
    }
}

/// Whatever a link has in it, the frame is of the site that its kind names, below the path for frames.
#[test]
fn no_link_gets_out_of_the_frame_of_its_kind() {
    let bad = [
        "/", "..", "//", "\\", "@", "#", "?", "&", "%2F", "%00", "\"", "'", "<", ">", ":", ".", "é",
    ];
    for case in embed_cases().cases {
        for bad in bad {
            for at in 0..=case.href.len() {
                let Some((before, after)) = case.href.split_at_checked(at) else {
                    continue;
                };
                check(&format!("{before}{bad}{after}"));
            }
        }
        check(case.href);
    }
}

fn check(href: &str) {
    let Some(embed) = LinkHref::parse(href).ok().and_then(|href| embed_of(&href)) else {
        return;
    };
    let frame = Url::parse(&embed.frame).unwrap();
    assert_eq!(frame.as_str(), embed.frame, "{href}");
    assert_eq!(
        frame.origin().ascii_serialization(),
        embed.kind.origin(),
        "{href}"
    );
    let start = match embed.kind {
        EmbedKind::Youtube | EmbedKind::Loom | EmbedKind::Spotify => "/embed/",
        EmbedKind::Vimeo => "/video/",
        EmbedKind::Openstreetmap => "/export/embed.html",
        EmbedKind::Figma => "/",
    };
    assert!(frame.path().starts_with(start), "{href}: {frame}");
    assert_eq!(frame.fragment(), None, "{href}");
}

#[test]
fn every_kind_is_in_the_examples_and_some_links_are_none() {
    let EmbedCases { sites, cases } = embed_cases();
    assert_eq!(sites.len(), EmbedKind::ALL.len());
    for kind in EmbedKind::ALL {
        let is_one = |case: &&EmbedCase| case.embed.as_ref().is_some_and(|it| it.kind == kind);
        assert!(cases.iter().filter(is_one).count() > 1, "{kind:?}");
    }
    let of_none: Vec<_> = cases.iter().filter(|case| case.embed.is_none()).collect();
    assert_eq!(of_none.len(), 32, "{of_none:#?}");
}
