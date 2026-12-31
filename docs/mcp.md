# AI assistants

Zettel speaks the Model Context Protocol (MCP), so an assistant such as Claude or Codex can work in your notes: every
function of the API that an API token may use is a tool, or something that one of the tools does. It acts **in your name, with your permissions and no more**, and
within what its token may do.

## 1. Make a token for it

In Zettel: **Settings → API tokens → New token**. Make one token for each program, and call it after the program:
the name is in the list of what it did.

**Where it may go**

| Choice              | The assistant                                                                    |
| ------------------- | -------------------------------------------------------------------------------- |
| One space           | sees and writes in this space only, without its restricted pages                 |
| The whole workspace | reads whatever you can read, and writes wherever you can, if the scope allows it |

In a space it also reads the pages that somebody from outside the space was invited to, but does not change them: more
people read those than read the rest. And it does not put a page in the trash that has a restricted one below it, which
would go along.

The form asks "Where may it go?", and says for each space how many people read it. `ztl tokens create` makes the same
tokens, after `ztl login --password`.

**What it may do** is the scope of the token, over MCP as over the API and with `ztl`:

| Scope   | The assistant                                                                                                      |
| ------- | ------------------------------------------------------------------------------------------------------------------ |
| `read`  | reads                                                                                                              |
| `write` | also makes and changes pages, reads their older versions and puts one back, moves pages and puts them in the trash |
| `full`  | also shares, and deletes for good                                                                                  |
| `admin` | also manages people, groups and spaces                                                                             |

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

| List                                                                  | What is in it                                                                                                                                                                       | For                                                                                                                                            |
| --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| the usual one                                                         | the tools that are used most, and those that share or delete for good if the token may use them. The others are found with `find_tools` and run with `run_read_tool` and `run_tool` | every assistant                                                                                                                                |
| all: `ztl mcp --tools all`, or `?tools=all` at the end of the address | every tool under its own name, but for those that no list has, and `find_tools`. `run_read_tool` and `run_tool` are there only for what no list has                                 | Claude Code and claude.ai, which load a tool only when they need it. You can then also allow a single one for good, and not only all that read |

No list has room for every tool of every area, so the tools of some areas are in neither. They are found and run like
the others that the usual list leaves out. Areas whose tools are in no list, in this version: none.

`find_tools` takes what somebody wants to do ("who can see this page"), or the names of tools. If nothing fits, it answers with the names
of all tools that the token may use. The lists change what is shown, not what is allowed, and a call is checked in the
same way whatever the assistant has read before.

Every list is an object with `items` and `next`. A long one comes in parts of about 40,000 characters: if `next` is not `null`, the
next part is asked for with it as `after`, and with all other arguments as before. `limit` asks for fewer items at once.

`search_pages` gives up to 20 pages at a time, or fewer with `limit`, and of each only what it takes to choose one: the
title, where it is, a piece of its text, when it was edited and its address. `read_page` has the rest.

**`read_page` says what the next step needs**, beside the text: the title, the icon, the path from the space down, the
address, the tags, when the page was edited, and the first 50 pages below it with how many there are. A page of more than
about 40,000 characters comes in parts, which are cut between blocks: `parts` says how many there are, and `part` asks for
one. With `expected`, the `version` of the part before, the answer to the next one is `body_changed` if somebody has changed
the page meanwhile, because a paragraph could be missing between the two, or be there twice. With the version of a part, an
assistant can add to the page and change pieces of its text. To replace all of a page that it has read in parts, it leaves
`expected` out, and the text before is kept as a version. The API and `ztl` give the whole page unless they are asked for a
part. `state` says whether the page is in the trash. Whatever else answers with a page gives its path and its address too.

**Where a page is, is said as `move_pages` takes it**, in every answer: `parent_page_id` for a page that is in another one, and
`space_id` for one at the top of a space. `in_space_id` is the space that it is in, however deep, and `detached` says that it is
in a page which the token cannot open. A change answers with what there is now, so nothing has to be read again after it.

