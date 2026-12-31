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

## What comes from Zettel

| Comes along                                                                                    | How                                                                                                                          |
| ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| the tree and its order, titles, icons and other names                                          | as they were                                                                                                                 |
| when a page was made and edited last                                                           | as it was. A time before 1970 is the beginning of 1970, and one that is still to come is the moment of the import            |
| every kind of block with all that it says, such as colors, widths, merged cells and long lines | as it was. A block that the other server did not know itself is a paragraph with its text                                    |
| pictures and files                                                                             | with their names and bytes. For a file that no text shows, you choose whether it goes to the end of its page or stays out    |
| tags                                                                                           | those that you leave ticked. A tag that the workspace has already is used as it is, and a new one gets the color that it had |
| links between pages                                                                            | to the new pages. A link to a page that is neither in the file nor here already becomes text                                 |
| comments, open and resolved, on the page or on some words, with their times                    | **in your name**. One by somebody else begins with the name of who wrote it. Nobody is told of them                          |
| spaces, in an export of a whole workspace                                                      | each as a page with its pages below it. A space of its own could be open to people whom you did not think of                 |

| Stays out                                     | Why                                                                                                                |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| who can open a page, groups, and public links | An import gives nobody access and publishes nothing. Whoever can open the place that you choose can open the pages |
| who made and changed a page                   | They are yours now. A file cannot say that somebody else did                                                       |
| mentions of people                            | They become the name as text, because the same person can have another account here, or none                       |
| older versions and the trash                  | An export does not have them                                                                                       |

The report names each of these that the file has, with how often, and every page that is not in the file or cannot be read. A page whose
content is damaged is made with its title, and has its file from the archive on it, so nothing goes without a word.

An export of a **newer Zettel** than yours is not read at all, because an older server could get it wrong. Update the server first.

[limits.md](limits.md#bringing-notes-in) says how large a file can be.
