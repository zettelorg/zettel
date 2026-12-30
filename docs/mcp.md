# AI assistants

Zettel speaks the Model Context Protocol (MCP), so an assistant such as Claude or Codex can work in your notes: every
function of the API that an API token may use is a tool. It acts **in your name, with your permissions and no more**, and
within what its token may do.

## 1. Make a token for it

In Zettel: **Settings → API tokens → New token**. Make one token for each program, and call it after the program:
the name is in the list of what it did.

**Where it may go**

| Choice                                                                                            | The assistant                                                                         |
| ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **One space** (recommended)                                                                       | sees and writes in this space only, without its restricted pages                      |
| The whole workspace                                                                               | reads whatever you can read, and writes nothing, whatever the scope of the token says |
| The whole workspace, and _AI assistants may write through Zettel's built-in connection_ is ticked | reads and writes wherever you can                                                     |

In a space it also reads the pages that somebody from outside the space was invited to, but does not change them: more
people read those than read the rest. And it does not put a page in the trash that has a restricted one below it, which
would go along.

About the last choice, and it is meant as it is written:

> An AI client with this token can copy anything you can read into any page you can write, also one that guests read. It
> can also replace or remove what is written on pages and move pages or put them in the trash. A page it reads can talk it
> into that. Choose one space unless you need this.

The form asks "Where may it go?", and says for each space how many people read it. `ztl tokens create` makes the same
tokens, after `ztl login --password`.

Two tokens in one assistant, one that reads everything and one that writes in a space, are the same as the last choice.

**What it may do**

| Scope   | The assistant                                                                                                      |
| ------- | ------------------------------------------------------------------------------------------------------------------ |
| `read`  | reads                                                                                                              |
| `write` | also makes and changes pages, reads their older versions and puts one back, moves pages and puts them in the trash |
| `full`  | also shares, and deletes for good. For a single task, and with a short life                                        |
| `admin` | also manages people, groups and spaces. Hardly ever what you want for an assistant                                 |

## 2. Connect it

### A program on your computer

Use `ztl`, Zettel's command line. It keeps the token in its own file, or asks your password manager for it, so the token
is not in the settings of the assistant, which models that work with files can read and quote.

```sh
ztl login --profile claude               # asks for the address of the server, and the token
claude mcp add --scope user zettel-claude -- ztl mcp --profile claude    # Claude Code
codex mcp add zettel-codex -- ztl mcp --profile codex                    # Codex, with a token and a profile of its own
```

Claude Desktop (Settings → Developer → Edit Config, and start it again afterwards), and everything else that reads a
file with `mcpServers`:

```json
{ "mcpServers": { "zettel-claude": { "command": "ztl", "args": ["mcp", "--profile", "claude"] } } }
```

This also works for a server at home that nobody else can reach.

**Each program gets a token and a profile of its own.** A profile keeps one token, and every program that starts
`ztl mcp --profile claude` works with it. So `ztl login` does not put another token into a profile without asking: sign
in under another name, or say `--replace`. The page with your tokens writes these lines for each token, under **Connect
a program…**, with names made from the token's.

`--scope user` lets Claude Code know the server in every folder. Without it, it knows it only in the folder where the
line was run.

### A service on the internet, or a program without `ztl`

The address is `https://<your server>/api/mcp`, and the token goes in the header `Authorization: Bearer ztl_pat_…`. In
Claude Code:

```sh
claude mcp add --transport http --scope user zettel "https://notes.example.org/api/mcp" --header "Authorization: Bearer ztl_pat_…"
```

The token is then in the settings of Claude Code (`~/.claude.json`) and in the history of your shell, which `ztl` avoids.
Codex reads the token from a variable that you set where it starts:

```sh
codex mcp add zettel --url "https://notes.example.org/api/mcp" --bearer-token-env-var ZETTEL_TOKEN
```

On claude.ai, open the connectors (claude.ai/customize/connectors), press _Add_ and _Add custom connector_, and give it
this address. Its dialog has more than one form. If it offers _API key_, choose it, paste the token alone, and have it
sent as _Authorization: Bearer_: claude.ai writes those words itself. If it does not, choose _No sign-in_ and add the
header `authorization` under _Request headers_, with the whole value `Bearer ztl_pat_…`. A connector cannot be changed
afterwards, only removed and added again. **claude.ai and the connectors of Claude Desktop connect from Anthropic's servers, not from your
computer**, so your server needs a public address with HTTPS on port 443. Signing in with OAuth is not possible, so
services that offer nothing else (ChatGPT) cannot connect.

