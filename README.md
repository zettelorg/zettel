# <img src="web/public/icon.svg" alt="" width="40" height="40" align="top"> Zettel

A notes app that you host yourself, for a family, a group of friends or a small team. Pages in pages, live editing
together, and nothing to run but one container and Postgres.

![A page in Zettel: a tree of pages on the left, and a page with to-dos, a table and a quote](docs/images/page-light.png)

## What it does

**Write together.** Everybody sees what the others type, as they type it, with a name at each cursor.

![Two people type in the same page at the same time, and each sees the other's cursor and text](docs/images/together.gif)

**Write quickly.** `/` offers every kind of block: headings, lists, to-dos, toggles, callouts, tables, code,
diagrams, HTML, pictures and files. Markdown works too.

![A heading, a callout and a table are made with the keyboard alone](docs/images/writing.gif)

**Find it again.** `Ctrl K` looks in titles and in the text of pages, in spite of typos, and shows the words around each
hit. Below those it lists pages that say the same in other words: a small model on your own server reads them, and nothing leaves it. Whoever runs the server can [have a model of their own](docs/configuration.md#a-model-of-your-own) do that. You only ever find what you may open.

![A misspelled word finds a recipe by its text, and three words find a birthday](docs/images/finding.gif)

**Share exactly what you want.** A page is shared like the place it is in, or restricted to some people. A public link
lets anybody read one page without an account, with the pages below it if you want, until you end it. A page can have
several, one for each reader, and you can end one without ending the others. Several
workspaces on one server know nothing of each other.

**Keep topics apart.** A workspace is a group of people and their pages. In it are spaces, which are its sections, one for each
topic, and every member has a **Private** of their own, whose pages nobody else can open unless they are shared. For another topic with the same people make
a space. Another workspace is for other people.

![The dialog that shares a page, with who can open it and what they may do](docs/images/share.png)

**In the dark, too.**

![The same page with dark colors](docs/images/page-dark.png)

And also: sign-in with Authentik or another OIDC provider, groups and guests, a REST API with a
[command line](docs/ztl.md) for all of it, and an [MCP server](docs/mcp.md), so that AI assistants can work with your
notes, with your rights. An [assistant of its own](docs/assistant.md) answers questions from your pages, with a language model that you choose, and
can be turned off for good. On a phone or a computer the browser can [install it](docs/install.md#as-an-app-on-a-phone-or-a-computer),
with an icon and a window of its own. For Linux, macOS and Windows there is an [app](docs/desktop.md) as well, with a key that
opens quick capture from anywhere.

## How far it is

**It is young.** What is above works today, and so does [bringing your notes over](docs/import.md) from Trilium, another
Zettel, Notion, Obsidian or a folder of Markdown, with their tree, pictures, files, links and labels. Every page has a history: who wrote what, what changed, and the way back to an older version.
And everything that you can open comes out again, as Markdown or HTML in one ZIP, with its pictures and files.
You can [comment](docs/comments.md) on a page or on some words of it, mention people, and be told of answers. An [assistant](docs/assistant.md)
answers questions from the pages that you can open, once an admin has connected a language model. A page can be a
[database](docs/tables.md) too, shown as a table, a board or a calendar. Make a backup before each update, and keep a copy of what matters.

## Run it

You need a machine with Docker, or a Kubernetes cluster. Zettel needs Postgres 18, which comes along with Docker.

**On one machine with Docker.** In the folder of this repository:

```sh
test -e .env || printf 'POSTGRES_PASSWORD=%s\nZETTEL_PUBLIC_URL=%s\n' "$(openssl rand -hex 24)" http://localhost:8080 > .env
chmod 600 .env
docker compose up --detach --wait
docker compose logs zettel | grep "Set up Zettel" | tail -n 1
```

The last command prints a link. Open it on the same machine, and make the first account. If you sit at another machine, read "Who can reach it"
in [docs/install.md](docs/install.md) first.

**On Kubernetes:** [docs/kubernetes.md](docs/kubernetes.md), with the Helm chart and the image
`ghcr.io/zettelorg/zettel` that CI publishes.

## Settings

| Setting                  | What it is                                                                                                     |
| ------------------------ | -------------------------------------------------------------------------------------------------------------- |
| `ZETTEL_PUBLIC_URL`      | The address that people have in their browser, such as `https://notes.example.org`                             |
| `DATABASE_URL`           | Where Postgres is. With Docker you set `POSTGRES_PASSWORD` instead                                             |
| `ZETTEL_TRUSTED_PROXIES` | Only with a proxy in front, and with HTTPS there is one: its addresses, so that Zettel can tell visitors apart |

[docs/configuration.md](docs/configuration.md) has every setting, for Docker, Helm and Flux, and what the server says when one is wrong.

## Guides

- [docs/install.md](docs/install.md): run it with Docker, let others in, update it, and go back.
- [docs/kubernetes.md](docs/kubernetes.md): the same on Kubernetes, with Helm or Flux.
- [docs/configuration.md](docs/configuration.md): every setting, and the commands for whoever runs a server.
- [docs/authentik.md](docs/authentik.md): sign in with authentik, step by step, and how groups and people there stay in step with Zettel.
- [docs/backup.md](docs/backup.md): make a backup every night, test it, and put it back.
- [docs/limits.md](docs/limits.md): the largest file, the room for files, how many workspaces one person makes, what a large import needs, how much people with a public link can take, and how many pages one export has.
- [docs/export.md](docs/export.md): take your notes out as Markdown or HTML, and what is in the archive.
- [docs/import.md](docs/import.md): bring notes in from Notion, Obsidian, a folder of Markdown or Trilium, or pages from another workspace or server, and importing the same file again.
- [docs/blocks.md](docs/blocks.md): videos and sound, the list of headings, folding and formulas.
- [docs/html-blocks.md](docs/html-blocks.md): blocks that show HTML, in which nothing runs.
- [docs/tables.md](docs/tables.md): databases in the app: tables, boards, calendars and the properties of a page.
- [docs/databases.md](docs/databases.md): the same for programs and AI assistants.
- [docs/embeds.md](docs/embeds.md): previews of links and videos of other sites, and what they tell those sites.
- [docs/capture.md](docs/capture.md): quick capture, a small screen that saves a thought to your private space.
- [docs/desktop.md](docs/desktop.md): the app for Linux, macOS and Windows, with quick capture from anywhere, and what it stores.
- [docs/ztl.md](docs/ztl.md): `ztl`, the command line, for people and for scripts.
- [docs/assistant.md](docs/assistant.md): connect a language model, and what leaves your server then.
- [docs/mcp.md](docs/mcp.md): let an AI assistant work with your notes.

A server describes its API itself, at `/api/docs`: how to get a token and make the first call, every route, and examples that you can send
from there. The same as a file for programs is at `/api/openapi.json`.

## Work on the code

The server is Rust (axum, sqlx), and the browser part is React with TypeScript. You need [mise](https://mise.jdx.dev), which installs everything else in
the versions that belong together, and Docker for the database and the tests.

```sh
mise trust && mise install   # tools, git hooks, web dependencies
mise run dev:db              # a Postgres to throw away. Ctrl+C removes it
mise run dev:server          # the API, in a second terminal
mise run dev:ui              # the browser part, in a third one: open http://localhost:5173
mise run ci                  # everything that has to pass before a change goes in
```

- [CLAUDE.md](CLAUDE.md): where everything is, every task, and the rules for code. It is for people as much as for programs.
- [docs/testing.md](docs/testing.md): what is tested where, and what the tests need.
- [docs/ratchets.md](docs/ratchets.md): the limits for files and functions, which only ever get tighter.
- [docs/ci.md](docs/ci.md): what runs for each change, what is published, and how the desktop app is signed.

## License

[MIT](LICENSE).

The model behind search by meaning is [bekko-embedding-v1-a25m](https://huggingface.co/hotchpotch/bekko-embedding-v1-a25m) by Yuichi Tateno, under the MIT
License as well. It is in the container image, with its licence, and not in this repository: `mise run fetch:model` gets it.
