# Export

Everything that you can open leaves Zettel as files in one ZIP: the whole workspace, one space, or a page with the pages below it.
The pages are Markdown, or HTML that every browser opens, in folders like the tree, with their pictures and files beside them. A
folder `zettel/` has what neither of them can say, so that Zettel can read an export back without loss. It does not do that yet:
this page describes the format, so that it can, and so that other programs can read it.

## Getting one

- **In the browser:** **Export** in the menu of a page, in the menu of a space in the list of spaces, and in the settings of the
  workspace under **General**.
- **With `ztl`:** `ztl export family.zip`, with `--space <SPACE>` or `--page <PAGE>` for a part and `--format html` for HTML. The
  file has its name only when all of it has arrived. [ztl.md](ztl.md) has more.
- **By the API:** `GET /api/workspaces/{workspace_id}/export`, `…/spaces/{space_id}/export` and `…/pages/{page_id}/export`, each
  with `?format=markdown` or `?format=html`. A token needs the scope `read`.

**An export has the pages that its reader can open, and says nothing of any other.** An admin who exports a workspace does not get the
private pages of other people. A guest gets the pages that were shared with them. A token for one space gets that space. A page whose
access was taken away while the export ran is not in it, and somebody who has left the workspace meanwhile gets no more of it: the
connection ends. Pages in the trash and older versions of a page are not exported. Somebody who reads a page by a public link cannot
export it.

