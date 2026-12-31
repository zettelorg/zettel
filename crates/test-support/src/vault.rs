//! Folders of notes in Markdown that tests make up: a vault of Obsidian with every feature of it, and a folder that any other
//! program can have written.

use std::io::{Cursor, Write as _};
use std::path::Path;

use anyhow::{Context as _, Result};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::trilium::PIXEL;

/// A file by its path in the folder, with its bytes.
pub type File = (String, Vec<u8>);

fn texts(files: &[(&str, &str)]) -> Vec<File> {
    let files = files.iter();
    files
        .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
        .collect()
}

/// A vault of Obsidian that has everything.
#[must_use]
pub fn vault() -> Vec<File> {
    let mut files = texts(&[
        (".obsidian/app.json", "{}"),
        (".obsidian/plugins/tasks/main.js", "secret()"),
        (".trash/Old idea.md", "Nobody wants this any more."),
        (
            "Home.md",
            "---\ntitle: Our home\naliases: [Start, Front door]\ntags: [family, home/rooms]\ncreated: 2024-02-03\nupdated: 2024-05-06T07:08:09Z\nrating: 1.10\nowner: \"[[Ana]]\"\nsite: https://example.org\nrooms:\n  - Kitchen\n  - Hall\n---\n# Welcome\n\nThe #garden and #garden/roses, not #2024 or `#code`.\nThe next line.\n\n- [[Trip]] and [[trip|our trip]]\n- [[Trip#Day two]] and [[Trip#^packing|what we pack]]\n- [[#Welcome]]\n- [[Kitchen/Soup]] is not [[Soup]]\n- [[Not written yet]] and [[Not written yet|this one]]\n- [by path](Kitchen/Soup.md) and [by name](Ana.md)\n- [web](https://example.org/a#b) and [odd](obsidian://open?vault=Home)\n",
        ),
        (
            "Ana.md",
            "==Ana== likes ==**bold** colours==, and a == b is no highlight. ^ana\n\nBefore %%nobody sees this%% after.\n\n%%\nA whole\n\nparagraph\n%%\n\nThe end.\n",
        ),
        (
            "Trip.md",
            "![[Pictures/map.png]]\n\n# Day one\n\n![[map.png|360]]\nThen ![[map.png|the way|720x400]] and on.\n\n## Day two\n\n![[plan.pdf]]\n\n![[Soup]]\n\n![[Soup#How]]\n\n![[lost.png]]\n\nBoots, socks ^packing\n\n| where | what |\n|---|---|\n| [[Kitchen/Soup\\|soup]] | ![[map.png]] |\n",
        ),
        (
            "Trip/Day one.md",
            "Below [[Trip]]. ![outside](https://example.org/tracker.png)\n",
        ),
        (
            "Kitchen/Soup.md",
            "How\n\n- [ ] salt\n- [x] water\n- [/] onions\n- [-] garlic\n- [?] pepper\n\n> [!tip] Taste *it*\n> Twice.\n> > [!warning]\n> > Hot.\n\n> [!faq]- Why?\n> Because.\n\n> [!recipe] Mine\n> Water.\n\n> A quote.\n",
        ),
        ("Archive/2023/Soup.md", "Another soup, further down.\n"),
        (
            "Formulas.md",
            "Inline $a_b$ and $$c^2$$\n\n$$\n\\int x\n$$\n\nA note[^1] here.\n\n[^1]: Below the line.\n\n```dataview\nLIST FROM #garden\n```\n\n<kbd>Ctrl</kbd> and <u>under</u>\n",
        ),
        ("Broken.md", "---\na: [b\nc: d: e\n---\nThe text is fine.\n"),
        (
            "Board.canvas",
            r##"{"nodes":[{"id":"1","type":"text","text":"# Plan\n\nAsk [[Ana]]","x":0,"y":100},{"id":"2","type":"file","file":"Trip.md","x":0,"y":0},{"id":"3","type":"file","file":"Pictures/map.png","x":300,"y":0},{"id":"4","type":"link","url":"https://example.org","x":0,"y":300},{"id":"5","type":"group","label":"Everything","x":-10,"y":-10}],"edges":[]}"##,
        ),
        ("Pictures/plan.pdf", "%PDF-1.7 the plan"),
        ("Pictures/never shown.pdf", "%PDF-1.7 nobody links to it"),
    ]);
    files.push(("Pictures/map.png".to_owned(), PIXEL.to_vec()));
    // Written on Windows long ago.
    files.push((
        "Kitchen/Caf\u{e9}.md".to_owned(),
        b"Caf\xe9 \x96 good".to_vec(),
    ));
    files
}

/// Notes that link to each other in the way of Markdown, as a site or a repository has them.
#[must_use]
pub fn folder() -> Vec<File> {
    let mut files = texts(&[
        (
            "handbook/README.md",
            "<!-- for the authors -->\n# The handbook\n\n<p align=\"center\">\n  <img src=\"images/logo.png\" width=\"360\" alt=\"Our logo\">\n</p>\n\n[![Build](https://example.org/badge.svg)](https://example.org/ci)\n\n1. [Setup](setup/)\n2. [The first day](./setup/first-day.md#morning)\n3. [Setup](setup/index.md)\n4. [A file](images/list.csv)\n5. [Gone](missing.md)\n\nSee [the list][list], and [[nothing]] here. A #hashtag stays text.\n\n[list]: images/list.csv\n[unused]: https://example.org/unused\n",
        ),
        (
            "handbook/setup/index.md",
            "---\ntitle: Setting up\nweight: 10\ntags: how to, setup\ndraft: false\n---\n\n## Before\n\nBack to the [handbook](../README.md) and the [top](/README.md).\n\n#### Deep\n\n| a | b |\n|:--|--:|\n| 1 | ![logo](../images/logo.png) |\n",
        ),
        (
            "handbook/setup/first-day.md",
            "Intro.\n\n# The first day\n\n- [ ] coffee\n- [~] keys\n\n> [!NOTE]\n> GitHub writes them so.\n\n<details><summary>More</summary>\n\nHidden, with a [link](../README.md).\n\n</details>\n",
        ),
        (
            "handbook/setup/2-second.md",
            "+++\ntitle = \"Hugo\"\n+++\nTwo.\n",
        ),
        ("handbook/images/list.csv", "a,b\n1,2\n"),
    ]);
    files.push(("handbook/images/logo.png".to_owned(), PIXEL.to_vec()));
    files
}

/// A ZIP of these files. Each was changed on another day.
///
/// # Errors
///
/// Fails if a path is none that a ZIP can have.
pub fn pack(files: &[File]) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (number, (path, bytes)) in files.iter().enumerate() {
        let day = u8::try_from(number % 28)? + 1;
        let changed = DateTime::from_date_and_time(2025, 3, day, 12, 0, 0);
        let changed = changed.ok().context("no such day")?;
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(changed);
        zip.start_file(path.as_str(), options)?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// Puts these files into a folder of this machine.
///
/// # Errors
///
/// Fails if one cannot be written.
pub fn unpack(files: &[File], to: &Path) -> Result<()> {
    for (path, bytes) in files {
        let path = to.join(path);
        std::fs::create_dir_all(path.parent().context("no folder")?)?;
        std::fs::write(path, bytes)?;
    }
    Ok(())
}
