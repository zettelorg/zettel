# Blocks with more in them

Most blocks are text. This page is about those that do something: what plays, what lists, what folds and what is set as a formula.
[html-blocks.md](html-blocks.md) has the blocks that show HTML and diagrams, [embeds.md](embeds.md) the ones that show another site, and [tables.md](tables.md) the one that shows
the rows of a database.

## Videos and sound

A video or a recording that you drop on a page, paste or choose with `/file` plays there, above the row with its name. Press the row to choose the
block, and the arrow in it to save the file.

- **What plays:** MP4, WebM and the films of an iPhone (`.mov`) as video; MP3, M4A, Ogg, WAV and FLAC as sound. What a file is, Zettel reads from
  its bytes and not from its name. Whether a browser can play what is inside is up to the browser: an iPhone can record films that Firefox
  cannot show. The block says then that it could not be played, with a way to try again, and the file can still be saved.
- **Nothing plays by itself.** Before you press play, the browser loads only how long it is and its first picture. After that it loads the
  part that you are at, so you can jump to the end of a long recording.
- **Whoever can read the page can play it**, also somebody with a public link. In an older version of a page a file is a link.
- In an export, and in the Markdown that a program reads, it is a link to the file.

## A list of the headings

`/contents` puts a block on the page that lists its headings, and follows them while you and others write. Press one, and the page goes there. Nothing
of the list is stored: it is read from the page each time, for everybody who reads it, also by a public link. In Markdown it is `[TOC]` on a line
of its own, and in an export as HTML the list is there with its links.

## Folding

A toggle folds the lines inside of it, by the arrow in front of it. Every heading with something below it has a small arrow too, behind its words,
which shows when the pointer is over the heading. Press it, or press Ctrl and Enter (Cmd on a Mac) with the caret in the heading, and everything up to
the next heading of the same size or larger is folded away.

- **What you fold, you fold for yourself.** It is not written into the page, and nobody else sees it. This browser remembers it for the 200 pages on
  which you have folded something last, until you sign out. Somebody with a public link can fold as well, and nothing of that is kept.
- **Whatever leads into a folded part opens it:** the list of the headings, a comment, a mention, the caret, and the browser's own search in a
  browser that can look into hidden text.
- **Nothing else folds anything.** If a line that you see would come into a folded part, because you or somebody else moved, deleted or joined
  something, that part opens. A toggle that is moved takes its lines along, and stays closed.

## Formulas

Write a formula between two `$$` in a line, such as `$$e = mc^2$$`, or mark some words and press the sign for a sum in the bar above them (Ctrl,
Shift and E). For one on a line of its own, choose `/formula`, or type `$$` and a space at the start of a line. Put the caret into a formula, or
press it, and its source is there to change. A single `$` is only a sign: a text about money stays as it is.

Formulas are in the notation of LaTeX, as mathematics in most programs is. Zettel draws them in your browser, with a library
([Temml](https://temml.org)) that is fetched only by a page that has one.

- **A formula is a stranger's text and is treated as one.** It is read beside the page, by a worker that is ended if it takes longer than three
  seconds. It makes no link, loads no picture, and cannot draw outside of its own place. A formula has at most 5,000 characters.
- **If something is wrong with it**, its source stands there, underlined. Of a formula on its own line, the reason stands below it.
- **All of it can be reached.** A formula in a line goes on in the next one behind a sign such as `+` or `=`. One that cannot be divided, such as a
  wide matrix, scrolls sideways.
- **In Markdown**, as programs and exports have it, a formula in a line is ``$`e = mc^2`$``, and one on its own is a fence with `math` behind it. That
  is how GitHub and GitLab write them. A paragraph between two `$$` is read as well. An export as HTML has the source.
- **From other programs:** the formulas of Obsidian (`$…$` and `$$…$$`), of Notion and of Trilium come along as formulas.
- A comment cannot have one, and the assistant shows those in its answers as their source.

If two people change a formula at the same time, both changes stay, as in any other text.
