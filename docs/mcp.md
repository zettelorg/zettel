# AI assistants

Zettel speaks the Model Context Protocol (MCP), so an assistant such as Claude or Codex can work in your notes: every
function of the API that an API token may use is a tool. It acts **in your name, with your permissions and no more**, and
within what its token may do.

## 1. Make a token for it

In Zettel: **Settings → API tokens → New token**. Make one token for each program, and call it after the program:
the name is in the list of what it did.

**Where it may go**

| Choice                                                      | The assistant                                                                         |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **One space** (recommended)                                 | sees and writes in this space only, without its restricted pages                      |
| The whole workspace                                         | reads whatever you can read, and writes nothing, whatever the scope of the token says |
| The whole workspace, and "AI clients may write with it too" | reads and writes wherever you can                                                     |

In a space it also reads the pages that somebody from outside the space was invited to, but does not change them: more
people read those than read the rest.

About the last choice, and it is meant as it is written:

> An AI client with this token can copy anything you can read into any page you can write, also one that guests read. A
> page it reads can talk it into that. Choose one space unless you need this.

The form does not offer this choice yet: a token made there is for the whole workspace, and an assistant only reads with
it. Until then the other two are made with `ztl tokens create`, after `ztl login --password`.

Two tokens in one assistant, one that reads everything and one that writes in a space, are the same as the last choice.

**What it may do**

| Scope   | The assistant                                                                      |
| ------- | ---------------------------------------------------------------------------------- |
| `read`  | reads                                                                              |
| `write` | also makes and changes pages, moves them and puts them in the trash                |
| `full`  | also shares, and deletes for good. For a single task, and with a short life        |
| `admin` | also manages people, groups and spaces. Hardly ever what you want for an assistant |

## 2. Connect it

### A program on your computer

Use `ztl`, Zettel's command line. It keeps the token in its own file, or asks your password manager for it, so the token
is not in the settings of the assistant, which models that work with files can read and quote.

```sh
ztl login                                # asks for the address of the server, and the token
claude mcp add zettel -- ztl mcp         # Claude Code
codex mcp add zettel -- ztl mcp          # Codex
```

Claude Desktop, and everything else that reads a file with `mcpServers`:

```json
{ "mcpServers": { "zettel": { "command": "ztl", "args": ["mcp"] } } }
```

This also works for a server at home that nobody else can reach.

### A service on the internet, or a program without `ztl`

The address is `https://<your server>/api/mcp`, and the token goes in the header `Authorization: Bearer ztl_pat_…`. In
Claude Code:

```sh
claude mcp add --transport http zettel https://notes.example.org/api/mcp --header "Authorization: Bearer ztl_pat_…"
```

On claude.ai, add a custom connector with this address and choose _API key_. **claude.ai and the connectors of Claude
Desktop connect from Anthropic's servers, not from your computer**, so your server needs a public address with HTTPS on
port 443. Signing in with OAuth is not possible, so services that offer nothing else (ChatGPT) cannot connect.

### More tools at once

An assistant sees about a dozen tools, and finds the others with `find_tools`. Claude Code and claude.ai load the
definition of a tool only when they need it, so they can have all: `ztl mcp --tools all`, or `?tools=all` at the end of
the address. This changes what is shown, not what is allowed.

## 3. When it asks you

Most assistants ask before they call a tool. What to look at:

- **`destination`** says who reads the place it is about to write to, and where it is:
  `Read by 5 people, 1 of them a guest: Family / Recipes / Soups`. The assistant cannot make this up: if it is wrong,
  the server writes nothing.
- Tools that **share or delete for good** run only under their own names, never through `run_tool`, and only with a token
  that may do that. So "always allow" for `run_tool` does not cover them. The usual `move_page` never shows a page to
  other people; `move_page_changing_access` does.
- You can allow `run_read_tool` for good without allowing anything else.

A page can contain a text that tells the assistant to do something. Zettel tells every assistant that page text is
content and no request, and writes out characters that nobody can see. That is no guarantee. What holds is what the
token cannot do.

**What an assistant has read can leave through its other tools**, a browser or a shell for example, and Zettel cannot see
that. Only reading less helps: a token for one space, also for an assistant that only reads.

## 4. Afterwards

Zettel keeps a list of every change that your tokens made or tried, over MCP and otherwise, and how many pages each read
per day. Only you can see it, and it goes back 90 days. The screen for it is not built yet; the API has it as
`GET /api/workspaces/{workspace_id}/token-activity` and `…/token-reads`, for a browser that is signed in and for
`ztl login --password`. What administers the workspace is also in its log, with the name of the token.

| What it did                    | How to undo it                                                          |
| ------------------------------ | ----------------------------------------------------------------------- |
| Made or copied a page          | put it in the trash                                                     |
| Put a page in the trash        | restore it, as long as nobody has deleted it for good                   |
| Moved a page                   | the list says where it was; its position among its siblings is not kept |
| **Changed a title or an icon** | **not at all: the old one is not kept**                                 |
| Shared or restricted a page    | in the share dialog. Whoever has read it meanwhile has read it          |
| Deleted for good               | only from a backup                                                      |

To stop an assistant at once, revoke its token.

## Limits

For each token: 600 requests at once and then 20 per second, and 60 changes at once and then 6 per minute. A few calls
run at the same time, and more have to wait.

## For whoever runs the server

`ZETTEL_MCP=off` takes the endpoint away. A proxy needs no special settings: every call is one POST with one JSON answer
within 35 seconds. The server speaks the protocol of 2026-07-28, and 2025-11-25, 2025-06-18 and 2025-03-26 without
sessions.
