# Import

Zettel brings notes in from **Trilium**, and pages from **another workspace of Zettel**, on this server or on another one. You hand over
one ZIP. The server finds out by itself which of the two programs has made it, shows what would come along and what would not, and makes
no page before you say so.

## Making the file

- **In Trilium**, right-click the note at the top of the tree, or one further down, and choose **Export**, with its subnotes and as HTML.
- **In Zettel**, choose **Export** in the menu of a page or of a space, or in the settings of the workspace under **General**, or run
  `ztl export family.zip`. Markdown and HTML are both read: everything is taken from the [files for Zettel](export.md#the-files-for-zettel) in the
  archive. So a change that you make to the Markdown or HTML in it is not imported.

Upload the file as it is. A ZIP that was unpacked and packed again is read as well, if nothing in it has another place or name.

## Bringing it in

- **In the browser:** **Settings → Import**.
- **With `ztl`**, signed in with `ztl login --password`: `ztl import family.zip` sends the file and shows the report, and
  `ztl imports start <IMPORT> …` makes the pages. [ztl.md](ztl.md) has an example.
- **By the API**, with a session: `POST /api/workspaces/{workspace_id}/imports?name=…` takes the bytes, `GET …/imports/{import_id}` has the report
  once the import is `ready`, and `POST …/imports/{import_id}/start` begins. No API token gets at imports.

Everything goes under one new page, in the place that you choose. It takes `edit` there. The import runs on the server: you can close the
window, and a server that starts again goes on with it. If you stop it, the pages that are there stay.

A page from Trilium has the time of its import: Trilium does not write into an export when a note was made.

**Importing the same file twice makes no page twice.** A note or page that an earlier import has brought into this workspace, and that you can
open and that is not in the trash, is left as it is. Only the others are made, and links lead to those that are there. This is by the id that a page
has where it comes from, so it also holds for a later export of the same pages: what has changed there since is not taken over.
Pages that were made here in another way do not count: an export that you import into the workspace that it came from is a second copy.

## What comes from Trilium

**Scripts and widgets** become pages like any other code note, with their source unchanged. Nothing of Trilium runs in Zettel. Where a label made a
note a program (`widget`, `run`, `customRequestHandler`), the report says so.

**Links in code.** A block of code is plain text here, so a link cannot stay in it. The code is unchanged, and what its links led to stands below it,
each once: a web address, a page or a file. The invisible marks that highlighted code has on every line are no links, and nothing is said about them.
An address that is not safe, such as one that begins with `javascript:`, is left out and reported.

**PHP that stands between the tags of a note**, from `<?php` or `<?=` to `?>`, becomes a block of code. A browser hides it, and so does Trilium, so you
may see it for the first time. Without a `?>` it ends before the next tag of the note: words, links and pictures behind it are never taken for code. In
code that is marked as such it stays a part of that.

**Words that only look like a tag**, such as `if a <b and c`, stay as they were typed. A browser hides everything up to the next `>`.

### Images

An image without `src` is the largest one that its `srcset` offers, or the `<source>` beside it in a `<picture>`: from the export if it has that file.
A picture that is on the web becomes a link, because loading it would tell its server who reads the page.

### Importing the same export again

A note that an earlier import left out is imported the next time. Versions of Zettel up to 0.3.0 left out
scripts and widgets: import the same export again, and they are added, each below the page of the note that it was under in Trilium. Nothing comes twice.

What an earlier import has made does not change, though:

- A link to a note that was left out then has become plain text, and stays that.
- A page that has moved up, because the note above it was left out, stays where it is.
- What an earlier version lost inside a page, such as the address of a link in code, is not put back.

If you want all of that as it would be made today, move the pages of the earlier import to the trash first and import the export again. Whatever was
changed on them since is then only in the trash.

## What comes from Zettel

| Comes along                                                                                    | How                                                                                                                                                    |
| ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| the tree and its order, titles, icons and other names                                          | as they were                                                                                                                                           |
| when a page was made and edited last                                                           | as it was. A time before 1970 is the beginning of 1970, and one that is still to come is the moment of the import                                      |
| every kind of block with all that it says, such as colors, widths, merged cells and long lines | as it was. A block that the other server did not know itself is a paragraph with its text                                                              |
| pictures and files                                                                             | with their names and bytes. For a file that no text shows, you choose whether it goes to the end of its page or stays out                              |
| tags                                                                                           | those that you leave ticked. A tag that the workspace has already is used as it is, and a new one gets the color that it had                           |
| links between pages                                                                            | to the new pages. A link to a page that is neither in the file nor here already becomes text                                                           |
| databases, with their columns, options, views and rows                                         | as they were: names, kinds, colors, order, filters, sorts, groups, hidden columns and widths                                                           |
| what pages have values of, also outside of a database                                          | as it was. A property of the workspace is found by its name: see [below](#properties-and-databases)                                                    |
| comments, open and resolved, on the page or on some words, with their times                    | **in your name**. One by somebody else begins with the name of who wrote it, and a long one can become two, each with the name. Nobody is told of them |
| spaces, in an export of a whole workspace                                                      | each as a page with its pages below it. A space of its own could be open to people whom you did not think of                                           |

| Stays out                                     | Why                                                                                                                |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| who can open a page, groups, and public links | An import gives nobody access and publishes nothing. Whoever can open the place that you choose can open the pages |
| who made and changed a page                   | They are yours now. A file cannot say that somebody else did                                                       |
| mentions of people                            | They become the name as text, because the same person can have another account here, or none                       |
| people in properties and in filters           | For the same reason, and a name is no value there. You stay in them yourself, if the file says that it is you      |
| older versions and the trash                  | An export does not have them                                                                                       |

**Comments that you wrote yourself** have no name before them. Whether you did is what the file says, and whoever made the file can write anything into it: the
report says how many come in as yours, so look at them if the file is from somebody else.

If a page has more comments than your server has memory for, its text comes first, and then as many of them as there is room for. The report says how many are
missing. A comment whose words are not on the page any more stays, with the words that it was about.

### Properties and databases

**Nothing that your workspace has already is changed or renamed.**

- A property that the workspace has under the same name and of the same kind is used as it is, whatever its case and accents. Its options are found by
  their names too, and keep their colors and their order. Where a value or a filter needs an option that it does not have, the option is added after the
  others, and the report says so.
- If the workspace has a property of that name and of **another kind**, the values and the column stay out. The report says so **before you start**, and
  so it does of options that would be added: give yours another name, look at the report again, and they come along.
- A property that belongs to a database comes with it, and the columns of two databases never get mixed up. If a page has a value of a property whose
  database is not in the file, or if whoever made the export was not told where it belongs, it becomes a property of the workspace. If its name is that of
  another property, in the file or here, it gets one of its own, such as "Status (2)".
- A relation leads to the new pages. A page that is not in the file, or that whoever made it could not open, is left out of it and counted.
- A filter comes along whole or not at all. Without one of the options, tags, pages or people that it names it would show rows that it hid, so it stays out
  and is counted. Sorts and groups by something that did not come along stay out too, and the rest of the view is there.
- An option is only added to a database that was there before if you may edit that. Otherwise the value stays out and is counted.
- If the text of a database is too long for one page, it goes on in pages below the page of the import, because what is below a database is a row.
- What is more than [there can be](databases.md) stays out and is counted: 500 properties in a workspace, 100 columns and 50 views in a database, 500
  options, and 100 things in one value.

A tag that only a filter names is among those that you can tick. If you leave it out, the filter stays out as well.

**Rows that an earlier import has brought stay as they are**, with their values. A new row in a later export of the same database becomes a row of the
database that is there. Its columns and views stay as they are too, so a value in a column that is new in the later export stays out and is counted. An export
that you imported with a version of Zettel before databases came without them: move those pages to the trash and import it again.

The report names each of these that the file has, with how often, and every page that is not in the file or cannot be read. A page whose
file in the archive is damaged is made with its title and as many of its comments as can be read, and has that file on it. If a page could not be read any
more when the export was made, the archive has none of its content: it is made with its title and its comments, and the report says that its content is
damaged. A page that was below
one that whoever made the export could not open goes to the top, and is named as well.

An export of a **newer Zettel** than yours is not read at all, because an older server could get it wrong. Update the server first.

[limits.md](limits.md#bringing-notes-in) says how large a file can be.
