# Zettel from the command line

`ztl` does what the browser does, for people who like a terminal and for scripts. Every route of the API is a command. Replace
`notes.example.org` with your Zettel's address.

## 1. Install

Every [release](https://github.com/zettelorg/zettel/releases/latest) after 0.2.0 has `ztl` among its files:

| System | Package                             | For                                 |
| ------ | ----------------------------------- | ----------------------------------- |
| Linux  | `ztl-<version>-linux-x86_64.tar.gz` | any Linux                           |
| Linux  | `ztl-<version>-linux-arm64.tar.gz`  | the same, on a 64-bit ARM processor |
| macOS  | `ztl-<version>-mac-arm64.tar.gz`    | a Mac with a processor of Apple     |
| macOS  | `ztl-<version>-mac-x64.tar.gz`      | a Mac with a processor of Intel     |

Download the one for your computer, and put the program where your shell finds it:

```sh
mkdir -p ~/.local/bin
tar -xzf ztl-*.tar.gz -C ~/.local/bin ztl
```

Beside each package is a file with the same name and `.sha256` at its end. `sha256sum --check ztl-*.sha256` on Linux, and
`shasum --algorithm 256 --check ztl-*.sha256` on macOS, shows that the download is whole.

- **On macOS** the program is not signed. If the system refuses to start it, and you trust the release, allow it once:
  `xattr -d com.apple.quarantine ~/.local/bin/ztl`.
- **On Linux** it needs nothing of the system, so it asks the DNS for names and no other service. If your server has a name that only
  mDNS knows, such as `notes.local`, use its address, write it into `/etc/hosts`, or build `ztl` yourself as below.
- **On Windows** there is no `ztl`. The one for Linux runs in WSL.

To build it yourself, with [mise](https://mise.jdx.dev), in a copy of this repository:

```sh
mise trust && mise install
mise x -- cargo install --locked --path crates/cli
```

`ztl --version` says what you have. A `ztl` that is a little older or newer than the server works. A command that the server does not know yet
says so, with both versions.

To complete commands with the Tab key, for bash:

```sh
mkdir -p ~/.local/share/bash-completion/completions
ztl completions bash > ~/.local/share/bash-completion/completions/ztl
```

`ztl completions zsh` and `ztl completions fish` are for those shells, each with a folder of its own.

## 2. Sign in

There are two ways, and you can use both at once.

|                | `ztl login`                             | `ztl login --password`                                                                    |
| -------------- | --------------------------------------- | ----------------------------------------------------------------------------------------- |
| You need       | an API token                            | your email address and password                                                           |
| It is good for | one workspace, as far as its scope goes | everything you may do, also your account, invites, tokens and the server's administration |
| It ends        | when the token expires                  | after 12 hours, or when you sign out of the computer                                      |

**With a token.** In the browser, open **Settings → API tokens** in the workspace, press **New token**, and choose the least that is enough.
The token is shown once. Then:

```sh
ztl login
```

It asks for the address of the server and for the token, checks it, and shows what it may do.

**With a password:** `ztl login --password`. If you sign in only through a provider such as authentik, you have no password for this. Use a
token.

`ztl whoami` shows at any time where your commands go and as whom. `ztl logout` ends the session and forgets the token here. The token itself
stays valid until you revoke it, in the browser or with `ztl tokens revoke`.

**A profile keeps one token.** `ztl login` with another token under the same profile asks before it puts the new one in
the place of the old one, and says what each may do: whatever uses the profile, such as an AI client that starts
`ztl mcp`, would go on with the new one. Where nobody can answer, it stops. `--replace` says yes beforehand, and
`--profile` with another name keeps both. A token that has ended is replaced without a question.

**Several servers or workspaces:** each is a profile. `ztl login --profile work` makes another one, `--profile work` uses it for one command, and
`ZTL_PROFILE=work` for all that follow. The first one is the default; change that in `~/.config/ztl/config.toml`.

**Your token is in a file,** `~/.config/ztl/credentials.toml`, that only you can read. If you have a password manager, let it keep the token: write
the profile into `~/.config/ztl/config.toml` yourself, and do not run `ztl login` for it.

```toml
default = "home"

[profiles.home]
server = "https://notes.example.org"
workspace = "family"
token_command = ["pass", "show", "zettel"]
```

The password manager runs only for commands to that server, and the token goes to no other.

**A server without HTTPS** is refused, except on your own computer: anybody on the way could read the token and every page.
`ztl login --insecure-http` accepts it for one profile.

## 3. Ten examples

What stands in `<…>` is an id. The help of each command says which other one lists it.

```sh
# 1. What is there
ztl spaces list
ztl pages tree --space-id <SPACE>
ztl pages list-tree --all

# 2. A new page at the end of a space
ztl pages create --title "Soup" --space-id <SPACE>

# 3. Another title
ztl pages change <PAGE> --title "Tomato soup" --icon 🍅

# 4. Below another page. You are asked if other people could then read it.
ztl pages move <PAGE> --parent-page-id <PAGE> --position first

# 5. Into the trash, and back to where it was
ztl pages trash <PAGE>
ztl pages restore <PAGE>

# 6. Who can open it, and one more person who may read it
ztl sharing page-access <PAGE>
ztl sharing set-page-access <PAGE> --email ben@example.org --level view

# 7. A group, and somebody in it
ztl groups create --name "Parents"
ztl groups add-member <GROUP> <USER>

# 8. What happened in the workspace
ztl audit list

# 9. Where you are signed in, and an end to all but this. Needs ztl login --password.
ztl me list-sessions
ztl me end-other-sessions

# 10. Any route, also one that this ztl does not know
ztl raw GET /api/info
```

`ztl --help` lists all groups of commands, `ztl pages --help` those about pages, and `ztl pages create --help` says everything about one.

`<PAGE>` is the id of a page, or its address as you copy it from the browser. A command that goes some day says `Deprecated` in its help.

**`ztl` never fills anything in.** If a value is missing that the server needs, it says how to give it, and sends nothing. The help of each
command says what happens if you leave out one of the others.

**Use the `ztl` of your server's version.** Another one may not know what the server takes. It says so if the server refuses something and is
not the same version.

**It asks before what cannot be taken back**: deleting for good, and everything that changes who can see or do something. The question shows
what you are about to agree to. `ztl pages move` and `ztl pages restore` ask only if other people could see the page afterwards.
`--access-change accept` says beforehand that they may, and with `--access-change ask` nothing is moved then, without a question.

**Passwords and tokens are never arguments**, because everybody on the computer can read those. `ztl` asks for them without showing them, or takes
them from a file, `--password-file <FILE>`, where `-` is standard input.

**`ztl export` takes everything out that you can open**, as Markdown or HTML in one ZIP, with the pictures and files of the pages:

```sh
ztl export family.zip
ztl export --space <SPACE> recipes.zip
ztl export --page <PAGE> --format html soup.zip
```

The file has its name only when all of it has arrived, so a script never takes half an export for a whole one, and one that is
there stays unless you say `--overwrite`. While it comes in it is a new file in the same folder that only you can read, with a name
that nobody can guess, and `ztl` writes through no link that somebody put there. That file is gone again if the export fails or you
end `ztl` with Ctrl-C, and a file that got the name meanwhile is not replaced. [export.md](export.md) says what is in it.

**`ztl import` brings notes in**: a folder with notes in Markdown, such as a vault of Obsidian, a ZIP of one, or an export of Notion, of Trilium or of Zettel itself. It needs `ztl login --password`:

```sh
ztl import --workspace friends recipes.zip
ztl imports start <IMPORT> --workspace friends --parent.in space --parent.space-id <SPACE> --tags cooking --unlinked-attachments append
ztl imports get <IMPORT> --workspace friends
```

The first sends the file, or packs the folder and sends that, waits until the server has read it, and shows what would become of it: nothing is a page yet. The second makes the
pages, and the third says how far it is. Name each tag that is to come along with a `--tags` of its own. Without any, say it with
`--body <FILE>`: `{"parent": {"in": "space", "space_id": "<SPACE>"}, "tags": [], "unlinked_attachments": "append"}`. A file that the server cannot
import ends the command with 1 and the reason. If the folder can be one that was imported before, it says so: `--earlier-folder go_on` goes on with that import, and
`--earlier-folder as_new` makes a new page of every note. [import.md](import.md) says what comes along.

## 4. In scripts

```sh
export ZTL_SERVER=https://notes.example.org ZTL_WORKSPACE=family ZTL_TOKEN=…

ztl members list -o json | jq -r '.items[].display_name'
```

- **`-o json`** (or `ZTL_OUTPUT=json`) prints what the server sent, one document on one line. Use it: the text for people may change with any
  release. Control characters in names are written as `\uXXXX`, which every JSON reader turns back.
- **Results go to standard output,** everything else to standard error.
- **Nobody is there to answer questions,** so a command that would ask needs `--yes`. Without it nothing is changed.
- **Every list is `{"items": […], "next": …}`.** One that can be long comes in parts: `next` says where it goes on, and goes back as
  `--after`. `--all` follows it to the end, with one JSON document per part, and `--limit` says how many items a part has. Where `next` is
  always `null` the list is whole.
- **`--body <FILE>`** takes the whole body as JSON instead of its flags, and `-` takes it from standard input.
- **Make a token for each script,** with the least scope that is enough. Then you can revoke one without stopping the others.
- **A flag comes before a variable, and a variable before the profile.** The variables are `ZTL_SERVER`, `ZTL_WORKSPACE`, `ZTL_TOKEN`,
  `ZTL_PROFILE` and `ZTL_OUTPUT`. `ZTL_TOKEN` goes to whatever server you name, so set both together.

The exit code says how it went. These numbers stay as they are:

| Code | Means                                                                                                                                      |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| 0    | done                                                                                                                                       |
| 1    | anything without a number of its own, and "no" to a question                                                                               |
| 2    | something is missing or wrong in the command. Nothing was changed                                                                          |
| 3    | not signed in, or not any more                                                                                                             |
| 4    | you, or this token, may not do that                                                                                                        |
| 5    | not there, or you cannot see it                                                                                                            |
| 6    | it clashes with how things are, for example a name that is taken                                                                           |
| 7    | too many requests, a page that is busy or a file that does not come, and waiting did not help                                              |
| 8    | no answer, and trying again did not help. After a change, **look first before you repeat it:** it may have been done. The message says how |
| 9    | the server is older than this command                                                                                                      |
| 10   | the change was made before, by this very request, and not a second time. **Do not repeat it**                                              |

**`ztl` tries again by itself** when the server says that it comes too fast, that it cannot answer now or that it does not know what became of a
change, when a proxy does not reach the server, and when the connection is lost on the way. It waits a little longer each time, and as long as
the server asks for. After a minute and a half at most it gives up. Ctrl-C ends it before that: after a change, look first whether it was
made. An address where nobody answers at all is not tried again.

**Every change is made once.** `ztl` gives each one a key, which stays the same when it tries again, and the server makes a change with one
key once, however often the request arrives. So it can turn out that the first try made the change and only its answer was lost. Then:

- The exit code is 0, because what you asked for is done. Standard error says so, with the id of what was made.
- With `-o json` you get `{"done":true,"made":…}` in the place of the usual answer. `made` has the kind and the id of what was made, or
  is `null`.
- A new invite or token is lost with that answer, so the command fails with 10. Take it back, as the message says, and make another.

If the server has made the change before the first try, something on the way has sent the request twice, such as a proxy. That is 10 as well,
with `already_done`.

A few changes are not sent again unless they came too fast, because the server does not say that it has done them: signing in and out, all that
goes with a sign-in provider under `ztl session`, `ztl pages record-visit`, `ztl admin start-assistant-check`, and `ztl raw` with a route that
this `ztl` does not know.

## 5. AI clients: `ztl mcp`

Some AI clients can only start a program and talk to it. `ztl mcp` is that program: it passes everything on to the MCP endpoint of your
server. Your token stays with `ztl` and does not have to be in the settings of the client. A call that is lost on the way is sent again for up to 50 seconds, and
done once. The server has to offer MCP; one that does not is
named in the answer to the client.

For Claude Code:

```sh
claude mcp add --scope user zettel -- ztl mcp --profile ai
```

`--scope user` is for every folder. Without it Claude Code knows the server only in the folder where the line was run.

Most others want this in a settings file:

```json
{ "mcpServers": { "zettel": { "command": "ztl", "args": ["mcp", "--profile", "ai"] } } }
```

**Give it a token and a profile of its own,** with `ztl login --profile ai`, and each further client another one: two
clients on one profile are one token. What an AI client may do is decided by the scope and the reach of
the token, and by nothing else. For one that should only read, choose the scope _Read only_.
With a token that Zettel lists with _AI clients only read_, they only read over MCP, whatever its scope
([why](mcp.md#1-make-a-token-for-it)). The other commands do what the scope says.

At its start `ztl mcp` writes one line to the log of the client: whose token it is, what it may do at most, and where.

## 6. When something goes wrong

- **"this token is for the workspace …":** a profile is for one server and one workspace. Use `--profile` with another name.
- **"no answer from …":** the address, the network or the certificate. `ztl` uses the certificates of your computer, so a private certificate
  authority has to be installed there.
- **"… answered 502 Bad Gateway with something that is not from Zettel":** the proxy in front of Zettel answered, or the address belongs to
  something else.
- **"this request does not come from the address of this server":** use exactly the address in the server's `ZETTEL_PUBLIC_URL`.
- **"other people may read …":** somebody else on this computer could have read your token. Revoke it, run the `chmod` that the message names, and
  sign in again.
- **"there is no folder for a session":** `ztl login --password` keeps its session only where it disappears when you sign out of the computer, in
  `$XDG_RUNTIME_DIR`. Many servers, containers and macOS have no such folder. Use a token there.