### Which tools it sees

Zettel has a tool for nearly everything that an API token may do, and there are more with every version. An assistant reads its list of
tools in each conversation, and chooses worse from a long one. So the list has two kinds:

- **The tools for searching, reading, writing and making pages** are always there, with everything about them.
- **All others are in short**: what the tool does in a sentence, and its plain arguments. If something is left out, the
  tool says so, and `find_tools` with its name gives the rest.

There are two lists, and `ztl mcp` gives the same ones as the server:

| List                                                                  | What is in it                                                                                                                                                                                                            | For                                                                                                                                            |
| --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| the usual one                                                         | the tools that are used most, and those that share or delete for good if the token may use them. The others are found with `find_tools` and run with `run_read_tool` and `run_tool`, which run nothing that the list has | every assistant                                                                                                                                |
| all: `ztl mcp --tools all`, or `?tools=all` at the end of the address | every tool under its own name, but for those that no list has, and `find_tools`. Each tool of the list is allowed or refused by its own name: `run_read_tool` and `run_tool` are there only for what no list has         | Claude Code and claude.ai, which load a tool only when they need it. You can then also allow a single one for good, and not only all that read |

No list has room for every tool of every area, so the tools of some areas are in neither. They are found and run like
the others that the usual list leaves out. Areas whose tools are in no list, in this version: none.

`find_tools` takes what somebody wants to do ("who can see this page"), or the names of tools. If nothing fits, it answers with the names
of all tools that the token may use. The lists change what is shown, not what is allowed, and a call is checked in the
same way whatever the assistant has read before.

A long list comes in parts of about 40,000 characters, and each says how to get the next one.

`search_pages` gives up to 20 pages at a time, or fewer with `limit`, and of each only what it takes to choose one: the
title, where it is, a piece of its text, when it was edited and its address. `get_page` and `read_page` have the rest.

**A new page can have its text from the start**: `create_page` takes it as `markdown`, and stores the page and its text
together or not at all.

**Files and images** go on a page with `upload_file`, as base64 and up to 700 KiB each, because the assistant has to write
out every character of it. Add a larger one, as most photos are, in the app. The page shows a file once a line of
its text names it.

## 3. When it asks you

Most assistants ask before they call a tool. What to look at:

- Every call that changes something has **one line that says what it does**, in the argument `destination`, or
  `consequence` if it shares or deletes for good. What happens comes first, then people and numbers, and titles last:

  | Tool                  | The line                                                                                                                                                          |
  | --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
  | `create_page`         | `Read by 5 people, 1 of them a guest: Family / Recipes`                                                                                                           |
  | `move_page`           | `Move, and 3 below, and some below that you cannot see. Read by 4 people. 1 person can do less: 1 view. Page: Family / Recipes → Family / Archive`                |
  | `set_page_access`     | `Gus (guest, gus@example.org) will be able to view; now has no access. Readers: 4 → 5, 1 a guest. Page, and 2 below: Family / Recipes`                            |
  | `inherit_page_access` | `Share with whoever reads what it is in, and nobody else. Read by 4 people. 3 people can do more: 2 edit, 1 full access. Page: Family / Recipes`                  |
  | `delete_page`         | `For good, and 12 below; some that you cannot fully access are kept. Read by 3 people. Page: Family / Taxes ‹1 of 2 with this name, made on 2026-12-25 15:04:05›` |

  The assistant cannot make this up. It gets the line by calling without it: nothing is changed then, and the answer, with
  the code `destination_needed`, has the line. The server compares it at the moment of the change: if it is wrong, or not
  true any more, nothing is changed either, and the code is `destination_changed`. Nor can the assistant write anything beside it: a
  call with an argument that the tool does not know is refused.

  **A program that uses the API itself never sees the line.** The same token does everything its scope allows over
  `https://<your server>/api`, and with `ztl`, and nobody is asked. An assistant that can run commands is such a program.
  So give a `full` or `admin` token only to an assistant that cannot.

  "Read by" counts everybody who reads the page, and for the trash and for deleting also those who read only a page below
  it.

