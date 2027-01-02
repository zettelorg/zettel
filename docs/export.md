# Export

Everything that you can open leaves Zettel as files in one ZIP: the whole workspace, one space, or a page with the pages below it.
The pages are Markdown, or HTML that every browser opens, in folders like the tree, each with a folder for its pictures and files. A
folder `zettel/` has what neither of them can say, so that Zettel can read an export back without loss: [import.md](import.md) says how, also
into another workspace or on another server. This page describes the format, so that other programs can read it too.

## Getting one

- **In the browser:** **Export** in the menu of a page, in the menu of a space in the list of spaces, and in the settings of the
  workspace under **General**.
- **With `ztl`:** `ztl export family.zip`, with `--space <SPACE>` or `--page <PAGE>` for a part and `--format html` for HTML. The
  file has its name only when all of it has arrived. [ztl.md](ztl.md) has more.
- **By the API:** `GET /api/workspaces/{workspace_id}/export`, `…/spaces/{space_id}/export` and `…/pages/{page_id}/export`, each
  with `?format=markdown` or `?format=html`. A token needs the scope `read`.

| What is exported             | Who may                                                          |
| ---------------------------- | ---------------------------------------------------------------- |
| the workspace                | every member, guests too: each gets the pages that they can open |
| a space                      | full members who can open the space, and no guest                |
| a page with what is below it | whoever can open the page                                        |

