# AI assistants

An assistant such as Claude or Codex can work in your notes. Zettel speaks the Model Context Protocol (MCP) for that. The
assistant acts **in your name, with your permissions and no more**, and within what its token may do.

## 1. Make a token for it

In Zettel: **Settings → API tokens → New token**. Make one for each program, and call it after the program.

**Where it may go** is one space or the whole workspace. In a space it sees everything but the restricted pages, and changes no
page that somebody from outside the space was invited to. In the workspace it goes wherever you can.

**What it may do** is the scope of the token:

| Scope   | The assistant                                                                                                  |
| ------- | -------------------------------------------------------------------------------------------------------------- |
| `read`  | finds and reads pages and comments                                                                             |
| `write` | also makes, changes, moves and tags pages, comments on them, puts them in the trash, and restores old versions |
| `full`  | also shares pages, moves them to where other people can read them, and deletes for good                        |
| `admin` | also manages people, groups and spaces                                                                         |

`ztl tokens create` makes the same tokens, after `ztl login --password`.

**A page can hold text that tells the assistant to do something**: one by a guest, an imported one, a page from the web. Zettel tells
every assistant that what is written on pages is no request to it, and that is no guarantee. What holds is what the token cannot
do. So give it the least that is enough: one space, and `read` if it need not write.

**A token that an older version made** for the whole workspace may be marked _AI clients only read_ in the list. You were asked then
whether AI assistants may write with it, and did not agree, so they only read with it, whatever its scope. For the API and the
other commands of `ztl` its scope counts. For an assistant that is to write, make a new token.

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

This also works for a server at home that nobody else can reach. Each program gets a token and a profile of its own: the page
with your tokens writes these lines for each of them, under **Connect a program…**. `--scope user` lets Claude Code know the
server in every folder, and not only in the one where the line was run.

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

## 3. What you can ask for

- "What is on my shopping list?" "Which notes about taxes did I write last week?" "What is there under Work?"
- "What does the long page about the house say about 1955?" It reads the headings of a long page, and then the one that it needs.
- "Add milk to the shopping list." "The meeting is at 10, not at 9: change it." "Make a page with this picture and a plan."
- "Move these twenty notes to the archive and tag them 2026." "Put the empty pages in the trash."
- "Comment on the sentence about the budget." "Share the trip with Bob." (with the scope `full`)
- "Undo that."

Each change takes one call and is made at once. Zettel asks nobody about it: the scope of the token is your answer. If the
assistant asks you before it calls a tool, that is its own setting.

- **A change to many pages** is one call for up to 100 of them: all of them are changed, or none.
- **A file** comes from an address on the web, and Zettel fetches it, from where it also fetches
  [previews of links](configuration.md#zettel_link_previews). One that is only on your computer can have up to 700 KiB, since the
  assistant has to write out all of it. Add a larger one in the app.
- **When a page is shared or moves** to where other people can read it, the assistant is told who can read it now. Where a public
  link would show the page, only you can agree to that, in Zettel.

**What an assistant has read can leave**: through its other tools, a browser for example, and also through Zettel, since an
assistant that may write can have a file fetched from any address on the web, and an address can say something. Give it a token
for one space if it is to read less. An admin can turn fetching off for the whole server, with
[`ZETTEL_LINK_PREVIEWS`](configuration.md#zettel_link_previews).

### Its tools

An assistant sees the tools for every day under their names. It finds all others with `find_tools`, and runs them with
`run_read_tool`, which changes nothing, and `run_tool`. If your program asks you about each tool, you can allow
`run_read_tool` for good without allowing any change. `run_tool` runs only what has no line of its own in the list, so what you
have set for a tool there holds.

With `ztl mcp --tools all`, or `?tools=all` at the end of the address, nearly every tool has a line of its own, so that you can
allow each by itself. Claude Code and claude.ai can take so many. Some are only found there as well. Areas whose tools are in
no list, in this version: audit, databases, exports, invites, previews, properties, search, workspaces. Single tools that are in no
list: `get_page_blocks`, `write_page_blocks`.

## 4. Undo

Tell the assistant to undo it: the answer to each of its changes said what was there before. Or do it yourself. Under
**Settings → API tokens**, "What your tokens did" has every change that your tokens made or tried in the last 90 days, and how
many pages each read. A change that `run_tool` turned away, because the tool has a line of its own in the list, is there as refused, and so is one that
was tried with `run_read_tool`, which only reads.
Only you see it.

| What it did                   | How you undo it                                                         |
| ----------------------------- | ----------------------------------------------------------------------- |
| Made or copied a page         | put it in the trash                                                     |
| Put pages in the trash        | restore them there                                                      |
| Moved a page                  | move it back: the list has a button for it                              |
| Changed a title or an icon    | put it back: the list has a button for it                               |
| Moved or tagged several pages | ask the assistant: it was told how each was, and the list says how many |
| Wrote on a page               | restore the version before it, in the history of the page               |
| Changed values of pages       | ask the assistant: it was told what each value was                      |
| Changed a comment             | ask the assistant: it was told what the comment said                    |
| Shared a page                 | in the share dialog. Whoever has read it meanwhile has read it          |
| Deleted for good              | only from a backup                                                      |

**To stop an assistant at once, revoke its token** in the same place. Zettel has no limit of its own on how much AI clients change: only
the one for every token, of 600 requests at once and then 20 per second, and one request can change up to 100 pages. So an
assistant that goes wrong can have changed much before you see it. The list says what it was.

## 5. If something does not work

- **`401`, or "unauthenticated"**: the token is wrong, revoked or has ended. Make a new one, and sign in with `ztl login` again.
- **`forbidden`**: the scope of the token is too small, AI clients only read with it, or you may not do it yourself. The message
  says which.
- **A page is `not_found`** although it is there: the token is for another space, or the page is restricted.
- **It does not know a tool** that this page names: tell it to use `find_tools`. After an update of Zettel, start the program
  again.
- **It takes the tools of another program for its own notes**: say "in Zettel".
- **"Too many requests"**: a token has 600 requests at once and then 20 per second. The assistant waits and goes on.
- **claude.ai cannot connect**: your server needs a public address with HTTPS on port 443.

## For whoever runs the server

`ZETTEL_MCP=off` takes the endpoint away. [`ZETTEL_AI=off`](configuration.md#zettel_ai) does so as well, whatever `ZETTEL_MCP` says, with everything else that has to do with AI: the answer at `/api/mcp` names it then. A proxy needs no special settings: every call is one POST with one JSON answer within
35 seconds. The server speaks the protocol of 2026-07-28, and 2025-11-25, 2025-06-18 and 2025-03-26 without sessions.

**A change is made once**, also if the database goes away in the middle of it: the server tries again for as long as the call has
time. `outcome_unknown` is the answer if nobody can say by then whether it was made. If the connection of the client breaks,
`ztl mcp` sends the call again under the same name. Another program can do that with the header `Change-Key`: a random UUID, a
new one for each call and the same one when it sends that call again.

The log has a line for each call: the tool and what became of it, never what was in it.
