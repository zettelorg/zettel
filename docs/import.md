# Bringing notes in from Trilium

In Trilium, right-click a note and choose **Export**, with the format "Text as HTML" ("HTML" in older versions). In Zettel, open the settings of
the workspace, choose **Import**, and upload the ZIP file as it is. Before anything is made, a report says how many notes become pages, what is left
out and what will look different.

## What becomes of code

**Scripts and widgets** become pages like any other code note, with their source unchanged. Nothing of Trilium runs in Zettel. Where a label made a
note a program (`widget`, `run`, `customRequestHandler`), the report says so.

**Links in code.** A block of code is plain text here, so a link cannot stay in it. The code is unchanged, and what its links led to stands below it,
each once: a web address, a page or a file. The invisible marks that highlighted code has on every line are no links, and nothing is said about them.
An address that is not safe, such as one that begins with `javascript:`, is left out and reported.

**PHP that stands between the tags of a note**, from `<?php` or `<?=` to `?>`, becomes a block of code. A browser hides it, and so does Trilium, so you
may see it for the first time. Without a `?>` it goes to the end of the note.

## Images

An image without `src` is the largest one that its `srcset` offers, or the `<source>` beside it in a `<picture>`: from the export if it has that file.
A picture that is on the web becomes a link, because loading it would tell its server who reads the page.

## Importing the same export again

Zettel knows each note by its id in Trilium. A note whose page came with an earlier import, is not in the trash and can be opened by you is not imported
again, and **its page stays as it is**. Every other note is imported, also one that an earlier import left out. Versions of Zettel up to 0.3.0 left out
scripts and widgets: import the same export again, and they are added, each below the page of the note that it was under in Trilium. Nothing comes twice.

What an earlier import has made does not change, though:

- A link to a note that was left out then has become plain text, and stays that.
- A page that has moved up, because the note above it was left out, stays where it is.
- What an earlier version lost inside a page, such as the address of a link in code, is not put back.

If you want all of that as it would be made today, move the pages of the earlier import to the trash first and import the export again. Whatever was
changed on them since is then only in the trash.