**An export has the pages that its reader can open, and says nothing of any other.** An admin who exports a workspace does not get the
private pages of other people. A guest gets the pages that were shared with them. A token for one space gets that space. A page whose
access was taken away while the export ran is not in it. Pages in the trash and older versions of a page are not exported. Somebody
who reads a page by a public link cannot export it. The comments on a page go with it, for whoever can open the page, and only in
the folder `zettel/`: [the file of the page](#zettelpagespage-idjson) has them, and its Markdown or HTML has nothing of them.

**Whoever is no longer let in gets no further page.** With each page the server asks again whether the session or the token that began
the export is still good, and what role its owner has. Once the session has ended, the token is revoked, the account is disabled, or
its owner has left the workspace or has a lower role than at the beginning, such as a member who became a guest, the connection ends.
What has arrived then has no directory and no `zettel/export.json`, so no program opens it, and it names no page that was still to
come.

The archive is written while it is sent, page by page, so a workspace of any size needs little memory. The answer has no length,
and **it is whole only if its last entry is `zettel/export.json`**. A download that broke off has no directory, and no program opens
it. One export runs at a time for an account, and four on a server; whoever comes after that waits ten seconds and is then told to
come back. A reader who takes less than 16 KiB a second loses the connection, and so does an export after twelve hours.
[limits.md](limits.md#exports) has these numbers, and how many pages a server can export at once. A link on another site begins no
export in the browser of somebody who is signed in, where the browser says where a request comes from, as all current ones do: it
would take their turn. Whoever clicks one gets the app, where they can export what they want, and what a page asks for by itself is
refused with the status 403 and the code `cross_origin`. An address that you type or keep as a bookmark works, and so does every program with a token.

### When a download breaks off

The browser says only that it failed. As long as Zettel is open in the tab where the download began, it says why. `ztl export` says it as well, and keeps no
file. A program asks `GET /api/workspaces/{workspace_id}/export/state`: it has the `state` of the last export that was begun there, and `why` it broke off.

| `why`               | What happened                                                                                                    |
| ------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `not_taken`         | the connection was closed from the other side, as by whoever stops a download, or took less than 16 KiB a second |
| `took_too_long`     | it took longer than twelve hours                                                                                 |
| `not_allowed`       | whoever began it may not read any more what was left of it, or has a lower role now                              |
| `not_enough_memory` | it had more files than the server had memory for, beside the other exports                                       |
| `server_stopped`    | the server was stopped                                                                                           |
| `server_fault`      | something is wrong on the server                                                                                 |

A person is told of every export that they began at a browser, and a token of those that were begun with it alone. Whoever is signed out or no member any more is told
nothing. The server keeps this in memory, so one that was started anew says `never`. Its log says `an export ended early` for each, and the reason in full, but for
`not_taken`, which is not a fault.

## What is in it

```text
Family.zip
├── General/                      a space: only an export of a workspace has this level
│   ├── Trip.md                   a page (Trip.html as HTML)
│   └── Trip/                     what belongs to it
│       ├── Packing list.md       a page below it
│       └── _files/               its pictures and files, and never a page
│           ├── map.png
│           └── chart.svg.txt     a file that a browser would run
├── Shared with me/               pages whose space the reader cannot open
├── Further down/                 only if a page is too far down for its path
├── index.html                    as HTML only: the tree, with a link to every page
├── Left out.txt                  only if something is missing
└── zettel/                       for Zettel
    ├── pages/<page id>.json      one for each page
    └── export.json               the manifest, the last entry
```

An export of a space has its top pages at the top of the archive, and an export of a page has `Trip.md` and `Trip/` there. A page
below one that the reader cannot open is at the top of its space, as in the sidebar.

### Names

A name is made from the title of a page, or from the name of a file, so that every system takes it:

- It is in Unicode NFC. Each of `< > : " / \ | ? *`, every control character and every character that turns text around becomes
  `_`. White space becomes single spaces, and dots and spaces at both ends go.
- It has at most 80 units of UTF-16, which is how Windows and macOS count: one for most characters, two for an emoji. And it has
  at most 200 bytes. A file keeps its ending.
- A name that shows nothing is `Untitled`. A name that Windows keeps for a device (`CON`, `NUL`, `COM1`, `CONIN$`, `CLOCK$`, …)
  gets a `_`.
- Two names in one folder never differ only in case, in the form of their letters or in their accents: `Straße` and `STRASSE` are
  one name by this rule, `ﬁle` and `file`, `Café` and `Cafe`. That is more than any file system takes for the same. The second
  `Plan` is `Plan 2`, the third `Plan 3`. Pages come first, in their order.

Names in the archive are UTF-8 with `/` between folders. None is absolute and none has `..`. The true title of a page is in its
Markdown, in its HTML and in its file for Zettel.

### Paths

**A whole path has at most 200 units of UTF-16**, however deep the tree is and however long its titles are. Windows takes 259 for a
path in most programs, from the letter of the drive on, so 59 are left for the folder that an archive is unpacked in. In bytes a
path has at most 600, which is less than the 1,023 of macOS and the 4,095 of Linux. A lower number would leave nothing of a title
a few folders down.

A name gets the room that the folders above it have left, so a long title far down is cut shorter than one at the top, to no less
than 24 units. A page for which even that is not left goes to the folder `Further down/` at the top, and the pages below it follow
it there. Nothing is left out for its depth. Where a page belongs is in its file for Zettel: `parent_id` is the page above it in
the tree, and `title` is the whole title.

### Files of a page

The pictures and files of a page are in the folder `_files` of the folder that has the page's name: `Trip/_files/map.png` for
`Trip.md`. No page and no space is called `_files` anywhere in the archive, in any case: one with that title is `_files 2`. So
every folder `_files` has files and nothing else, and a file is never where a link leads to a page.

**A file that a browser would run when somebody opens it from a disk has `.txt` after its name**: `chart.svg.txt`. Those are the
files whose names end in what the common browsers take for HTML, for XML, in which a script runs too, or for a page that was kept
with its parts: `.htm`, `.html`, `.shtm`, `.shtml`, `.ehtml`, `.xht`, `.xhtm`, `.xhtml`, `.svg`, `.svgz`, `.xml`, `.xsl`, `.xslt`,
`.xbl`, `.xsd`, `.rng`, `.rss`, `.atom`, `.rdf`, `.rdfs`, `.owl`, `.mml`, `.mht`, `.mhtml`, `.eml` or `.hta`. The line is that a
browser opens the file as a page when it is clicked from an exported page; every other file is as it was uploaded, with its name
and its bytes, so open one only if you trust whoever put it there. The bytes of a file with `.txt` are unchanged as well, so take
the last `.txt` away to have the file as it was. Its true name is `name` in `files` of the page's file for Zettel. A page of the
export links to such a file as something to download, and never shows it as a picture.

### Markdown

A file begins with what other programs call front matter: YAML between two lines of `---`, with `title`, `icon`, `aliases` (the
other names of the page), `tags` (their names), `created` and `updated`. Every value is written as JSON, which YAML reads as the
same value, so a title is never taken for a number or a date. Each of `<`, `>`, `&`, `[` and `]` in a value is written as JSON
writes any character by its number, `\u003c` for `<`, so a program that shows these lines as text finds no HTML and no link in a
title or the name of a tag. A character that YAML does not allow as it is, such as U+FFFE, or takes for the end of a line, is
written by its number too, so a reader of YAML refuses no title that Zettel takes. The text follows as
`GET …/pages/{page_id}/markdown` gives it. It is CommonMark with the tables, task lists, strikethrough and alerts of GitHub. A `<` of the
text, and a `&` that could begin the name of a character, are written as `&lt;` and `&amp;`, which older kinds of Markdown read as
text too; any other character that means something in Markdown has a backslash before it. The addresses are these:

| A link to                                                | is written as                                                                  |
| -------------------------------------------------------- | ------------------------------------------------------------------------------ |
| a page in the archive                                    | the relative path from this file, percent-encoded: `[Plan](../Work/Plan.md)`   |
| a picture or a file of the page                          | its relative path: `![map](Trip/_files/map.png)`                               |
| a page that is not in the archive, or a file that is not | `zettel:page/<id>` or `zettel:file/<id>`, with the title that the reader knows |
| a person                                                 | `[@Ana](zettel:user/<id>)`                                                     |
| the web                                                  | as it is                                                                       |

So the links work in the unpacked folder, and in other programs that read Markdown.

A block that shows HTML is a fence of code with `html preview` behind it, longer than any run of backticks in its source: every program
reads it as code in the language `html`, and Zettel knows the block again by the second word. A formula on its own is a fence with `math` behind it, one in a line is code between two `$`, and the list of the headings is `[TOC]`. A diagram is a fence with `mermaid` behind
it.

A link that a page shows as a preview or as an embed is a paragraph with that link alone, with the words that the link has on the page,
and its title is `preview` or `embed`: `[Our plan for June](https://example.org/trip "preview")`. Every program reads a link, and Zettel
knows the block again by the title. What was fetched of the other site is not in the archive, and neither is its picture.

The rows of a database in the text of a page are a link to the page of the database, alone in its paragraph, and its title is `database`, or that and the
id of the view that is shown: `[Tasks](Tasks.md "database 0190b2f0-7c3a-7e4b-9a51-0242ac120004")`. The rows are files of their own, if they are in the archive.

Markdown has no word for how code and pictures look: whether the long lines of a block of code are broken, how wide a picture is and
where on its line it is. The file of the page for Zettel has all of that (`long_lines`, `width` and `align`). It has the properties of
the page as well, and what a database is made of.

### HTML

Each page is a document of its own with its styles in it, and `index.html` at the top has the tree. No file loads anything from
the network or runs a script: every text and every attribute is escaped, and each document carries a policy that forbids scripts,
frames and forms as well. A block that shows HTML is its source in `<pre><code>`, escaped like every text, and never markup of the
file. A diagram is its source as code too: no drawing is made on the server
([why](#why-a-diagram-is-not-drawn)). Code has its long lines broken, and a
picture is in the middle or on the right, where the page has it so. A preview of a link and an embed are that link with its words, without a
picture or a frame. A link to a page that is not in
the archive is text. A link to a file downloads it, and a picture whose file a browser would run is such a link and no picture.

#### Why a diagram is not drawn

In the app the browser of the reader draws a diagram, with a library (Mermaid) that needs a browser. An export is made by the server, which has none.
What was looked at, and why it is not done:

- **A browser beside the server**, or the library in an engine for scripts: the server would run the largest piece of foreign code that it has, on text
  that anybody with a page can write. It would be another program to install and to keep up to date for a picture.
- **The library in the archive**, so that the file draws by itself: that is a script in every such page, and some megabytes. The
  policy of the files forbids scripts, and should.
- **A rewrite of the library in Rust.** There are some by now (`merman`, `mermaid-rs-renderer`). They do not draw every diagram as the app does, so an
  export would show something else than the page. And a source can be written so that drawing it takes minutes: in the app that runs in a worker, which is
  ended after a few seconds, while a thread of the server cannot be ended. It would need a process of its own with a limit, and what
  it draws would have to be cleaned as a stranger's file.

The source is whole, so a program that knows Mermaid draws it from the archive. "Copy as SVG" in the menu of a diagram gives its picture.

### What is missing

`Left out.txt`, and `left_out` in the manifest, name what was in the reader's tree when the export began and is not in the archive:

| `why`       | What happened                                                                                                |
| ----------- | ------------------------------------------------------------------------------------------------------------ |
| `gone`      | The page was deleted, moved to the trash or closed to the reader while the export ran.                       |
| `damaged`   | The content of the page could not be read. Its file says so, and its file for Zettel has what else is known. |
| `too_large` | The page is too large for Markdown. Its blocks are in its file for Zettel.                                   |
| `file_lost` | The bytes of a file of the page were not there any more when its turn came.                                  |

Neither names a page that the reader could not open when the export began. A link to a file of another page is no loss: it is
written as `zettel:file/<id>`. Both are for a reader who is still let in. For one who is not, the connection ends, and nothing
names what was still to come.

## The files for Zettel

They are JSON, in the format `zettel-export`, version `1`. Ids, times and texts are written as the API writes them. A reader that
finds another `format`, or a `version` that it does not know, reads nothing. A change that an older reader would get wrong is a new
version.

### `zettel/export.json`

| Field                | What it is                                                                                                                                                     |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `format`             | `"zettel-export"`                                                                                                                                              |
| `version`            | `1`                                                                                                                                                            |
| `doc_schema_version` | The version of the blocks in the files of the pages.                                                                                                           |
| `app_version`        | The version of the server that wrote the archive.                                                                                                              |
| `exported_at`        | When the export began.                                                                                                                                         |
| `content`            | `"markdown"` or `"html"`: what the pages are written as.                                                                                                       |
| `exported`           | `{"what":"workspace"}`, `{"what":"space","space_id":…}` or `{"what":"page","page_id":…}`.                                                                      |
| `workspace`          | Its `id` and `name`.                                                                                                                                           |
| `spaces`             | The spaces that the reader can open: `id`, `kind`, `name`, `icon`, `position`, and `folder`, its folder at the top of the archive, or `null`.                  |
| `tags`               | The tags that the pages in the archive have, or that a filter of a database names, each as `GET …/tags` gives it, also one that was made while the export ran. |
| `people`             | Who made the pages, edited them last, is named on them or in their comments, as far as the reader can know: `user_id` and `display_name`.                      |
| `counts`             | `pages`, `files` and `file_bytes` that are in the archive.                                                                                                     |
| `left_out`           | What is missing: `why`, `page_id`, `title`, `path`, and `file` with its `id` and `name`, or `null`.                                                            |

### `zettel/pages/<page id>.json`

| Field                      | What it is                                                                                                                      |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `id`                       | The id of the page.                                                                                                             |
| `path`                     | Where its Markdown or HTML is in the archive.                                                                                   |
| `space_id`                 | Its space, or `null` if the reader cannot open that.                                                                            |
| `parent_id`                | The page above it. `null` at the top of a space, and when the reader may not see the page above.                                |
| `placement`, `position`    | `{"at":"root"}`, `child` with `parent_id`, or `detached`, and its place among its siblings.                                     |
| `title`, `other_names`     | As they are, not as the names of files.                                                                                         |
| `icon`                     | Its icon, or `null`.                                                                                                            |
| `tags`                     | The ids of its tags. The manifest has their names and colours.                                                                  |
| `created_at`, `updated_at` | Times.                                                                                                                          |
| `created_by`               | The id of the account that made it, also after that was deleted, or `null` if nobody knows.                                     |
| `edited_by`                | Who edited it last, and through what, as the tree of the API says it to this reader, or `null`.                                 |
| `files`                    | Its files whose bytes are in the archive: what `GET …/files` says of each (`id`, `name`, `kind`, `size_bytes`), and its `path`. |
| `properties`               | What it has of its properties: what `GET …/pages/{page_id}/properties` says, each with its kind, its options and its `value`.   |
| `database`                 | `null`, or for a database its `columns` and its `views`, as `GET …/databases/{page_id}` says them.                              |
| `content`                  | `{"state":"whole","blocks":[…]}` or `{"state":"damaged"}`.                                                                      |
| `threads`                  | The threads of comments on the page, open and resolved ones together, oldest first. The last field.                             |

Every page file has `threads`, also that of a page without any: `[]`. A file without the field says nothing about the comments of its page: the server that wrote it exported none. The releases `0.1.0` and `0.1.1` had comments and wrote no `threads`, and `app_version` in the manifest says which server wrote an archive. Such a file is read as a page with no threads, because none are in it.

The rows of a database are the pages whose `parent_id` it is, and each has every column of it among its `properties`, with `null` where
it has no value. A property, an option and a page in them are named by their ids, which are the same in all files of the archive. A
page that a relation names and the reader cannot open is not there: `has_hidden` says that there was one. A file without `properties`
is of a server up to `0.3.1`, which had none.

`name` of a file is the name that it has in Zettel, also where its `path` has another one or ends in `.txt`. `blocks` are the blocks as `GET …/pages/{page_id}/body` gives them, with everything that Markdown loses: the id of each block,
colours, the widths of columns, merged cells, the places of comments, the state of a task. A link in them names a page or a file by
its id, also one that is not in the archive. Whoever reads an export back makes the pages from these blocks, and never from the
Markdown.

Each of `threads` is a thread as `GET …/pages/{page_id}/threads/{thread_id}` gives it to the reader of the export, with all of its
comments:

| Field      | What it is                                                                                                                         |
| ---------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `id`       | The id of the thread. A thread about some words has the same id in the mark `comment` on those words in `blocks`.                  |
| `anchor`   | `{"kind":"page"}` for the whole page, or `text` or `detached` with `quote`: the words that it is or was about, or `null`.          |
| `status`   | `{"state":"open"}`, or `resolved` with `at` and `by`: who resolved it, or `null` for somebody who has left.                        |
| `comments` | All of them, oldest first: `id`, `by`, `said`, `created_at` and `edited_at`, which is `null` for a comment that was never changed. |

`by` is `{"kind":"person","person":…,"through":…}` with the program that wrote the comment for them, if one did, or `{"kind":"gone"}`
for somebody who has left the workspace. `said` is `{"kind":"text","text":[…],"markdown":"…"}`: `text` is a line as a paragraph
has one, and `markdown` is the same as Markdown, with the names of pages and people as the reader of the export sees them. Or it
is `{"kind":"unreadable"}` for a comment whose stored words are damaged. A comment that was deleted is not there. A mention or a
link in a comment names a person or a page by its id; the manifest has the names of the people.

Read a comment from its `text`, which has all of it in every archive. The releases up to `0.2.2` wrote no `markdown`, and an
archive of theirs is read without it.

Open and resolved threads are together in `threads`, oldest first. Each thread is as it was when it was written into the archive,
not as it was when the export began: one that was deleted while the export ran is not there, and one that was answered or resolved
meanwhile has its answer and its state. A page can have thousands of threads, so its file is written thread by thread, and a
reader that keeps little memory reads `threads` in the same way. Notifications are not exported.