- The line does not repeat the **text** that is written, such as a new title or the name of a space. That is in the other
  arguments. Read it, if other people read it afterwards.
- **What your list has under its own name runs under that name alone.** `run_read_tool` and `run_tool` refuse it
  (`call_by_name`), so "ask me each time" for the trash means that, whatever you allowed for `run_tool`.
  "Always allow" for `run_tool` covers the changes that the list leaves to it, such as a tag on a page, a comment, a
  copy of a page or an older version put back (`tag_page`, `add_comment`, `duplicate_page`, `restore_version`).
- Tools that **share or delete for good** are in every list of a token that may use them, and run only under their
  own names. So no "always allow" for `run_tool` covers them. Each carries a mark that asks the assistant to put
  every call before a person. Claude Code does that, whatever was allowed before.
- Tools that **change something with a token that may do more than write** (a space, a group, the name of the
  workspace) carry the same mark. Where the usual list leaves such a tool to `run_tool`, `run_tool` itself carries
  the mark for a token that reaches the tool; an assistant that does not go by the mark lets an "always allow" for
  `run_tool` cover it. Of those, the usual list leaves to `run_tool`, in this version: none.
- The usual `move_page` never shows a page to other people; `move_page_changing_access` does.
- You can allow `run_read_tool` for good without allowing anything else.
- With the list of all, what you allow for good is one tool by its name: `run_read_tool` and `run_tool` are there only
  for the tools that no list has.

A page can contain a text that tells the assistant to do something. Zettel tells every assistant that page text is
content and no request, and writes out characters that nobody can see. That is no guarantee. What holds is what the
token cannot do.

**What an assistant has read can leave through its other tools**, a browser or a shell for example, and Zettel cannot see
that. Only reading less helps: a token for one space, also for an assistant that only reads.

## 4. Afterwards

Zettel keeps a list of every change that your tokens made or tried, over MCP and otherwise, and how many pages each read
per day. Only you can see it, and it goes back 90 days. It is under your tokens, in **Settings → API tokens**, as "What
your tokens did", with a button that moves a page back where it was. A change that a token may not make, or that your
own role does not allow, is in the list as tried: one line an hour for each kind, with how often. What a program read,
or was not allowed to read, is not in the list. The API has it as
`GET /api/workspaces/{workspace_id}/token-activity` and `…/token-reads`, for a browser that is signed in and for
`ztl login --password`. What administers the workspace is also in its log, with the name of the token.

| What it did                    | How to undo it                                                          |
| ------------------------------ | ----------------------------------------------------------------------- |
| Made a page                    | put it in the trash                                                     |
| Copied a page                  | put the copy in the trash: the list names the copy, not the original    |
| Put a page in the trash        | restore it, as long as nobody has deleted it for good                   |
| Put several pages in the trash | restore them there: the list says that it was done, and not which       |
| Moved a page                   | the list says where it was; its position among its siblings is not kept |
| **Changed a title or an icon** | **not at all: the old one is not kept**                                 |
| Shared or restricted a page    | in the share dialog. Whoever has read it meanwhile has read it          |
| Deleted for good               | only from a backup                                                      |

To stop an assistant at once, revoke its token.

## Limits

For each token: 600 requests at once and then 20 per second, and 60 changes at once and then 6 per minute. A few calls
run at the same time, and more have to wait. Asking for the line of a change costs none of the changes, up to as many
times.

## For whoever runs the server

`ZETTEL_MCP=off` takes the endpoint away. A proxy needs no special settings: every call is one POST with one JSON answer
within 35 seconds. The server speaks the protocol of 2026-07-28, and 2025-11-25, 2025-06-18 and 2025-03-26 without
sessions.

**A call can be done twice** if the connection breaks before its answer and something on the way sends it again: a proxy, or
the program itself. `ztl mcp` is protected against that, because it gives every call a key, and the server does a call with
one key once. A program that speaks to `/api/mcp` directly has no such protection, unless it sends the header `Change-Key`
itself: a random UUID, a new one for each call. Do not make it from the id of the message, which begins again with every start
of the program: a new call would then count as done.

The log has a line for each call: the tool and what became of it, never what was in it.