**A new page can have its text, its tags and its files from the start**: `create_page` takes them as `markdown`, `tags` and
`files`, and stores the page with all of it or not at all. A first heading that says the same as the title is left out, since the page shows its
title already.

**Several pages take one call**: `move_pages`, `trash_pages`, `restore_pages` and `tag_pages` take up to 100 ids, and do
it to all of these pages or to none. If some cannot be changed, because they are not there, are in the trash or are not
yours to change, the answer names all of these, each with its reason, and the rest can go without them. What
`move_pages` says in `was` is how to undo it: each entry is a call of the same tool. A page that is below another one in
the list goes along with that and stays in it. Tags go by their names: a name that differs from one that is there only
in case or accents is that one, and any other makes a new tag. A guest, and a token for one space, can use only the tags
that they see.

**`write_page` writes in three ways**: `append` adds text at the end of the page, or under a `heading` that it names;
`exchange` puts other text in the place of single pieces, each of them once or, with `all`, wherever it is; and `replace`
makes the text all there is. With `expected`, the version that `read_page` gave, nothing is written if the page has changed
since. Without it, it is written whatever is there, and the version in the answer does not do for a `replace` after that:
the assistant has not read what it would replace. What a `replace` or an `exchange` took away is kept as a version of the
page, which the answer names as `undo_version_id`.

**`change_page` changes the title, the icon and the other names together**, or only what it is told: all of it, or
nothing. An `icon` of `""` takes the icon away. With `expected_titles`, `expected_icon` or `expected_other_names` nothing
is changed if somebody has made something else of it meanwhile.

**A text brings its files along.** `create_page` and `write_page` take up to 10 of them as `files`, each with a `url` or with its
`content` and a `name`, as below. The text shows one as `![a map](file:0)` or `[the plan](file:1)`, by its place in the list, and
those that it does not name go to its end. The answer has the line of each as `files`.

- If a file cannot be had, nothing is written: the answer names it, for example as `files[2].url`, and says why. The same call
  without that file works at once.
- If a file is still being fetched, the answer is `still_fetching`. Nothing is written yet, and the assistant calls again with the
  same arguments to wait for it. Files that have come stay there for ten minutes after the last such call. If the server was
  stopped in the middle of the same request before, some files can be on the page already: the answer has their lines then.
- Nothing goes on a page before all files are there. If the text is refused after that, such as for a piece that is not there, the
  answer has the line for each file that is on the page, so that nobody has to send it again. A page that is not made leaves no
  file behind.
- Files that are sent as `content` count towards the size of the call, which is 1 MiB in all. Over the API it is 1 MiB for
  `create_page` too, and 8 MiB for `write_page`.

**A comment** takes one call, `add_comment`: about the whole page, about words of it that the assistant only quotes, or as an
answer in a thread. It is Markdown: paragraphs with bold, italic, code and links, and `[@Name](zettel:user/<id>)` for somebody
who is to be told. Only somebody who can open the page is told. Words that are on the page more than once are refused, and the
answer shows the places. Code takes no comment, so words in a block of code are not found. An assistant reads comments as
Markdown too. When it changes one, a link to a page or a person that the comment names already has to say the name of today,
or mark its words as the author's own with `<!-- -->` before the `]`. Other words are refused, because they can be an older name,
and the refusal says the name of today.

**A file by itself** goes on a page with one call of `upload_file`, and the page shows it at its end:

- `url` is the address of a file on the web. Zettel fetches it itself, of any kind and as large as an upload may be
  ([limits.md](limits.md)). It goes only where it goes for [previews of links](configuration.md#zettel_link_previews), so not into your
  network unless you have allowed that, and not at all if they are turned off. If nothing comes, the answer says why. A large file,
  or one of several at once, can take longer than a call: the answer is `still_fetching` then. Zettel goes on, and the assistant
  calls again with the same arguments to wait for it.
- `content` is the file itself as base64, up to 700 KiB, because the assistant has to write out every character of it. A
  larger one that is only on your machine you add in the app.

The answer has `markdown`, the line that shows the file. With `show: false` the page does not show it until that line is in its text.

## 3. When it changes something

Every change takes one call, and is made at once. The scope of the token says what an assistant may do, and Zettel asks
nobody about it. If your assistant asks before it calls a tool, that is its own setting:

- `run_read_tool` only reads, so you can allow it for good without allowing anything else.
- `run_tool` runs every tool that the token may use, also those that share or delete for good.
- `move_pages` and `restore_pages` also put a page where other people can read it. That takes a
  token with the scope `full`, and the answer says who can read the page now and who could before. With `access_change` as `ask` nothing is
  moved then. Where a public link would show the page, only you can agree to that, in Zettel.

A page or a space is shared with somebody by their id, their email address or their name. If several people have that name,
nothing is changed, and the answer lists them. It says afterwards who can do more or less than before, or only that it is
done, if the owner of the token cannot open it any more.

A call with an argument that the tool does not know is refused. The answer names it, says which one was probably meant,
and lists those that there are.

**An answer says what was there before.** `change_page` has the old title, icon and other names as `was`, and `move_pages`
and `restore_pages` the old places. Sent back as it is, `was` undoes the change: to `change_page` what that gave, and each
entry of the other two to `move_pages`. That of `change_page` also says what the change made, so it is refused if
somebody has changed the same since, and replaces nothing of theirs. `restore_version` with an `undo_version_id` undoes what was written. Text that was added is taken away by exchanging it for `""`, with some
of the text around it if the page had the same before.

**What an assistant has read can leave through its other tools**, a browser or a shell for example, and Zettel cannot see
that. Give it a token for one space if it is to read less.

## 4. Afterwards

Zettel keeps a list of every change that your tokens made or tried, over MCP and otherwise, and how many pages each read
per day. Only you can see it, and it goes back 90 days. It is under your tokens, in **Settings → API tokens**, as "What
your tokens did", with a button that moves a page back where it was, and one that puts an old title, icon or other names
back. A change that a token may not make, or that your
own role does not allow, is in the list as tried: one line an hour for each kind, with how often. What a program read,
or was not allowed to read, is not in the list. The API has it as
`GET /api/workspaces/{workspace_id}/token-activity` and `…/token-reads`, for a browser that is signed in and for
`ztl login --password`. What administers the workspace is also in its log, with the name of the token.

| What it did                    | How to undo it                                                       |
| ------------------------------ | -------------------------------------------------------------------- |
| Made a page                    | put it in the trash                                                  |
| Copied a page                  | put the copy in the trash: the list names the copy, not the original |
| Put a page in the trash        | restore it, as long as nobody has deleted it for good                |
| Put several pages in the trash | restore them there: the list says how many, and not which            |
| Moved or tagged several pages  | the assistant was told how each was before: the list says how many   |
| Moved a page                   | the list says where it was; not which page it stood after            |
| Changed a title or an icon     | put it back: the list has what the page was called and its icon      |
| Wrote on a page                | restore the version before it, in the history of the page            |
| Changed a comment              | the answer to the assistant had what the comment said before         |
| Shared or restricted a page    | in the share dialog. Whoever has read it meanwhile has read it       |
| Deleted for good               | only from a backup                                                   |

To stop an assistant at once, revoke its token.

## Limits

For each token: 600 requests at once and then 20 per second. A few calls run at the same time, and more have to wait.

## For whoever runs the server

`ZETTEL_MCP=off` takes the endpoint away. A proxy needs no special settings: every call is one POST with one JSON answer
within 35 seconds. The server speaks the protocol of 2026-07-28, and 2025-11-25, 2025-06-18 and 2025-03-26 without
sessions.

**A change is made once**, also if the database goes away in the middle of it: the server sends it again by itself for as long
as the call has time, and answers with `done` and what was made if an earlier try has made it. `outcome_unknown` is the
answer if nobody can say by then whether it was made: then look before you call again. If the connection of the client
breaks before the answer, `ztl mcp` sends the call again under the same name. Another program can do that with the header
`Change-Key`: a random UUID, a new one for each call and the same one when it sends that call again.

The log has a line for each call: the tool and what became of it, never what was in it.
