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
    // Where a page that allows the source lets a frame be: below a path that ends in `/`, or at exactly the path.
    let source = Url::parse(&embed.kind.source()).unwrap();
    let is_allowed = if source.path().ends_with('/') {
        frame.path().starts_with(source.path()) && frame.path() != source.path()
    } else {
        frame.path() == source.path()
    };
    assert!(is_allowed, "{href}: {frame}");
    assert_eq!(frame.fragment(), None, "{href}");
}

/// A source names one site and one path of it. A page that allowed a whole site would allow its sign-in page too.
#[test]
fn the_source_of_a_kind_is_a_path_of_its_site() {
    for kind in EmbedKind::ALL {
        let written = kind.source();
        let source = Url::parse(&written).unwrap();
        assert_eq!(source.as_str(), written, "{kind:?}");
        assert_eq!(source.scheme(), "https", "{kind:?}");
        assert_eq!(source.origin().ascii_serialization(), kind.origin());
        assert!(source.path().len() > 1, "{written} is the whole site");
        assert_eq!((source.query(), source.fragment()), (None, None));
        // Nothing that means more than itself where a page lists its sources, or that ends the list.
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "/:.-".contains(c);
        assert!(written.chars().all(is_plain), "{written}");
    }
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
    assert_eq!(of_none.len(), 30, "{of_none:#?}");
}