The archive is written while it is sent, page by page, so a workspace of any size needs little memory. The answer has no length,
and **it is whole only if its last entry is `zettel/export.json`**. A download that broke off has no directory, and no program opens
it. One export runs at a time for an account, and four on a server; whoever comes after that waits ten seconds and is then told to
come back. [limits.md](limits.md#exports) says how many pages a server can export at once.

## What is in it

```text
Family.zip
├── General/                      a space: only an export of a workspace has this level
│   ├── Trip.md                   a page (Trip.html as HTML)
│   └── Trip/                     what belongs to it: the pages below it, and its pictures and files
│       ├── Packing list.md
│       └── map.png
├── Shared with me/               pages whose space the reader cannot open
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
- It has at most 80 characters and 200 bytes. A file keeps its ending.
- A name that shows nothing is `Untitled`. A name that Windows keeps for a device (`CON`, `NUL`, `COM1`, …) gets a `_`.
- Two names in one folder never differ only in case. The second `Plan` is `Plan 2`, the third `Plan 3`. Pages come first, in their
  order, then files.

Names in the archive are UTF-8 with `/` between folders. None is absolute and none has `..`. The true title of a page is in its
Markdown, in its HTML and in its file for Zettel.

### Markdown

A file begins with what other programs call front matter: YAML between two lines of `---`, with `title`, `icon`, `aliases` (the
other names of the page), `tags` (their names), `created` and `updated`. Every value is written as JSON, which YAML reads as the
same value, so a title is never taken for a number or a date. The text follows as `GET …/pages/{page_id}/markdown` gives it, with
these addresses:

| A link to                                                | is written as                                                                  |
| -------------------------------------------------------- | ------------------------------------------------------------------------------ |
| a page in the archive                                    | the relative path from this file, percent-encoded: `[Plan](../Work/Plan.md)`   |
| a picture or a file of the page                          | its relative path: `![map](Trip/map.png)`                                      |
| a page that is not in the archive, or a file that is not | `zettel:page/<id>` or `zettel:file/<id>`, with the title that the reader knows |
| a person                                                 | `[@Ana](zettel:user/<id>)`                                                     |
| the web                                                  | as it is                                                                       |

So the links work in the unpacked folder, and in other programs that read Markdown.

### HTML

Each page is a document of its own with its styles in it, and `index.html` at the top has the tree. No file loads anything from
the network or runs a script: every text and every attribute is escaped, and each document carries a policy that forbids scripts,
frames and forms as well. A block that holds HTML or code of somebody's own is shown as its source. A link to a page that is not in
the archive is text.

### What is missing

`Left out.txt`, and `left_out` in the manifest, name what was in the reader's tree when the export began and is not in the archive:

| `why`       | What happened                                                                                                |
| ----------- | ------------------------------------------------------------------------------------------------------------ |
| `gone`      | The page was deleted, moved to the trash or closed to the reader while the export ran.                       |
| `damaged`   | The content of the page could not be read. Its file says so, and its file for Zettel has what else is known. |
| `too_large` | The page is too large for Markdown. Its blocks are in its file for Zettel.                                   |
| `file_lost` | The page shows or links to a file that is not among its files, or whose bytes were not there any more.       |

Neither names a page that the reader could not open when the export began.

## The files for Zettel

They are JSON, in the format `zettel-export`, version `1`. Ids, times and texts are written as the API writes them. A reader that
finds another `format`, or a `version` that it does not know, reads nothing. A change that an older reader would get wrong is a new
version.

### `zettel/export.json`

| Field                | What it is                                                                                                                                    |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `format`             | `"zettel-export"`                                                                                                                             |
| `version`            | `1`                                                                                                                                           |
| `doc_schema_version` | The version of the blocks in the files of the pages.                                                                                          |
| `app_version`        | The version of the server that wrote the archive.                                                                                             |
| `exported_at`        | When the export began.                                                                                                                        |
| `content`            | `"markdown"` or `"html"`: what the pages are written as.                                                                                      |
| `exported`           | `{"what":"workspace"}`, `{"what":"space","space_id":…}` or `{"what":"page","page_id":…}`.                                                     |
| `workspace`          | Its `id` and `name`.                                                                                                                          |
| `spaces`             | The spaces that the reader can open: `id`, `kind`, `name`, `icon`, `position`, and `folder`, its folder at the top of the archive, or `null`. |
| `tags`               | The tags that the pages in the archive have, each as `GET …/tags` gives it.                                                                   |
| `people`             | Who made the pages, edited them last or is named on them, as far as the reader can know: `user_id` and `display_name`.                        |
| `counts`             | `pages`, `files` and `file_bytes` that are in the archive.                                                                                    |
| `left_out`           | What is missing: `why`, `page_id`, `title`, `path`, and `file` with its `id` and `name`, or `null`.                                           |

### `zettel/pages/<page id>.json`

| Field                      | What it is                                                                                                                      |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `id`                       | The id of the page.                                                                                                             |
| `path`                     | Where its Markdown or HTML is in the archive.                                                                                   |
| `space_id`                 | Its space, or `null` if the reader cannot open that.                                                                            |
| `parent_id`                | The page above it. `null` at the top of a space, and when the reader may not see the page above.                                |
| `placement`, `position`    | Where it is among its siblings, as the tree of the API says it.                                                                 |
| `title`, `other_names`     | As they are, not as the names of files.                                                                                         |
| `icon`                     | Its icon, or `null`.                                                                                                            |
| `tags`                     | The ids of its tags. The manifest has their names and colours.                                                                  |
| `created_at`, `updated_at` | Times.                                                                                                                          |
| `created_by`               | The id of the account that made it, or `null` once that is deleted.                                                             |
| `edited_by`                | Who edited it last, and through what, as the tree of the API says it to this reader, or `null`.                                 |
| `files`                    | Its files whose bytes are in the archive: what `GET …/files` says of each (`id`, `name`, `kind`, `size_bytes`), and its `path`. |
| `content`                  | `{"state":"whole","blocks":[…]}` or `{"state":"damaged"}`.                                                                      |

`blocks` are the blocks as `GET …/pages/{page_id}/body` gives them, with everything that Markdown loses: the id of each block,
colours, the widths of columns, merged cells, the places of comments, the state of a task. A link in them names a page or a file by
its id, also one that is not in the archive. Whoever reads an export back makes the pages from these blocks, and never from the
Markdown.
