# Import

Zettel brings notes in from **Obsidian**, from **any folder with notes in Markdown**, from **Notion**, from **Trilium**, and pages from **another workspace of
Zettel**, on this server or on another one. You hand over one ZIP. The server finds out by itself what it is, shows what would come along and what
would not, and makes no page before you say so.

## Making the file

- **Of a vault of Obsidian or any other folder of Markdown**, zip the whole folder, with its pictures and other files. `ztl import` takes the folder
  as it is, and packs it by itself.
- **In Notion**, open **Settings → Export all workspace content**, or choose **Export** in the menu of a page, with its subpages. **HTML** keeps more than
  **Markdown & CSV**: see [below](#what-comes-from-notion). Both are read.
- **In Trilium**, right-click the note at the top of the tree, or one further down, and choose **Export**, with its subnotes and as HTML.
- **In Zettel**, choose **Export** in the menu of a page or of a space, or in the settings of the workspace under **General**, or run
  `ztl export family.zip`. Markdown and HTML are both read: everything is taken from the [files for Zettel](export.md#the-files-for-zettel) in the
  archive. So a change that you make to the Markdown or HTML in it is not imported.

Upload the file as it is. A ZIP that was unpacked and packed again is read as well, also with the folder around it, if nothing
in it has another place or name.

## Bringing it in

- **In the browser:** **Settings → Import**.
- **With `ztl`**, signed in with `ztl login --password`: `ztl import family.zip` or `ztl import ~/Notes` sends the file or the folder and shows the report, and
  `ztl imports start <IMPORT> …` makes the pages. [ztl.md](ztl.md) has an example.
- **By the API**, with a session: `POST /api/workspaces/{workspace_id}/imports?name=…` takes the bytes, `GET …/imports/{import_id}` has the report
  once the import is `ready`, and `POST …/imports/{import_id}/start` begins. No API token gets at imports.

### What the report says

Before you start, and once it is done, the report says what does not come along as it was, each with how often and in how many notes. Each line opens to
those notes. For a link or a picture that leads nowhere, an address that is not safe or became text, a file that is missing and a comment
that no reader has seen, each note also shows what it was: the address, the name or the first words. `ztl imports list-items <IMPORT> --warning link_removed`
and `GET …/imports/{import_id}/items?warning=link_removed` say the same, in `details`.

- It is the text as it was in the file, cut after 200 characters, and never a link that you can press.
- A note has up to 20 of them for each line, and says how many more there are. An import keeps up to 4 MiB of them in all: for the notes after that
  the report still counts, and no longer shows what it was.
- Only whoever has uploaded the file sees them. An admin who looks at the import of somebody else sees numbers, no notes and none of this.
- They go with **Delete what is kept** once the import is over, or `ztl imports delete-record <IMPORT>`.

What shows nothing in the note either is no loss, and the report is silent about it: the icon in a link, an `<img>` without an address and without words, and
a link that leads to the top of its own note (`#`, `#/`).

### Where it goes

Everything goes under one new page, in the place that you choose. It takes `edit` there. The import runs on the server: you can close the
window, and a server that starts again goes on with it. If you stop it, the pages that are there stay.

A page from Trilium has the time of its import: Trilium does not write into an export when a note was made.

A page from Markdown has the times that its note says (`created`, `updated`, `modified` and the like at its top, and `date` if there is no other). One that
no page can have, in the future or before 1970, is only in the table at the top, where `date` always stays. If a note says none, it has the
time of its file in the ZIP, unless all files have the same one: that is when they were packed or copied. A ZIP has no time zone, so such a time can be
some hours off.

**Importing the same file twice makes no page twice,** unless you say so for a folder of notes. A note or page that an earlier import has brought into this workspace, and that you can
open and that is not in the trash, is left as it is. Only the others are made, and links lead to those that are there. This is by the id that a page
has where it comes from, so it also holds for a later export of the same pages: what has changed there since is not taken over.
Pages that were made here in another way do not count: an export that you import into the workspace that it came from is a second copy.

## What comes from Obsidian and from Markdown

It is a vault of Obsidian if it has the folder `.obsidian`, or if a note names another one in double brackets. Everything else is Markdown.

**A folder is a page**, with everything in it below. The note that belongs to it is its text: `Trip.md` beside the folder `Trip`, or `index.md`, `README.md`
or `Trip.md` in it. A folder that has only pictures and files in it is no page. If the ZIP has one folder with everything in it, that is not made a page.

| In a note                                                        | On its page                                                                                                                                                                                                                                                                   |
| ---------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `title` at its top                                               | the title. Without it, in Markdown the heading that the note begins with, and else the name of the file, which is another name of the page if it is not the title                                                                                                             |
| `aliases`                                                        | other names, up to ten                                                                                                                                                                                                                                                        |
| `tags`, and in Obsidian `#tags` in the text                      | tags, those that you leave ticked. `#home/rooms` is one tag with that name. The words stay in the text                                                                                                                                                                        |
| all other properties                                             | a table at the top, with each value as it was written. What cannot be read as properties stands there as code                                                                                                                                                                 |
| links to other notes, by a path or as `[[name]]`                 | links to their pages. `[[name]]` finds a note as Obsidian does: by its path, beside the note, or the one with the fewest folders above it, and a folder only if there is no such note                                                                                         |
| a link to a heading or a block (`[[Trip#Day two]]`, `#^packing`) | a link to the page. The words of the heading stay                                                                                                                                                                                                                             |
| pictures and files, also as `![[map.png\|300]]`                  | on the page, with their width. Videos and sound play there. A picture in a table or a heading comes after it                                                                                                                                                                  |
| an address on the web without brackets                           | a link                                                                                                                                                                                                                                                                        |
| a picture on the web                                             | a link, because loading it would tell its server who reads the page                                                                                                                                                                                                           |
| `![[Another note]]`                                              | a link to it                                                                                                                                                                                                                                                                  |
| callouts, quotes, lists, tables, code                            | the same here. A callout that is folded (`[!faq]-`) is a toggle, and one of a kind that Obsidian does not know is a note                                                                                                                                                      |
| tasks                                                            | tasks. Every state but open and done, such as `[/]`, is open                                                                                                                                                                                                                  |
| `==highlights==`                                                 | text with a color behind it                                                                                                                                                                                                                                                   |
| formulas (`$…$`, `$$…$$`)                                        | formulas ([blocks.md](blocks.md#formulas))                                                                                                                                                                                                                                    |
| footnotes, HTML                                                  | as they are written: a page draws none of them                                                                                                                                                                                                                                |
| a canvas                                                         | a page with what is written on its cards, from the top down, and the canvas as a file                                                                                                                                                                                         |
| a drawing of Excalidraw                                          | the words of the note, and the note itself as a file: the drawing is in it                                                                                                                                                                                                    |
| `%%comments%%`                                                   | **left out**, as Obsidian shows them to nobody who reads the note. One that begins in the middle of a line ends in the same paragraph or at the end of a line, and `100%%` is no comment. Where it is not certain what is one, all of it stays, and the report names the note |

Hidden files stay out, and the report says how many: the settings of Obsidian, its trash, and what systems put beside files. A link to a note that is
not there is its text, with the address behind it if that says something else. Files that no note shows go to the end of the page of their folder, or on a page
"Files", if you choose so. A note that cannot be read, or is longer than 16 MiB, has a page with its file on it. A file
whose name no path can have, a link to another file, and one that unpacks to more than 200 times its size stay out, and the report names each.

**A note in a folder has no id.** It is known by its path in the folder that was packed. So if you import the same folder again later, a note that is
at the same path is left as it is, also if its text has changed since. A note that was moved or renamed in between is another one, and comes in as a second
page.

Whether two folders are the same one, only you know: the diary of somebody else has a note for each day as well, and your notes at work can have the same templates
as those at home. So the report asks if an earlier import can be of the same folder, because half of the smaller one of the two has the same paths:

- **Go on with that import**: a note that has a page gets no second one. New notes go where they are in the folder, also below pages that are there, and **whoever
  can open those can open them**. If a public link shows such a page, you are asked about that too.
- **Import it as a new folder**: every note gets a new page.

The first is what happens if you say nothing, if nothing in the folder has changed, or at least three notes and half of the smaller
folder say the same as then. Otherwise it is the second. Empty notes count
for neither. With `ztl` or the API you say it with `earlier_folder`, which is `go_on` or `as_new`.

If you go on, pages that are there stay as they are, so a new file that no new note shows goes on a page "Files", if you want such files.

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

### Relation maps

A relation map becomes a page with a diagram and a list. The diagram has a box for each note on the map and an arrow for each relation between two of
them, with its name, as the map of Trilium has them. The list has a link to the page of each note, because a box of a diagram leads nowhere.

- Where the notes stood is not kept: the diagram is laid out anew.
- The labels of the map hold as in Trilium: with `displayRelations` only the relations that it names are drawn, and otherwise none that `hideRelations`
  names. Those that Trilium makes of links by itself (`internalLink`, `imageLink`, `includeNoteLink` and `relationMapLink`) are drawn only if
  `displayRelations` names them. Two relations of one name from one note to the same other one are one arrow.
- The export has no title of a note that is not in it or was deleted since. Such notes are left out, and the report says how many.
- With more than 200 notes or 400 arrows nobody could read the diagram. There is the list alone then.
- A map that cannot be read, or that is larger than 256 KiB, is a page with its file.

**Note maps** still stay out: they have nothing of their own, and draw what is around a note.

### Images

An image without `src` is the largest one that its `srcset` offers, or the `<source>` beside it in a `<picture>`: from the export if it has that file.
A page that loads its images late has something tiny in `src` and the address of the image somewhere else, such as in `data-src`: then that one is taken.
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

## What comes from Notion

The ZIP of Notion has another ZIP in it, or several for a large workspace. Upload it as it is: all parts are read as one. If Notion has sent you the parts
one by one, put them together into one ZIP.

| In Notion                                       | Here                                                                                                                                                                                    |
| ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| pages and their subpages                        | pages, in their order, with their whole titles. HTML has the icon of a page as well, if it is an emoji                                                                                  |
| links between pages                             | links to the new pages, also those that lead to `notion.so`. One to a page that is not in the export becomes text, and is reported                                                      |
| to-dos, toggles, callouts, quotes, code, tables | the same. A callout keeps its icon if it is an emoji, and its color from HTML                                                                                                           |
| headings that can be folded                     | toggles. In Markdown a toggle is an item of a list, and what was in it stands below it                                                                                                  |
| equations                                       | [formulas](blocks.md#formulas), in a line and on a line of their own. One of more than 5,000 characters stays as code, and is reported                                                  |
| pictures and files                              | with the page. Videos and sound play there. One that no text shows, such as a cover or what is in a property for files, goes to the end of its page, if you want it                     |
| bookmarks                                       | a link with the title of the page, and what that says of itself                                                                                                                         |
| columns on a page, and the table of contents    | what is in the columns is there, one below the other. A table of contents is left out. Both are reported                                                                                |
| a database that stands in a page                | its rows are shown at the same place, if you export as HTML. Markdown has only a link there, so it is a link to the database                                                            |
| a linked view of a database elsewhere           | the whole database at that place, because no export has the filters of the view, and this is reported. If the database is not in the export, the rows that were shown are a plain table |
| comments                                        | only HTML has them, and only if you ask for them when you export. See below                                                                                                             |

### Databases

Each database becomes one, with its rows below it, and each row is a page with what was on it. A row on which nothing was written is a page with its values.

**HTML says what kind a column is, and a CSV does not.** From a CSV each column is what all of its cells look like: a number, a day, yes or no, an address on the
web, pages of the export, or names that come again and again, which are options. If a single cell does not fit, or it could be something else, the column is text,
and nothing in it is lost: `007`, `1,5`, `$3` and a number of a telephone stay as they were written. The report says that the kinds are guessed, so look at them
before you go on working with the database.

- Formulas, rollups, people, files and who made a page are text, as they were at the time of the export. The report names these columns.
- A date with a time, or a number with a currency, is text, because a value here has neither. If only one cell of a column is like that, the whole column is.
- A column stays text if a single cell would not come back exactly as it was: `1.10` in a CSV, `1.234,567`, or two options that differ in case only.
- A page that you export alone, without the database it is a row of, has its properties at the top of its text.
- A text of more than 2,000 characters does not fit in a cell. It stands at the top of the page of its row, with the name of its column. A very long one is there as a text file.
- An export as HTML has most databases twice: in the page, and as a CSV, which also has what a view hides. Rows with the same title are told apart by what both say. If that
  is not enough, and the CSV has different values for them, these are left out, and the report says in which columns.
- Only the table comes along: no export has the boards, calendars, filters and sorts of a database.
- From HTML, a page with the property for when it was made or edited last has these times here. Other pages have the time of their import.

### Comments

Notion says that an export as HTML can have the comments on a page, and describes nowhere how they are written. Whatever stands on a page beside its text is kept as
text at the end of that page, so no comment is lost. They do not become comments of Zettel.

### Importing the same export again

Notion gives every page an id, and has it in the name of each file. So a page that is here already is found again, whatever it is called by now, also if one export
was HTML and the other Markdown. A row without a file is known by its database and its title. New rows of a database that is here get their values in its columns, by
the names of these.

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
