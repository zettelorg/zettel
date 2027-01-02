# CLAUDE.md

Zettel is a self-hosted, multi-user notes app: a Rust (axum) API with a React/Vite UI in `web/`, and an app for the
desktop in `desktop/` that shows it.
Tools and tasks all come from mise (`.mise/config.toml`).

## Definition of done

**`mise run ci` passes.** It runs exactly the gates CI runs (`ci:parity` enforces this). Do not
call a change done while any of them is red. Run a single gate with `mise run <task>`.

## Layout

- `crates/api` (`zettel-api`): DTOs shared by the server and the UI (serde + utoipa + ts-rs), one
  module per area. How an id may be written is one function (`id_text.rs`), which the server, the tools and `ztl` ask: with hyphens or without, and a
  page also by its address in the app.
- `crates/text` (`zettel-text`): the text analyzer (words, folding, stemming, queries, snippets). Its
  output is stored: bump `ANALYZER_VERSION` with any change to that output.
- `crates/find` (`zettel-find`): matching and ranking, for titles and texts. What stands for a typed word is an `Evidence`
  (`evidence.rs`), the one place that says what is sure, what is a guess, and which comes first; every number is in `constants.rs`,
  and `order_tests.rs` has what holds for any order. The browser runs the same code:
  `crates/find-wasm` wraps it, and `mise run build:find` writes `web/src/lib/title-index/wasm/`, which
  is generated and **not** committed. Every task that compiles `web/` runs it by itself.
- `crates/doc` (`zettel-doc`): page content: `engine/` (the Yjs document), `schema/`, `blocks/` (a document as
  blocks and back), `markdown/` (`Rendered::parts` cuts a long text for a model), `media` (what a file is, by its bytes), `embeds` (which links are
  shown in a frame, and the one list of their sites), `words/` (finding a heading, a quote or a piece by what it says). A change to `schema::describe()` is a
  new `DOC_SCHEMA_VERSION`.
- `crates/index` (`zettel-index`): the search index of a workspace, and finding pages in it as one person may see it. The titles
  above a page answer for it as far up as this person can read (`tree.rs`). A page with comments is stored twice, with them and without (`edition.rs`), and
  whoever is not told what people say has a view of the second, so nothing else has to leave a comment out. The loop of a search is `ranked`, for the server and the evaluation alike. `crates/search-eval` measures whether it finds the right
  page, kind by kind and at every entrance: tests only. Half of its queries are held out, and all of `birdhouse-meaning.json`, which `tests/meaning/` asks with the real model in `test:meaning`: fit nothing to them (its `README.md`).
- `crates/meaning` (`zettel-meaning`): search by meaning without the model: a page in pieces, and the numbers that stand for what each says. Pure
  as well. A change to how a page is cut is a new `CUT_VERSION`, which `tests/meaning/golden.rs` holds. A piece of a comment is never one of the text: they are two types up to
  the column of the database. Only `ReadableView::nearest` in `crates/index` compares a question with a passage, for the pages of its view alone. Every vector has what made it (`MadeBy`), and there is no cosine
  of two that were made by different models. `ruler/` says how near is near for a model that nobody knows, with made-up pages: a change to `pages.txt` is held to the real model by `test:meaning`.
- `crates/embed` (`zettel-embed`): the model that makes those numbers. It is the only crate that uses `rten`, and has no network, no SQL and no async. `files.rs` alone says which
  files the model is, by their checksums, and `mise run fetch:model` gets them into `models/`. What it gives is compared with the official implementation (`tests/reference.jsonl`, written by
  `scripts/dev/meaning-reference.py`). A change to how the files are read that changes the numbers is a new `READING` (`model.rs`), and another `rten` a new `RUNTIME`.
  A piece that is too long for the model is given back and divided, never cut. `crates/embed-mock` is a model without
  files, behind the same trait `Embed`, for the tests of others, and never a dependency of an app crate but for those.
- `crates/collab` (`zettel-collab`): an open page as a state machine (`Room`), the frames of its socket and what
  is saved together. `crates/{text,find,doc,collab,meaning}` are pure: no I/O, no async and no clock of their own.
- `crates/import` (`zettel-import`): reads the exports of Trilium, of Notion and of Zettel itself, and folders of notes, which are untrusted, and says what is in them.
  `Program::of` tells whose an archive is, `Archive` and `Limits` are the same for all, and each program has a reader of its own. That of Trilium
  knows no blocks. That of Zettel (`zettel/`) reads the sidecar types of `zettel-export`, a page in pieces (`read_back.rs` there), each as a `Metered`: whoever wants one says how much memory it may take, and there is no other way to its bytes
  (`zettel/records.rs`).
  `crates/server/src/imports/` makes pages of what they find: one engine, which asks a `Source` (`source.rs`) and knows no program. A further program is one
  more `Source` with a folder beside `trilium/`, `notion/` and `zettel/`. An id in a file names something in that file and never becomes an id in the database: it is a `Foreign`, and
  a test has the list of who may open one. A time from a file is a `PastTime`.
  What a warning is about (`WarningDetails`) is a piece of somebody's note: `Tally` alone cuts and keeps it, with a limit for each note, `store_read_notes` holds
  the limit for the import, and only whoever has made the import reads it. A title in the source of a diagram goes through `label` (`map.rs`). **Whatever Zettel exports it imports**: a
  new limit of either side gets its case in `crates/export/tests/export/reliable.rs`, and no entry is packed tighter than `MOST_RATIO`.
  **Notion** is `notion/`: a reader that makes the same `NoteTree` of it that Trilium has (`tree/made.rs`), so its HTML goes through the one conversion, in the words
  that `html/notion.rs` puts it into. What is a column of which kind is said in `notion/cells.rs` alone: HTML says it, and for a CSV all cells have to agree, or it is text. A ZIP that has
  nothing but ZIPs in it is the parts of one archive (`archive/part.rs`), of every program. The made-up workspace in both forms is in `crates/test-support/src/notion.rs`, and what becomes of it
  in `crates/server/tests/http/imports/notion-*.txt`.
  **A folder of Markdown**, also a vault of Obsidian, is `vault/`: it says what each note is and where each link leads, by paths. What its texts say is read by
  `read_foreign` in `crates/doc/src/markdown/foreign/`, which goes through the one parser and gives [`Changed`] for whatever a page says in another way. Such a note
  is known by its path: `existing_cte!` in `crates/db/src/imports/existing.rs` says when two imports are of one folder. What becomes of properties is
  one function, `crates/server/src/imports/notes/properties.rs`. The made-up vault with every feature is in `crates/test-support/src/vault.rs`, and what becomes of it in
  `crates/server/tests/http/imports/vault.txt`. Whether a folder is that of an earlier import, the server proposes and a person decides (`imports/existing.rs` in `crates/db`):
  nothing goes below a page that is there without that.
- `crates/export` (`zettel-export`): what a workspace is as files in one ZIP: the names (`Name`, which only a `Folder`
  makes, with the room that the longest path leaves it), the `Plan` of where each page goes, a page as Markdown or HTML, the files for Zettel (`sidecar`: the
  types that a reader of an export has too) and the ZIP itself, written piece by piece. It is pure as well, and
  `docs/export.md` describes the format. A new kind of block gets its answer in `html_page.rs`:
  `crates/export/tests/export/every_kind.rs` fails without one. The threads of a page are in its file for Zettel alone, written one at a time
  after it; a new kind of thread or comment gets its example in `tests/export/threads.rs`.
- `crates/oidc` (`zettel-oidc`): the OpenID Connect client. `crates/oidc-mock` is the provider that
  tests sign in at, never a dependency of an app crate but for tests.
- `crates/reach` (`zettel-reach`): whose an address is (`Place`), and the one door to an address which somebody else
  has chosen: `Rules::admit` looks at every address that a name has, and only it makes a `Reachable`. Whatever
  connects to such an address takes a `Reachable` and nothing else. The address of a provider of language models, which an admin of the server enters, has a door of
  its own there, by the same tables and `MANY`: `Provider::read` judges a number, `Provider::admit` what a name leads to, and what it gives is an `AtProvider`, which is no `Reachable` and which `zettel-ai` alone connects to. An address of IPv4 that is written as one of IPv6
  is judged as the one it is (`unwrapped`). The list of an admin (`Allowed`) is read once, and one wrong entry is no
  list.
- `crates/fetch` (`zettel-fetch`): fetches a page or a picture from such an address, for the preview of a link, and a file of any size for a
  page (`Fetcher::file`, which gives a `Download` whose bytes come while somebody asks for them). Its
  `Network` connects to a `Reachable` only, also after a redirect, and every step that comes to nothing takes the
  same time, however many addresses a name has (`Fetcher::step`). `crates/fetch-mock` is an internet for its tests, without sockets. A new file that opens
  a connection gets its line in `crates/server/src/ways_out_tests.rs`.
- `crates/tls` (`zettel-tls`): `use_ring()`, which every program calls before it makes its first HTTP client.
- `crates/db` (`zettel-db`): all SQL, the migrator, the `Db` handle, `DbError`, who may do what in a
  workspace (`Scope`), and what is announced after a commit (`Committed`). It is the only app crate
  that uses `sqlx`. Folders: `identity/` (accounts, sessions), `tenancy/` (workspaces, members), `access/` (who
  reads what), `sso/` (people from the sign-in provider: `rules/` is what its groups give, `asking/` how the
  server asks it about them again; the comment of `asking/mod.rs` says when a refusal disables somebody; `scim/` is the list that it
  sends by itself, and its comment says who wins when the two differ; nobody loses anything by its silence, and whatever takes something
  from many people waits for an admin (`scim/hold.rs`)), `tree/` (pages), `body/` (what is on a page: whoever writes there shows a `Writer`), `files/`,
  `tags/`, `previews/` (of links: one is there as long as its link is in the text of its page, which `shown_preview!` says), `comments/` (threads about a page or about words in its text: whoever reads the page reads them, by `readable_threads!`. One about words is there once its mark is stored, and until then it is `placing`: every statement that names `comment_threads`, `comments` or `notifications` says `there!` or `not_there!`, which `tests/db/comments/there.rs` holds), `inbox/` (who is told of a comment: `recipients` alone says who, for a new comment and for a changed one, and only it makes the `Told` that `notify`, which has the one `INSERT`, and `retell` take; `inbox_cte!` is the one way to what a person was told, of pages that they can open now. A mention in the text of a page has a row in `page_mentions` for as long as the page is there, which holds that it tells once: `mentions.rs` stores it with the projection and finds who wrote it in the log, and `telling.rs` tells, a minute later, or within an hour of the page being shared. What one writer mentions somebody for on one page is told one by one, and is one entry where the inbox is read (`is_entry!`). Whatever stores a text without an entry of the log says with `Begins` whether its mentions are new), `imports/` and `public/` (links by which anybody reads a page). Whoever changes something about a page that is not in its row, such as a tag or a comment, calls
  `search::touch_search`, or `read_again_of_tag` for what very many pages have: that only writes down which ones (`search_again`), and the server has them read
  again later, a thousand at a time (`crates/server/src/search/again.rs`).
  **No row of `users` is ever deleted** (`identity/deleting.rs`): that of a deleted account stays, emptied, because what the person did among others refers to it, and
  `users_deleted_check` holds what it says. A table with a key to `users` that cascades is decided about in `crates/db/tests/catalog/accounts.rs`. What they leave goes one workspace after another
  (`tenancy/leaving.rs`), and for good after 30 days (`goes_at`).
  `meaning/` has the numbers of pages for search by meaning, and knows no rights: ask it for pages that somebody can read. What models there are, which one answers in a workspace and when its numbers may go is
  `Standing` (`meaning/standing.rs`) and nothing else, which `crates/server/src/meaning/chaos_tests.rs` holds with random choices. `Db::may_go` is asked before each request to a model of somebody else.
  `properties/`, `rows/` and `databases/` are for what pages have values of (`docs/databases.md` says it for people). `KnownProperties` (`properties/known.rs`) is the
  one place that says which properties somebody knows and which one a name means, and `change_values` the one that writes a value, but for tags: it takes a `Cell`, typed by the kind of the
  property. A filter is a `Test` (`databases/row_test.rs`), whose comparison goes with its operand, and a setup that was stored is read as `Resolved`, without whatever is gone or hidden. Which rows
  a view has is decided in memory (`rows/judge.rs`, `rows/order.rs`), of the few facts that `rows/facts.rs` reads of every row. A new kind of property is an arm in each of these, and in
  `rows/model.rs` of the tests, which answers random questions a second time. Which page may have a value of which property is
  `Known::rank`, that no database has two columns of one name `columns_are_told_apart`, and what a change says is looked up for all of its pages at once (`Finder`, `Resolver::find`): one
  statement for each kind of thing, which `plans/how_many.rs` counts. What somebody takes out of a value is in `taken_values`, so that they can put it back without a word about what they cannot
  see. An option that was deleted is in `deleted_options`, and no other statement has to know of it. An ordered list with its places in a table is a `ListInOrder`, which says where a thing stood. A database is a page that the table
  `databases` lists, and its rows are the pages directly below it: `Db::tree_page` leaves out the rows of a database that
  the caller can open, and not what is below a row, `Db::every_page` has them, and `Db::pages_by_id` gives the one that
  is named. A row of a database that the caller cannot open is in the tree like any page below something hidden.
  `Db::page_tree` (`tree/page_tree/`) gives a few levels in the order that people see, for programs: it asks for one level after the other, so that it costs
  what it shows and not what there is. A list is in an answer as a whole or not at all, and only one that is longer than any answer is cut: whoever asks again
  for what has something below it and shows nothing gets everything once, in few calls, which `crates/db/tests/db/tree/crawl.rs` counts.
  Where a page is, is a `Way` (`tree/way.rs`): the names from the space down, with whatever its reader cannot open as one hidden step, and its address, which
  `WayRow::leads_to` alone writes, without the host for the assistant (`Scope::origin`). Whatever answers with one page (`read_page`, `page_facts`) reads it in the same statement.
- `crates/ops` (`zettel-ops`): the OpenAPI document as typed operations (`Catalog`), and every rule about
  their names, effects and tools. `gen` makes `ApiRoutes.ts` from it. It depends on no other app crate.
- `crates/tools` (`zettel-tools`): a tool for every route that takes a token: what it takes, whether the arguments are
  that, and the call inside the process. One call makes a change, at once: the scope and the reach of the token say what it may
  do, and nobody is asked. A change goes out under a `Change-Key`, and is sent again until it is settled (`repeat.rs`). It gets the whole router and the catalog, and knows neither the server nor
  the database, nor how a model gets to know of the tools.
- `crates/mcp` (`zettel-mcp`): the MCP endpoint `/api/mcp`, which shows those tools to AI clients. It is the only
  crate that uses `rmcp`, but for its client in `crates/e2e`. What models see is committed in `crates/mcp/tests/`;
  `ZETTEL_ACCEPT=1 cargo nextest run -p zettel-mcp` accepts a change to it: `usual.txt` has the tools that every list has whole
  (`("x-mcp" = json!("core"))` at the route, `whole.rs`), `short.txt` the others (`short.rs`), and `instructions.txt` what a model is told
  first. The lists have sizes that a new tool can pass (`the_lists_stay_small`), and no size is raised: what a person rarely asks for goes in
  `ONLY_FOUND` (`definition.rs`), whose tools are in no list, and are found and run. Which list has a tool under its own name is one
  function, `is_listed` (`docs/mcp.md` says what no list has, and a test compares). `ALWAYS_THERE` are the few that Claude Code loads from the start. `run_tool` runs every tool, and `run_read_tool` only what reads. The tests there go
  over the routes as they are and as they will be once every one is built.
- `crates/ai` (`zettel-ai`): talks to providers of language models, and is the only crate that uses `anthropic`. It checks a
  connection, and makes one call of a conversation with tools (`Endpoint::chat`), whose text is heard as it comes. What a model wrote goes
  back to it as it came (`Round`). A small difference between programs that speak chat completions is a `Dialect` or a case in `compatible/reading.rs`. Where a provider may be is not said there but by `zettel-reach`, which it depends on and on no other app crate but `zettel-tls`. What a provider is told is held to a list of headers in its tests. `crates/ai-mock` is
  the provider for tests, never a dependency of an app crate but for those. That SDK has `serde_json` keep the order of fields in whatever is built with it, so sort a `Value`
  (`sort_all_objects`) before you write it to a file, a model or a person.
- `crates/cli` (`zettel-cli`, binary `ztl`): the command line. It has a command for every route, made from
  `api/openapi.json` when it starts, so a new route needs no code here, but its line in
  `crates/cli/tests/commands.txt`. All that it prints goes through `Clean` (`text.rs`).
- `crates/server` (`zettel-server`, binary `zettel`): the axum router, Swagger UI at `/api/docs`,
  the SPA fallback behind the `embed-ui` feature, and the `gen` codegen binary. It has no SQL.
  Folders: `auth/` (credentials and the extractors for who calls), `http/` (layers, request data, limits),
  `collab/` (rooms and sockets around `zettel-collab`), `mcp/` (what is around the endpoint), `activity/` (what
  programs changed and how much they read, for whoever made their tokens), `public/` (what a visitor with a
  public link gets), and one for the handlers of each area. `assistant/` has the connections to those providers: only an admin of the server enters an address, because it can
  be in the network of the server. It answers questions as well: `turns.rs` has the routes, `run.rs` asks the model and looks up what it wants to know until there is an
  end, `talk.rs` says what goes along, `look.rs` has its tools (`ask.rs` reads what a model says to a database, `rows.rs` asks and answers, `totals.rs` adds up; every word of `ask_tool.rs` goes along with each call, and a small model has little room), and `live.rs` what is being answered now, which its person reads by asking again and again what is
  new. Four types say what is allowed, and a test keeps every other way out: `AiOn` (the switch `ZETTEL_AI` is on), `MaySend` (the database lets this one call go,
  for a person who has agreed), `to_provider` (`way.rs`, the one place that makes an `Endpoint`), and `ReadPage` (`inside.rs`, a page of which a route has said
  something: only such a one becomes a source). `inside.rs` alone makes a request `Channel::Assistant`. Help with a marked text (`texts.rs`, `help.rs`) goes through the same `Under` in `zettel-db`, which alone makes a `MaySend`, and
  the same `course.rs`; nothing of it is stored. A `Course` is a place among those that are answered now: whoever has one asks for the go-ahead then and not before. `Masked` in `zettel-doc` puts a number in the place of each address before the text goes out, and takes no other back. Whatever of a result does not fit is not given: `look.rs`
  notes a page as given when it is written down for the model, and `talk.rs` forgets what it has looked up when one of those is gone. A question ends once: every statement that ends one asks for
  `running`, and the trigger `ai_turns_end_once` holds it. `vault.rs` seals with `ZETTEL_SECRET_KEY` what the server has to read again, each kind with a key of its own
  (`Sealing`): the keys of those providers, the addresses of public links, and the refresh tokens of people. `Vault::try_open` says with which key a thing
  opens (`Tried`), and `sealing.rs` seals again what one from before has sealed (`ZETTEL_SECRET_KEY_BEFORE`): only a `Resealed` takes the place of a sealed thing, and only where that
  still is as it was read. A new kind of `Sealing` gets its place in the way through all of them (`after`, `SealedWalk`), which does not
  compile without it, and its column a line in `crates/db/tests/catalog/sealed.rs`, or an old key goes while something is under it. `sso/app.rs` signs somebody in to the desktop app through a browser: the browser
  gets a question and then a code, never a session, and the app exchanges the code. There is no way to ask how such an attempt stands, and none may be added: whoever began it could
  have sent its address to somebody else. `scim/` is where a program of the provider writes that list, with a secret that opens nothing else: its routes are in no document, so no tool and no
  command is made of them, and `crates/oidc-mock/src/scim.rs` sends what authentik does. `cli/` has the commands of the binary, and `verify.rs` what `zettel verify` does. `exports/` reads what
  `zettel-export` writes, one page at a time and only what the caller can open, and has a share of the memory for what an export keeps
  until its end (`exports/room.rs`). An answer that breaks off cannot say why, so `exports/last.rs` keeps that in memory for whoever began it (`get_export_state`). `imports/` also has the
  worker: one step for one import at a time, by turns, which goes on after a restart and asks for its memory
  (`imports/memory.rs`). `previews/` has a worker as well, for the previews of links. What a page may have in a frame is in
  `http/frames.rs`. What becomes of one note of each kind is in
  `crates/server/tests/http/imports/everything.txt`, which `ZETTEL_ACCEPT=1` writes anew. `cpu.rs` runs what takes
  the processor longer than a moment. `meaning/` has a model read every page in the background: what waits is no table but a comparison of versions
  (`Db::pages_without_meaning`), and its memory is set aside before the open pages get theirs (`room.rs`). `zettel` is compiled with the feature `mock-model` for journeys, never for people.
  An admin of the server can have a model of their own read them, over a connection of the assistant (`chosen.rs`, `remote.rs`): that admin alone decides, every page that is sent is in a space that is open to the assistant, and everybody can read where it goes
  (`get_meaning_info`). `trial.rs` tries it with made-up text first. A text that it fails at is to blame only if it has numbers for the fixed text (`sample.rs`), and what it says is in no log: it can have the text in it.
  `search/similar.rs` alone asks for pages that are near, for `similar` in the answer of a search. It never touches `items`, which `tests/http/search/similar.rs` compares
  with a server without it, and a search waits for it half a second at most in all
  (`Patience`). What one search compares is what the cache keeps until the next (`Cache::room`), so the second one asks the database nothing.
  `content/share.rs` alone reads the stored text of a page or a version for a request, and has its share of the memory before it asks
  (`text_exits_tests.rs` has the list of files that ask). Versions of one page are kept one after the other: the store takes a
  `VersionTurn` (`collab/versions.rs`) and nothing else, because one that is taken back must have none that rests on it. A change of a
  whole page that has lost against somebody who types gets the room for itself for a moment (`OpenPage::alone`), and what they type waits, for five seconds in all of
  its tries. Whoever has the page or the turn waits for no memory: both are given for memory that is there already (`Stock` in
  `content/writing/replacing.rs`), and work in the background takes the turn only if it is free (`collab/budgets.rs` has the order).
  `sandbox/` has the empty page in which a block shows HTML that somebody wrote. Its headers are what keeps such a
  source from running and from the session, the page and the network, so read its comment before you change one of them.
- `crates/test-support` (`zettel-test-support`): test-only Postgres harness, a dev-dependency of
  app crates and never a normal one. It holds the nextest setup script (`nextest-postgres`), `TestDb`,
  `fixtures`: `World` (two workspaces with people of every role), `PageWorld` (spaces and pages) and `BodyWorld`
  (content, files and links on those), `TagWorld`, `ImportWorld`, and what tests of several crates share: the
  client of an event socket, a shell for `ztl`, a browser's cookies, and how a test waits: for a thing with
  `until`, on a stopped clock with `passes`, in the middle of a statement at a door (`docs/testing.md`), and
  never for an amount of time (`ratchet:waits`). It uses `sqlx` directly.
- `crates/e2e` (`zettel-e2e`): tests only. It starts the real programs and drives them from outside, and
  knows nothing of what they are made of but `zettel-api` and `zettel-ops`. No app crate depends on it.
- `crates/xtask`: the ratchets and `ci-parity`. It must not depend on the app crates or on
  `zettel-test-support`.
- `migrations/`: sqlx migrations, embedded by `sqlx::migrate!` in `crates/db` and in test-support.
- `web/` (`zettel-web`): React, TanStack Router and Query. In `web/src/`: `lib`, `ui` (primitives),
  `api`, `editor` (the text of a page), `features/<name>`, `app` (routes, session, shell), `test` (helpers). `web/tooling/` tests the
  lint and compiler settings, `web/e2e/` holds the browser tests, `web/scripts/` the bundle check.
- `desktop/` (`zettel-desktop`): the app for Linux, macOS and Windows, with Electron: a window for the server that a
  person chose, and nothing of its own but the tray icon, the key for quick capture and the screen that chooses a
  server (`src/picker/`). It is a package of its own, with its lockfile, and shares with `web/` only
  `web/eslint.base.js`, `web/tsconfig.base.json` and the colours. `docs/desktop.md` says it for people. A page is an enemy
  there. `src/main/windows.ts` makes every window, sealed; `ipc.ts` hears every message and asks `sender.ts` who sent
  it; `navigation.ts` says where a window may go, `permissions.ts` what a page may ask for, `outside.ts` opens an
  `ExternalLink` and nothing else, and only for a press on the page of the window itself: the script before the page says
  that it was pressed (`src/preload/presses.ts`), `inputs.ts` believes it for a press that the main process saw, and a
  frame gets nothing. What each of the two gets of a press, and what takes a press back so that its link is nobody's
  (`pointercancel`), is one table, `src/shared/presses.ts`: a new way to press is a row there, and a driven way in
  `e2e/presses.spec.ts`. `ask.ts` sends the app's two requests of its own. eslint keeps each part of
  Electron to its module (`eslint.config.js`), so a second way around one of them does not lint.
  **Signing in at a provider** is in the browser of the system (`src/main/sign-in/`): the page of the server goes to `/app-sign-in`, which
  the app stops and reads (`request.ts`), `trips.ts` listens for one answer on 127.0.0.1 (`listener.ts`, the only file that may listen), opens the browser for
  the press, and exchanges the code from the session of that server (`claim.ts`). An older server never sends its page there, and an older app shows the page, which signs in in the
  window: neither asks the other what it can do. That nobody waits any more the page says by asking for a window at `/app-sign-in/stop`, as soon as the screen that waits is gone: a navigation would ask about unsaved work first. The app and the web app agree on that address and on what is in it by `tooling/routes.test.ts`.
  **The bridge is `ZettelDesktop` in `src/shared/bridge.ts`: four members, and never a fifth.** `web/` may use it and
  must work without it: `web/src/lib/desktop.ts` declares it once more, and `tooling/bridge.test.ts` compares the two. A
  page that is done closes its window (`window.close()`), and the app takes that window as gone. What is packaged, and with which switches, is in `scripts/packaging.ts` and `scripts/fuses.ts`. Who signs the app
  for macOS is `SIGNER` in `scripts/signing.ts`, a `Signer` or null: a build signs as that name or not at all, and with a name
  no release is built unsigned. The
  version of a build is `ZETTEL_VERSION`. Its icons are files of the one drawing (`web/scripts/icons/desktop.ts`).
  Whatever starts the app opens windows and takes a key of the desktop it runs on: on Linux only in the container of
  `scripts/run.ts`, and never on a desktop that somebody sits at. A driven test presses what takes its own window away
  with `pressAway` (`e2e/support/person.ts`), which waits for the window to be gone, and has a frame send its window to
  another address with `sendWindow`, which lets the frame answer first: the click of the test tool waits for a page that
  is gone by then, and a frame of another site is gone as soon as the window moves.
- `deploy/`: the Helm chart `helm/zettel` (values only: its templates are bjw-s' common library, in `charts/`) and
  `examples/`. A new variable of the server gets its line in the chart's `values.yaml`, too.
- `api/openapi.json`, `web/src/api/generated/` and `web/src/editor/contract/generated/` (what the tests of the
  editor compare it with) are **generated and committed**.

## Tasks

| Task                                                                    | Purpose                                         |
| ----------------------------------------------------------------------- | ----------------------------------------------- |
| `dev:db`, `dev:server`, `dev:ui`                                        | Postgres (Docker) / API (:8080) / Vite          |
| `fmt`, `fmt:check`                                                      | cargo fmt + oxfmt                               |
| `lint:rust`, `lint:ui`, `lint:workflows`, `lint:shell`, `lint:renovate` | linters                                         |
| `lint:helm`                                                             | the Helm chart and deploy/examples              |
| `lint:desktop`, `check:desktop`, `test:desktop`                         | the desktop app: eslint, tsc, vitest            |
| `test:desktop:app`                                                      | the desktop app, started and driven             |
| `test:desktop:server`                                                   | the desktop app on a server in the image        |
| `test:desktop:release`                                                  | the script that lets a release be signed        |
| `test:retry`                                                            | the script that starts a run of CI again        |
| `build:cli`                                                             | the packages of `ztl`, one started              |
| `check:types`, `check:lock`, `check:deny`, `check:gen`                  | typecheck, lockfile, cargo-deny, codegen drift  |
| `check:docs`                                                            | rustdoc without warnings, doc examples          |
| `check:bundle`                                                          | gzipped size caps of the built UI               |
| `test`, `test:rust`, `test:ui`                                          | nextest / vitest                                |
| `test:rust:e2e`                                                         | only the journeys of `crates/e2e`               |
| `test:leaks`                                                            | random requests by everybody, for long          |
| `test:e2e`                                                              | Playwright against the container image          |
| `test:restore`                                                          | a backup of a busy server, put back and tested  |
| `bench:ui`                                                              | how long a person waits in a large workspace    |
| `ratchet`, `ratchet:{lines,complexity,suppressions,pins,sql,test}`      | forward-only gates (docs/ratchets.md)           |
| `ratchet:waits`                                                         | no test waits a fixed time (docs/testing.md)    |
| `gen`                                                                   | regenerate OpenAPI + TS types                   |
| `gen:icons`                                                             | every file of the icon, from its one drawing    |
| `build`, `build:ui`, `build:image`                                      | release binary / web/dist / container image     |
| `build:find`                                                            | title search as WebAssembly, for `web/`         |
| `test:meaning`                                                          | crates/embed with the real model                |
| `fetch:model`                                                           | the model behind search by meaning, 230 MB      |
| `build:desktop`                                                         | the desktop packages, one installed and started |
| `pr:title`                                                              | PR title check                                  |
| `ci`, `ci:parity`                                                       | the full gate / CI-list parity                  |
| the other `ci:*` tasks                                                  | set-up steps of the CI jobs (docs/ci.md)        |

`mise install` also installs the git hooks (`.lefthook.toml`), which format what is committed. If your shell has only the shims of
mise, run `mise x -- lefthook install` once.

## Database and tests

- The server needs `DATABASE_URL` (Postgres) at startup and applies pending migrations then.
  `dev:server` defaults it to the `dev:db` container, and `ZETTEL_PUBLIC_URL` to the Vite address.
  `gen` never touches a database. A variable the server cannot read stops it at startup.
- Only whoever holds the lock of the server changes the tables. The migrations are in
  `crates/db/src/body/lock.rs`, and `ServerLock::migrate` is the one way to run them: the start of a
  server and `zettel migrate` both get their `ServerLock` from `OwnSession::take`. So a lock that is held is
  a server, or a `zettel migrate` at work. Which migrations a database has is asked in one place (`tables_of`).
- SQL goes in `crates/db`, with a test in the one test binary `crates/db/tests/db/`. A test in a
  crate without `sqlx` uses `TestDb::run` and `TestDb::texts`.
- Every statement for a reader or a visitor (`as_reader` and the like) is asked in `crates/db/tests/db/plans/` as well (`asked.rs`, or `parts.rs`
  for a list in parts), which fails for one that is not: a server has one plan for all values of a statement, and that must not read far more. A list
  in parts begins at a value (`part::after`, `part::before`), never at `$n IS NULL OR …`. `readable_cte!(among …)` names every access list that its
  statement asks about, or a page is missing without a word: the same test compares it with all lists.
- `crates/db/tests/catalog.rs` checks the schema itself: a new table has to be listed there by kind,
  and a tenant table needs `workspace_id` in its keys. A foreign key needs an index that finds its rows, for all
  of them and not only for those that are not deleted (`catalog/found_by_key.rs`). A constraint that a client can violate goes in
  `Constraint::KNOWN`.
- Use sqlx's runtime API (`sqlx::query`, `query_as`, `query_scalar`), never the `query!` macros:
  no build may need a database or a `.sqlx` cache. SQL is a string literal and every value is
  bound: `ratchet:sql` allows `AssertSqlSafe` in listed files only, and clippy bans
  `sqlx::QueryBuilder`. Only `zettel-db` and `zettel-test-support` may depend on `sqlx`,
  and nothing on its parts such as `sqlx-core` (`check:deny`). A new migration is a new file in
  `migrations/`; never edit one that has shipped.
- `test:rust` needs Docker (or `ZETTEL_TEST_DATABASE_URL` pointing at a Postgres you provide). A
  nextest setup script starts one container per run, migrates the `zettel_template` database, and
  removes the container when nextest exits. Every test that needs a database does
  `let db = TestDb::new().await?;` and ends with `db.close().await`. Its database is a fresh
  clone, so tests never share rows. Plain `cargo test` cannot run these tests.
- The setup script runs for tests matching
  `rdeps(zettel-test-support) - package(zettel-test-support)` in `.config/nextest.toml`, which
  also puts them in the `postgres` test group (16 at a time). `zettel-cli` is not among them.
- `docs/testing.md` says what is tested on which level.
- Whatever is stored so that it can be damaged is looked at by `zettel verify`: `inspect.rs` in `crates/db/src`, `body/`
  and `files/`. It writes nothing, what is only unfinished or being removed is no damage, and it goes on after what the
  disk does not give back.
- **Journeys** (`crates/e2e/tests/journeys/`, run by `test:rust`, by themselves with `test:rust:e2e`) start
  `zettel` and `ztl` as processes: from the setup link to a full workspace, stopping, SIGKILL in the middle
  of writes, Postgres gone, a broken network, upgrades, settings, single sign-on, an AI assistant. Begin with
  `Stage::new()`, call routes by operation id with `member.call("trash_page", &[&page])`, wait with
  `until(…)`, and end with `stage.end()`. At the gate of `journeys/imports/gate.rs`, a statement on `imports`
  that changes no row is not counted: a server looks for work with such a statement whenever it likes.
- A feature with a new way in, or with something new that is stored, adds its journey. Whatever is stored
  also becomes a `Change` of `Writer` (`journeys/writing/`), so that it is written while the server is
  killed. A new setting, in the environment or in `instance_settings`, needs its section in
  `docs/configuration.md`, with its default, a wrong value and the words of the server about it: tests compare all of that.
- Once a release is out, `scripts/dev/ship-migrations.sh release` keeps the checksums of its migrations, data to upgrade from and its
  document of the API (`crates/e2e/shipped/`).
- `crates/ops/tests/since_release` compares that document with the one of today: what a program of that release would miss needs its line, with the
  reason, in `accepted.rs` there. What can stay a while is `deprecated` instead, a route, a parameter or a field: no tool has it, and the help of `ztl`
  says it of a route and a parameter.
- In CI the tests come prebuilt from another job (`scripts/ci/nextest-run.sh`). The selection of
  packages and features is the same as locally, and is written down in that script and in
  `scripts/ci/nextest-archive.sh`: change both together.

## CI

- The workflows are in `.github/workflows/` (GitHub Actions, GitHub's own runners), and what their jobs begin with is
  in `.github/actions/`. `docs/ci.md` describes the jobs, the caches and what is published.
- A new gate is a mise task, a step in `ci.yaml` and an entry in `[tasks.ci].depends`. A step that only
  prepares something for a job is a `ci:*` task listed in `SETUP_TASKS` (`crates/xtask/src/ci_parity.rs`). A job
  names the tools of mise that it needs.
- A job with a gate has no `if:` but the one form of `crates/xtask/src/ci_left_out.rs`: the job `changes` (`ci:desktop:changed`)
  says whether a pull request into `main` changes something that the jobs of the desktop app read, and `ci` takes a job for
  passed that it left out for a pull request or for the tag of a release (whose commit changes the version alone, and is tested by the run for `main`), and no other that was skipped: on `main` every one that did not run fails.
  `ci:parity` holds the job `changes` and its task line for line (`crates/xtask/src/ci_decider.rs`, where a job that may be
  left out gets its entry in `ASKED`): after a "no" its second step asks git whether the pull request changes what makes
  the answer, and fails if it does. What the jobs read is the one list `TESTED` in `desktop/scripts/tested.ts`, with every
  file of mise by how its path begins (`OF_MISE`), and what makes the answer is `DECIDES` beside it. A test in
  `desktop/tooling/` reads a file outside the package through `tooling/repo.ts`, which gives none that is not on the list.
- `test:rust`, `test:ui` and `test:e2e` are shared between jobs: `ZETTEL_SHARD=1/3` runs the second third. More or fewer jobs
  are more or fewer numbers in `matrix.part`.
- The packages of the desktop app for a release are built by `desktop-release.yaml`, which the end of `ci.yaml` for `main` starts and which
  is always the file of `main`. Its job for macOS has Apple's secrets: `scripts/ci/desktop-release.sh verify` decides before it
  whether the commit is the one that made a release on `main`, with the gates of `main` passed, and changes nothing but the manifest
  and `CHANGELOG.md`, and nothing that a tag or a pull request
  brings may run before that.
- The packages of `ztl` for a release are built by `cli-release.yaml`, which starts in the same way, asks the same `verify` and has no secret.
  `ztl` is for Linux (built with musl, so that one file runs everywhere) and macOS; CI builds it on Linux alone.
- `retry.yaml` starts a run for `main` again if GitHub had no machine for a job and nothing else failed (`scripts/ci/retry-lost.sh`).
- `publish:*` tasks run in the job after `ci`, for `main` and for releases alone. What is published is built without the cache, and is
  the image that was tested. `mise run test:publish` tries it with a registry on this machine.
- No job of `ci.yaml` has a secret, and none but the one that publishes may write anything.
- A release is the merge of the pull request that release-please keeps (`release-please.yaml`, which has a secret in the environment `release`, as
  `desktop-release.yaml` has Apple's in the environment `signing`: each for `main` alone, and no job names both). It writes `CHANGELOG.md` and `.release-please-manifest.json`: never edit either. The version and the sections come
  from the commit subjects on `main`, by `release-please-config.json`, which is also where `pr:title` reads its types.

## Writing in a workspace

Copy `crates/db/src/tenancy/workspaces.rs`. A public function takes the caller's `Scope` and runs a
private `…_once` through `retry` (deadlocks). That one does, in this order:

1. `let mut tx = self.write_in(scope).await?` takes the lock on the workspace's row and reads the
   caller's role again. All writers of a workspace wait for each other there, so decide only from what
   you read after it, on `tx.conn()`. It refuses a token that can only read.
2. `tx.require(WorkspaceRole::Admin)?`. Compare with `acting_role()`, which takes an API token's scope
   into account. `shown_role()` is for answers only.
3. The statements, then `tx.audit(&WorkspaceAudit::…)`, then `tx.signal(WorkspaceSignal::…)`. If it makes
   something, `tx.tell_made(Made::…)`.
4. `tx.commit()`. It stores, and only then announces. Never announce by another way. What the function answers
   with, it has read before, on `tx.conn()`: a look after the commit fails when the database goes away at that
   moment, and a change that is stored would be told as failed.

Only `write/lasting.rs` sends a `COMMIT` that somebody is told of: it waits for the other machines of Postgres without a limit of its own. A step
of a worker goes through `in_time` (`steps.rs`), so that none waits for ever for a machine that is gone, and the first connection of a program
through `reach.rs`. What somebody has just changed, their own next search waits for (`search/own.rs`).

`Db::write(by)` is for accounts and sessions, outside any workspace. Only `LockedTx::join` adds a
membership. Take locks in this order: the workspace, then `users`.

**Whatever replaces something says what was there** (`was`), read in the same transaction and in the words of the request, so that it
can be sent back as it is: `tree/edit.rs` for a title, an icon and other names, `tree/was.rs` for a place. For a program it is also
in its line of `token_activity` (`note_swap`, `note_old_place`), which shows it only to whoever can open the page still, or how many pages there were (`tell_pages`). A route that takes `page_ids` calls `activity::name_pages` first: so the line says it also of what is refused. A text
that is replaced is a version of the page, and the answer names it (`undo_version_id`).

**A change of several things says which ones it refuses**: `all_or_none` (`crates/db/src/one_of_several.rs`) names all pages that
are refused, each with its reason, `DbError::about` a tag or the place, and the answer has the field that it is in. The change of
one page is the same code with one page in it, and its caller takes the name off with `about_the_only_one`. Every other writer
waits meanwhile, so whatever is asked about the pages is one statement for all of them. Which of several pages go along with
another one is asked in one place, `Nesting` in `crates/db/src/tree/several.rs`, and where they were in `tree/was.rs`.

**A change happens once** (`crates/db/src/once`). Whoever sends one names it with the header `Change-Key`, and the
transaction stores that name before anything else, so a request that arrives twice changes nothing the second time and is
told `already_done`. `Open::begin` asks every transaction in whose name it is (`By`): pass on the `Scope`, `SessionPrincipal` or
`InstanceAdmin` that you were given. For somebody who only has a link open it for `By::Holder` and call `tx.is_by(user)` once
you know the account. `Unnamed` says why there is nobody. `crates/db/tests/db/doors.rs` reads the sources and has a list of
each place that says so, or that changes something without a transaction: add yours with its reason. One request opens
one transaction that commits: a second one would be told that it is done.

## Adding a route

**The body of a request is flat**, so that a model, a flag of `ztl` and a person say it the same way. `crates/api/src/place.rs` is the
example: the wire type (`MovePage`) is a struct of plain fields that may be left out, and `TryFrom` makes of it the one
type that the database takes (`PageMove`, an enum for what excludes each other), which is on no wire. Fields that are wrong
together are a `WrongField`, with words that say what to do. The handler has one line, `PageMove::try_from(body)?`.
Two routes with the same fields share the wire type and have a `TryFrom` each, as moving a page and restoring one do.
A field that may be left out is an `Option` with `#[serde(default, skip_serializing_if = …)]`, `#[schema(nullable = false)]` and
`#[ts(optional)]`, or has a default and is read with `left_out`: `null` says the same as nothing. Where `null` has to say something the
field is required and read with `decided`, and `few_fields_have_a_null_that_says_something` has the list, which does not grow.
Clearing something is a word of its own: `icon: ""` (`IconOrNone`), `name: ""` (`VersionNameInput`), `level: "none"` (`GivenLevel`).
A name in a request that is not one thing here (a person, a tag) fails as `DbError::RefusedNamed` with a `Named` of its own, which has
the field and lists what the caller may see. What a tag's name means is said in one place, `KnownTags` in `crates/db/src/tags/by_name.rs`, for
whoever puts it on a page and for a search. What a comment says comes as `markdown` or `text`, and `CommentWords` (`crates/api/src/saying.rs`) is the one reading of
the two. A comment is read as `Reading::Remark`, with what it names already: other words on a link to that are refused (`OtherWords`), because they can be an older name. A model
gets the Markdown alone, by the type of the answer (`crates/tools/src/comments.rs`).
**Every answer that is a list is `{ items, next }`**, with whatever else it says beside those, and only `wire_list!` (`crates/api/src/parts.rs`) declares one.
One that comes `in parts` says there how many items a part has at most: its route has `PartOf<TheList>` among its `params` and reads
`Query<PartOf<TheList>>`, which is `after` (whatever `next` said, also where the newest comes first) and `limit`, with its bounds in the document. The database takes that
`PartOf`, asks for `part::limit(…)` rows and makes the part with `part::cut`. The cursor of a list of pages that goes by a time is made by `moment_cursor!`. A list that is `whole` is never cut in its statement, and has a `next` that is always `null`
(`NoNext`), so it can come in parts later. `zettel-ops` finds the lists (`crates/ops/src/read/lists.rs`), and `gen` names a route that answers with a bare
list or asks for the next part in another way, and one that is called `list_…` and answers with none. A thing that has a list in it, such as a group with its members, is no list.
**Names that the document does not have are refused** in every body and every query, by one walk over the document
(`crates/ops/src/known.rs`, asked by `http/known.rs` and by the tools). Only the routes that monitors and proxies ask take any query
(`meta::takes_any_query`). No type says `deny_unknown_fields`, and no handler reads JSON but
through `Body` or `PageText`. A field that is only still taken from an older program has `#[schema(deprecated)]`: no tool, no command and
no refusal tells anybody of it. The document loses that mark on a field whose type has a name of its own:
`no_longer_said` in `crates/api/src/token.rs` is how such a field keeps it.

**An answer about a page has all of it at the top**, `id` first, and so has every line that is a page. The fields are listed once, in `page_line!`
(`crates/api/src/tree.rs`), and `page_answer!` (`page.rs`) adds what an answer about one page has, such as `path` and `url`: declare a new answer with one
of the two, and make it with `as_page_line!` or `as_page_answer!`, which leave out nothing. No `flatten`. Where a page is, is said in the words of a request:
`parent_page_id`, or `space_id` for the top of a space, so that both can be sent to `move_pages` as they are. The space that it is in, however deep, is
`in_space_id`, and `detached` says that it is in something hidden. Only `PlaceNow::new` fills these four. `sort_key` is the order among siblings, because a
request means something else by `position`.
**A change answers with what there is now**, as the route that reads it does, and only what is gone is a 204: `gen` refuses another one for a route that a token
may call (`answers_a_change` in `crates/ops/src/rules.rs`).

1. Types in `crates/api`, then the handler with `#[utoipa::path]`, and one `routes!(…)` line in the
   `routes()` of its folder, with all methods of a path in one `routes!`. Path and method are read from
   the attribute; clippy bans `OpenApiRouter::route`.
   **Without the workspace** a program can send every address below one (`/api/pages/…`): `http/short.rs` writes it out before any route is looked for,
   by the first word after `/api/`, so no route outside of a workspace may begin with a word that one inside begins with (a test holds it).
2. `extensions(("x-audience" = json!("full_member")), ("x-token" = json!("read")))` says who may call:
   `public`, `session`, `instance_admin`, `workspace_maker` (whom `ZETTEL_NEW_WORKSPACES` lets make one),
   `member` (guests included), `full_member`, `workspace_admin`, `workspace_owner`; and the least token scope,
   or `none`. The code that enforces it is the extractor, and the sweep compares the two.
   Every method but GET also has `x-effect`: `read` (only a POST), `add`, `change`, `share` (somebody can see or do more
   or less than before) or `destroy`, the last of them that applies. `x-level` is the least level on the
   page or space, and `full` on a change takes the token scope `full`. `x-in-space` goes with
   `PageScoped`. A `POST` that only asks, such as a search, has the effect `read` and the gate
   `AnyMemberAsking`. The handler is called `<verb>_<object>`, and its comment begins with one sentence. Of a tool that every
   list has whole, a model reads that sentence and the paragraph after it: when to use it, an example, and what of the answer the next call
   takes. Conditions and errors come after that. What a field says of itself stands in place of what its type says, and an id says which tool
   gives it (`ids.rs`). The
   rules and the list of verbs are in `crates/ops/src/rules.rs`; `gen` names each one that a route breaks.
   A change below `/access` answers with `AccessChanged`, or `LevelSet` for one line of a list, or nothing, read before the commit: the caller may have
   lost what they changed.
3. Extractors, in this order, so that nobody learns more than they may (401, 404, 403, 400; a name in the query that the route
   does not have is refused before all of them, because the document tells everybody which there are):
   `State`; who calls: `Scoped<Gate>` in a workspace (gates in `auth/scoped.rs`), `CurrentSession`,
   `AsInstanceAdmin`, `AsWorkspaceMaker` or `MaybeSession`; then `PathParams`, `Query`, `Client`; and
   `Body` last. Use these instead of axum's own, whose errors are not typed.
4. `responses(…)`: the success, `Refusals` (or `PublicRefusals`), and each status of its own as
   `(status = 409, response = ApiError)`.
   **A 400 always names the part of the request that has to change**: `AppError::bad_request(field, message)`, and `.in_field(…)` for a `Refusal` of the
   database. Every request of a test is held to that. A token that does not go far enough is told so by `Authority::reaches`, with the scope that would do.
   What `/api/docs` shows is that document with a guide, the ways to sign in and examples (`crates/server/src/docs.rs`), without what is not built.
   A route that takes a file has a body of `application/octet-stream`, which is what lifts the limits on
   time and size for it, and counts the bytes itself. One that takes more JSON than 1 MiB has a layer with its
   limit in `routes()`.
5. One `Case` in `crates/server/tests/http/sweep/cases_*.rs`. The sweep calls every operation as
   everybody who must not get in. A route whose handler is not written fails as `AppError::Internal(NotBuilt.into())` and says
   so where it is declared, with `("x-not-built" = json!(true))` among its extensions. Such a route is offered to nobody: it is no
   tool, `ztl` has no command for it, and no word of the UI or the docs promises it. The sweep holds the mark to what the route
   does, both ways, so take it off when you write the handler.
   Before it succeeds, it is sent with one name too many, in the query and in the body, and has to be refused (`sweep/names.rs`), and when it
   succeeds, whatever it leaves out is sent as `null`.
   The case sends every query parameter that the document has (but for one that its route refuses beside another: `NOT_TOGETHER`), ends with the documented status, and a list
   in its answer has something in it. After `read` no row of any table has changed, and after `add` none
   that was there. The one thing that a `read` leaves behind is the line in the audit log which says that the address of a
   public link was shown again (`is_note_of_a_reading` in `sweep/effects.rs`). An answer with a secret in it is that of a POST, never of a GET:
   the rule for other sites holds every POST by itself, and a link that somebody follows asks for none. Every request of a test is compared with the document (`tests/http/described.rs`): the
   status, also of a refusal, and of a success the body, the names in the query and the fields of the answer.
   It asks for its answer plain, as gzip and as brotli in turn, as a browser does, and unpacks it (`Packing` in
   `tests/http/support.rs`): an answer that is a stream of its own has to stand a compression that reads it.
   Every change is sent twice with one `Change-Key` (`sweep/once.rs`): a route that does not answer `already_done` then
   needs a line in `NOT_TOLD` that says why. One that stores its name is also sent once while the database is lost
   with its `COMMIT` (`sweep/lost.rs`): a handler asks the database nothing after the function that writes.
   A route that only reads, a search by POST included, gets its rule in `tests/http/leaks/` if it brings a new
   kind of parameter, body or answer, and the test fails without one: random people read everything there, and may
   see only what they can open.
   The 403 for other sites, the 413, and `Change-Key` with its 409 are added to the document by `describe_layers`.
   An upload sends a `Change-Key` too. Its body is not read for that, only its length, so put whatever else tells two
   uploads apart, such as the name, into the query. Open the transaction of the change after the last byte has arrived: it
   takes the key, and a second upload that is `already_done` drops its bytes. One that comes before it, to take room,
   is opened with `scope.beforehand()`, or it would say "done" for what is lost.
   A file that its page shows at once is two commits: the file is a step before the change (`Upload::before_the_change`), with a name of its own
   that is made of that of the change, and the edit has the name of the change. So a repetition makes only what is missing, and if the edit is refused, the
   error names the file and its line (`AppError::NotShown`). `crates/server/src/files/put.rs` is the one place that does this. A file that the server
   fetches is a task (`files/coming.rs`): an equal request joins the one that is running, and stores its own name with `Db::made_as_well`. What shows a file is
   `file_line` and `file_block` in `zettel-doc`, and `markdown::{WithFiles, fill}` there puts files into a text that names them as `file:0`, and reads the result to see which of them it shows.
   Files that come with a text (`files` of `create_page` and `write_page`, one type: `SentFile`, and `NewFile` for what it means) go through `files/bring.rs` and
   `content/with_files.rs` alone. All of them are there before one is on a page: until then each is a `WaitsForPage` (`crates/db/src/files/ahead.rs`), which nobody sees
   and which goes if nobody asks for it any more. On a page that is there each is then a step (`Db::put_as_step`), and a page that is not made has them in the transaction that makes it.
   A file that has not come in time is `still_fetching`: nothing is written, and the same request waits for it. When a request has to be answered is `AnswerBy`: whoever waits for more
   than one thing takes the end of the waiting from there.
   How long a route may take is `how_long` in `crates/server/src/openapi.rs`.
6. If it takes a token, it is an MCP tool as well, unless it has `("x-mcp" = json!("off"))` because the tool of another route does it too: it asks this one as well, as `upload_file` asks
   `fetch_file` (`crates/tools/src/file.rs`), or it does the same and more, as `move_pages` for `move_page`. A test in `tools_tests.rs` has each of these with the tool that stands for it. `sweep/tools.rs` tries it with every wrong token. An answer with the text of a page or a file, or a search, goes in the
   lists in `crates/server/src/activity/reads.rs`.
   The server's own assistant (`Channel::Assistant`) asks for a person, with their session, and never about a space that is
   closed to it. Only the routes on its list answer it (`crates/server/src/http/assistant.rs`, and `tests/http/sweep/assistant.txt`,
   which `sweep/for_assistant.rs` compares with every route). One of them has `x-in-space` and the token scope `read`, changes
   no row of any table, whatever it finds, and tells the name and the account of nobody: `named!` and `account!` in
   `crates/db/src/access/level.rs` for what the database gives, `Scope::names_people` for the rest.
   An answer that says what was there before (`was`) says as well what the change made of it, as `expected_…`, and so does
   the line of the token (`was_…` and `became_…` in `token_activity`): nothing is put back over what somebody has written since.
7. `mise run gen`, and add a new type to the part of `web/src/api/types.ts` that has its first letter (`web/src/api/wire/`). A change also needs its line in
   `web/src/api/done-before.ts`, which says where its answer is once more (one about properties or a database in
   `done-before-databases.ts` and one about the assistant in `done-before-assistant.ts`, parts of that table). That shows how things are now: if a screen takes
   it for what it has sent, compare the two there, as for the title of a page.
8. `ztl` has the command now. The test `the_commands_are_the_ones_that_were_reviewed` writes the new list
   to a file: compare it, and copy it to `crates/cli/tests/commands.txt`.

**For a visitor with a public link** there are only the routes under `/api/shared/{secret}`. Their handlers take
`Visiting`, never a `Scope`, and what they ask the database begins with `visited_cte!` (`crates/db/src/public/shown.rs`), which
says what the link shows. What a visitor gets has types of its own (`crates/api/src/public.rs`): a new kind of block is
decided about in `crates/server/src/public/text.rs`. A new route for them is taught to `tests/http/leaks/visitors.rs`. A link
ends for good as soon as nobody with full access answers for it: a transaction that announces less access looks for such links when it commits
(`crates/db/src/public/ends.rs`), so nobody has to think of it, but the announcement has to be there. The link of somebody whom the sign-in provider has let go rests until they are back, and ends all the same if they lose full access meanwhile. Whatever puts a page that was there before
in a place calls `agree_to_publish`: only a person can say that anybody may read it from then on. Whoever can open a page is
told when a link begins to show it or stops, so that the mark on it is right without a reload: `agree_to_publish` and the end of a link say so
themselves, and anything else that changes what a link shows calls `tell_marks` (`crates/db/src/public/marks.rs`), always: a page has
several links, and nobody asks first what the others show, because one of them may be ending at that moment. A link whose time is over is taken away at that moment by
`run_public_links` (`crates/db/src/public/due.rs`), and never by a list, which only leaves out what is not good. Whatever ends links without the lock of the workspace, as the end of an
account does, has that worker look once more with the lock (`WriteTx::look_again_at_links`). A change to a link says only what somebody has changed, each beside what they saw there (`sayLinkChange` in
`web/src/api/link-change.ts`), and `take_in_hand` alone gives a link another keeper, with the line that names both.

**What a link shows is `PublicReach`**, one value and not two: with `page_below_and_values` also the columns and values of the databases that it shows. Ask
`has_below` and `has_values`, and in SQL `link.has_values`. What a visitor gets of those has types of its own (`crates/api/src/public_values.rs`), and every kind
of property is decided about in `crates/db/src/properties/visited.rs`. Which rows a view has is decided by the code for members (`rows/list.rs`) of what
`facts::visited` reads, which has nothing that the link does not show: no hidden page in a relation, nobody who made a row, no reader who is `me`. A list goes on after
the id of a row, never after a `RowPlace`, which says by what a row is sorted, and a group of a person has a key that stands for them (`Visitor::in_place_of`).
An admin of the workspace ends any link by its id (`end_public_link`) and can do nothing else with one of a page that they have no full access to.

**A page has several links, and the address of each is a secret that is kept.** A visitor is found by a hash of it. Beside the hash the server keeps
the address, sealed with `ZETTEL_SECRET_KEY` or, without that key, as it is (`KeptAddress`), so that a person with full access to the page, with a session, can copy it again: nobody else gets one, no token, no AI client and
not the assistant (`Scope::require_person` in the database, `FullMemberSession` at the route). Every statement that names the columns `address_sealed` and `address_plain` is in
`crates/db/src/public/address.rs`, and what is kept leaves `zettel-db` by `show_public_link_address`, for the one route that shows it (a POST with the effect `read`), which has the server open it inside of its transaction and writes
the audit line there if it opened (`AskedAddress`), and by `inspect_link_addresses`, for `zettel verify`. Only `Addresses` (`crates/server/src/public/address.rs`)
seals one and opens one. `crates/db/tests/db/public/sealed.rs` and `crates/server/src/address_exits_tests.rs` read the sources and have the list of each
file that names any of this: a new one is a decision. A list, an export, a search, a log line and an error have no address. What a link is to the person
who asks is an enum, never an `Option`: `PublicLinkAddress` (kept, or shown once: a link from before every address was kept), `ShownAddress`. The most links of one page is
`PublicLinkSettings::MAX_PER_PAGE`, counted under the lock of the workspace, and what a page shows to anybody is the most that any of its links shows
(`crates/db/src/public/shown.rs`).

## UI

- **Layers:** `lib` ← `ui`, `api` ← `editor` ← `features` ← `app` (eslint). Import through `@/`, inside a feature
  through `./`, and another feature only as `@/features/<name>`. Of the app, a feature may import only
  `session`, `sidebar-slot`, `topbar-slot` and `panel-slot`. A module imported only for its side effects is dropped
  from the build unless it is CSS.
- **What people write never runs in the app.** HTML goes to `ui/shown/html/frame.ts`, which hands it to
  the page `/sandbox/still`, where no script of a source runs; a drawing is shown as an `<img>`, and is made in a worker
  (`ui/shown/diagram/worker.ts`), the only place where the library that draws runs: a source can keep it busy for minutes.
  Where code is only read, a worker reads it too (`ui/shown/code/worker.ts`), and its answer is data, never markup. Both get
  their work through `ui/shown/worker/turns.ts`, the one door to a worker that does what a stranger's text asks for: one piece at
  a time, and a worker that takes too long is ended. Of its own pages the app
  frames that one and no other. Where blocks are only read (`features/blocks`: an older version, a visitor's page) both are
  shown by that same code (`ui/shown`), which only a text with such a block fetches. `docs/html-blocks.md` says it for people.
- **A formula** is read by a worker (`ui/shown/formula/worker.ts`), and the page gets elements of MathML as data: `allowed.ts` has the list of what one may be drawn with, and
  `library.test.ts` beside it draws every command of the library: whatever is left out is in `test/refused-in-formulas.ts`, with its reason.
  In a line it is the mark `math` on its source, which `editor/ui/formula/drawing.ts` stands in for while nobody is in it; on its own it is code in the language `math`.
- **What a person has folded** is never in the document: `flat/outlinePlugin.ts` hides what is below a closed toggle or heading, opens it for a caret, and `ui/pageFolds.ts` keeps
  both in this browser.
- **A frame of another site** is made in one place, `PlayerRoom` in `ui/shown/embed/Player.tsx`, after a press of its reader, and
  only at the address that `embedOf` (`api/embed-of.ts`) makes of a link: the browser's copy of `zettel_doc::embeds`, held to the server's
  examples (`embeds.json`). The editor (`EmbedBlock`) and a visitor's page (`features/blocks/cards.tsx`) both use that one. No address of a frame is typed or
  stored, a press is kept nowhere, and an older version has the link. A preview is a textBlock of the kind `link_preview`, an embed one of the kind `embed`: the line is
  the link, and `shownLink` (`OneLink::of` on the server) says when it is one. The picture of a preview is a file of this
  server. A page shows one such frame at a time (`Players` in `embed/players.ts`), for as long as its block is on the page
  (`onPage`): one that comes back is a card. A block that is moved across it does not move it (`embed/playing.ts`), because a frame that leaves the document for a moment starts over. Whatever gives the keyboard to a frame of ours calls `makeWay` first: a frame
  that takes the keyboard from another frame tells the page nothing. `docs/embeds.md` says it for people, with what the
  three engines do with such a frame.
- **Bodies:** where the app has its own idea of what a request says, one function in `web/src/api/` writes the body: `sayPlace`,
  `sayGrant` (`grant.ts`), `sayFilters` (`search.ts`). A value, an option or a property that takes the place of another one goes with the one that its
  person saw (`expected`): `Seen` (`seen.ts`) makes a request without it one that `tsc` refuses.
- **Places:** the tree thinks of a place as a parent and an order (`PagePlace`). Only `web/src/api/place.ts` makes a request
  of it, and it always says the parent, also beside another page: that one can be somewhere else before somebody says yes. The same file reads the
  place in an answer (`parentRefOf`) and says where a page will be (`placeIn`). There is one type for a page, `PageNode` as it comes over the wire: an answer about one
  page has the same fields and more, and `TreeStore.settle` keeps the fields of the tree alone (`nodeOf` in `page-node.ts`).
- **Requests:** `request("PATCH /api/…/{group_id}", { path, body }, signal)` from `@/api/request`, typed
  by the generated `ApiRoutes`. Query keys come from `@/api/keys`. Queries pass their `signal`. Each call of `request` is one
  change with a `Change-Key` of its own, but for the routes in `web/src/api/makes.ts`: while nobody knows what became of
  such a request, the same one goes out under the same key (`named-once.ts`). Whoever sends the same change again has to do
  so inside `client.ts`. What
  makes a thing with a secret uses `useRemake`.
- **Lists** are read through `web/src/api/list.ts`: `itemsOf` for one that is always whole, which `tsc` refuses for any other,
  `nextPart` and `joined` for `useInfiniteQuery`, `findInParts` and `allParts` for whoever goes through the parts. A mock answers with `listOf([…])`
  (`web/src/test/lists.ts`).
- **Errors:** `errorBehaviour` in `api/errors.ts` says who shows each code: `sign_in`, `toast`, `page`,
  or `inline`, which the form shows itself with `errorCode`, `errorMessage` and `error.body.field`. Put
  `meta: { handles: ["conflict"] }` on a mutation that explains a `toast` code itself.
- **Copies:** whatever makes a second piece of content in the editor, such as "Duplicate", makes it with `asCopy`
  (`web/src/editor/schema/copy.ts`): a copy has no comment on it, and each of its mentions is a new one. A paste or a drop goes through
  `asArrived` there: a mention keeps its id if the page does not have it any more, as after a cut, and is a new one otherwise.
  Dragged text is the same text only while it is still what is selected, and the clipboard gets no mark of a comment.
- **The view moves only for a change that asks for it** (`tr.scrollIntoView()`): `editor/ui/viewStays.ts` holds ProseMirror to that, which scrolls by itself when a text gets
  the focus from a press on a picture, and Safari, which goes to the caret whenever a text gets the focus back. What is read also stays when what is above it changes
  its size, or a panel opens beside it (`lib/keep-place.ts`). The focus is given through one of two doors, which say what becomes of the view: `focusText` (`editor/focusText.ts`) for
  the text of a page, and `focusStill` or `focusShown` (`lib/focus.ts`) for everything else, where `bringIntoView` and `leadThere` scroll. eslint refuses a bare `.focus()` or `scrollIntoView(…)`
  (`web/tooling/view-rule.js`). `web/e2e/view-stays.ts` presses each kind of thing on a long page in all three engines, and `view-stays-deeds.ts` does there what
  somebody does while the caret is out of sight, also in a random order (`ZETTEL_SEED` repeats one): a new thing to press, menu, panel or field is one line there.
  Until somebody has been in a text its selection is in front of the first block, where no letter can be: `editor/ui/text/firstPlace.ts` says where the caret is for
  whoever comes in by the keyboard alone, and `web/e2e/first-place.ts` tries it with each thing that a page can begin with.
- **Text goes where its neighbours go.** Yjs cannot move text: an Enter, a join, a page link in a line and a program delete it and write
  it again. What somebody types into it meanwhile follows the letters that it was typed beside: `leftBehind.ts` and
  `beside.ts` in `web/src/editor/collab`, and the caret by the same (`caretKeeper.ts`). Whatever is about some letters of the page and
  writes nothing, as the comment that is being written, follows the letters themselves (`lettersIn` and `placeOfLetters` in `followed.ts`), and never
  looks for what they say. What it knows more than the guard of where text went (`rewritten.ts`) is for that alone: a wrong match there costs no text. On the server a paragraph becomes another one only if
  they say the same (`crates/doc/src/blocks/likeness.rs`, for blocks and for rows). The mix `sentences` of the editor's fuzz tests, and
  `crates/doc/tests/blocks/in_their_place.rs`, look at _where_ a text is, not only whether it is there.
- **Similar pages** in the quick switcher are its last rows (`NearPages` in `features/switcher/near.ts`): they are asked for by a request of their own once everything else is there and the
  typing has rested, so they move no row, and Enter opens none by itself. `web/e2e/search-order.spec.ts` holds it.
- **What the switcher shows does not outlive the right to it.** A page need not be in the tree for that: a row of a database is in none. `lostWith` (`features/search/losses.ts`) says for every
  event which pages can be lost, and whatever keeps hits hears it (`heard`): similar pages go at once, and what was found by words keeps its places until the server has said it anew.
- **Comments on words:** the text and the comments beside it tell each other of threads and marked words by one object, `TextComments`
  (`web/src/editor/ui/comments/talk.ts`), which `usePageComments` makes and nothing else. The text stores the mark and asks `lookOf` how the
  words of a thread look: a highlight is a decoration of one thread that the server has listed for this person. What only draws over the
  text is a file of its own (`drawnLater`), because the file of the editor is at its cap. What somebody typed for a comment is kept by
  `web/src/api/comment-drafts.ts` with its page and its thread, so that it can be shown when they are gone (`features/comments/lost.tsx`,
  `kept.tsx`); the test beside it lists who may drop one. A thread in an address stands behind the `#` (`threadHash`). `docs/comments.md` says it for people.
- **The editor's first file** has a cap, and what answers a key, a paste or a drop is in it; what only draws is fetched when there is
  nothing else to do (`editor/ui/lazy.ts`). A menu that opens while typing has its names from the start, and its signs from
  `format/formatParts.ts`. Tables and the simple marks are our own (`schema/table.ts`, `schema/simpleMarks.ts`), because Tiptap's bring
  Markdown and column widths along.
- **The first load** has a cap as well (`web/scripts/bundle-size.ts`), and it lists by name every file that a screen needs. A small
  module or an icon that most screens load goes in `screensShare`, `formsShare` or `pagesShare` of `web/vite.config.ts`, or it is a file and a request of its own.
  The router's memory of scrolling is not in the build: `web/src/app/scroll-to-top.ts` stands in for it.
- **Help with a text** is in the editor (`editor/ui/help`, a file of its own that the first help fetches), which knows only `TextHelp`: `features/text-help` asks the server.
  A suggestion is on the page only after a press, as the step `help`. **After Replace the page is what was before the marked letters, exactly the suggestion, and what was
  behind them**: `plan.ts` decides the final blocks first, and `apply.ts` changes the page from the end to the beginning. `replaced.test.ts` holds it with what `Masked::changed` really
  gives (`text-help.json` of `gen`). `line.ts` changes a line word by word (`pieces.ts`), and a table by its rows, so that a word that stays is the same
  letters; what changes its place is built from what it was (`rebuilt`). It belongs to the letters that were marked (`followed.ts`), and only `focus.ts` moves the keyboard: never from the page.
- **The assistant** (`features/assistant`) is loaded when somebody opens it first. An answer is `AiBlock`s, drawn by `answer.tsx` as characters: nothing there makes a
  link, a picture or a frame of what a model wrote, but links to the pages that the server names. The shell has one panel (`PanelSlot`): of several the last one asked for is shown.
- **Databases** (`features/databases`, `docs/tables.md` for people): `rows/store.ts` reads the rows of a view part by part and **asks one question at a time**, so that each
  answer is newer than what is there; a row that has changed is asked about with the last one that has been read, which tells whether it belongs above. `rows/shown.ts` keeps the row that
  the person is in, or one that is being made or dragged, where it is (`Fixed`), whatever the server says of its place. `desk.ts` is the one way to change a row:
  it sends, says it to every list, and keeps the `was` for undo (`steps.ts`; many changes as one are a `Group`), in the order in which the person did it and not in that of the answers
  (`History.now`). `rows.property.test.tsx` moves rows, writes and takes back while answers are on their way.
  **A value that somebody writes is stored, on its way, or kept and shown**, and one class decides which: `ValueWrites` (`features/properties/writes.ts`), for a cell and for a value under the
  title of a page. It is sent with what it may replace, never without: "Use mine" says what the person was shown. A change that failed is carried on in the next one of its cell (`held.ts`),
  one without an answer is looked at before it goes again, and each cell has a draft for each tab (`cell-drafts.ts`), which another tab takes over once that one is gone
  (`left-behind.ts`, by a lock). What is typed over a value that is not stored yet stands beside it (`cells.ts`). An editor speaks to it by `useCellEditing` alone, saves only what was touched,
  and says when it is gone from the screen (`onGone`): whoever takes a field away keeps its text so. `writes.property.test.ts` holds the class to that with random tabs, answers and other people, and
  `table.property.test.tsx` the table: a new way to write a value, or to change a table under somebody's hands, gets its event there. `VITE_ROUNDS` runs more of them.
  What the app writes as text it reads back as the same value: a number only by `numbers.ts`, which is tried in many languages.
  What a request says is in `web/src/api/{values,rows,views}.ts`.
  Filters and order are the person's own (`OwnSetup`) until they are saved. What only a database looks like is in `databases.css`, which comes with its code: a class of
  Tailwind that nothing else has is in what every first page loads. Tests play `DatabaseServer` (`web/src/test/databases/server.ts`).
- **A database in the text of a page** is the block `databaseBlock`, which has the id of a page and perhaps of a view, and never a row or a name. The editor makes a place for it
  (`editor/ui/rows/places.ts`) and nothing else; `features/page/text-databases.tsx` draws the one `DatabaseView` there, by portals, so the session, the tree and the panel are
  those of the page. `InText` (`features/databases/context.ts`) is all that differs there: the first rows alone (`table/few.ts`), a view for each place, and a way to all of them. A second one on the
  page is usual: no fixed `id`, every drag says whose it is, and a `Desk` that is on the screen is held (`Living.hold`), or opening one would end the writes of another.
  What is pressed in such a block is no step of the text (`OWN_KEYS`). All of its code is in one file that the first database fetches (`features/page/database-parts.ts`).
  A view that is copied or imported is called by `view_in` (`crates/doc/src/blocks/copy.rs`), for the database and for each text that shows it: so neither has to ask the other.
- **Leaving:** a dialog with something that is shown once (`SecretDialog`) holds back whoever leaves its screen, and asks
  (`useBlocker`). An address that the app rewrites by itself for the screen that stays, as when it follows the title of a
  page, is nobody leaving: it navigates with `ignoreBlocker: true`.
- **What a person has sent outlives its screen.** A comment is in the `outbox` (`features/comments/outbox.ts`) from the press until the server
  has it: a panel that closes and another page take nothing from it, and the tab counts it as unsaved work (`holdWork`). Whoever
  sees no field of it is told in a toast. Requests about one thing go one after the other, by the `scope` of the mutation.
- **The quick note** (`features/capture`, `/capture`) is shown without the shell, and loads nothing of the editor or of another feature:
  eslint refuses the import, and `web/scripts/bundle-size.ts` has its cap. Only `lib/desktop.ts` names what the desktop app puts into the
  window (`zettelDesktop`). Whatever opens a page in a tab of its own, or a link, asks `lib/windows.ts` (`openTab`, `openLink`):
  the app has no tabs (`hasTabs`), and a player has no popups there.
- **Per person:** `useMe` and `useWorkspace` from `@/app/session`. Keep small values with
  `writeStored` and register a store in memory with `onErase`: both are emptied on sign-out. What somebody types is kept until the
  server has it, by `lib/drafts.ts` alone, and in a form by `useFormDraft` (`lib/form-draft.ts`), but never a secret.
- **Tests:** `mockApi({ "GET /api/session": () => signedIn() })` and `renderApp("/w/family")`; a request
  without a handler fails the test. `apiFailure("slug_taken")`, `testId("PageId", 3)`, `mockSockets()`. The app's
  router for a test comes from `renderApp` or `appRouterAt` (`web/src/test/render-app.tsx`): what a route catches
  fails the test (`test/route-errors.ts`) unless the test takes it with `takeRouteErrors()`.
- **Browser tests:** `web/e2e/<name>.spec.ts`; each file gets a server and an empty database of its own.
  `claim`, `signIn`, `newPerson` in `support/app.ts`, `expectAccessible` in `support/axe.ts`. After
  `build:image`, `bash scripts/ci/e2e.sh <name>` runs one file. A skipped test fails the run.
  `row`, `rows`, `join` and `makePage` are in `support/pages.ts`. A file `web/e2e/<name>.seed` fills the server
  first. A new screen needs an entry in `support/screens.ts`, for the accessibility run.
- Run `oxfmt` from the root (`mise run fmt`): elsewhere it does not see `.prettierignore` and rewrites
  the generated files.

## Principles

- **Ratchets only tighten.** Never raise a cap. Never add an exception entry to get a red gate
  through. Bring the code under the cap instead: split the file, extract a function, or move code
  to a sibling module. When a frozen number improves, lower it in the same commit, because slack
  fails the gate. Complexity is measured by arborist (tree-sitter, SonarSource cognitive
  complexity), not clippy. There is a cap per function, a
  cap on the **sum** per file, and a cap on lines per file. A file over the file cap needs code moved
  to another module; a helper in the same file does not help. `docs/ratchets.md` has the numbers,
  the details and, for both languages, the list of practices the tooling enforces.
- **Strong types.** Model states with enums and newtypes, not strings and bools. The workspace
  lints deny `unwrap`/`expect`/`panic!` outside tests, and everywhere wildcard enum arms, integer
  `as` casts that can lose data (use `try_from`), `map_err(|_| …)`, `unreachable!` and `todo!`.
  `dbg!` and `print*!` are for tests only (write to `std::io::stdout()` explicitly). Do not add
  `#[allow]` to silence a lint. Fix the code.
- **As async as possible, never at the cost of correctness.** Before the answer: permission checks,
  validation, the transaction with its audit line, and ending sessions and sockets when access is taken
  away. The rows of an inbox are written in the transaction of their comment too: the order of their ids and the
  share of one writer count on its lock, and only `inbox_changed` follows the commit. Everything else (indexing,
  clean-up) is tracked background work that can be
  repeated and has a stored marker, so a crash delays it and never loses it. Never block a runtime
  thread: hashing and parsing go to `spawn_blocking` behind a semaphore. Never hold a database
  connection while waiting for something else. Independent reads run together (`try_join!`), and one
  query beats several. A queue is bounded and says what happens when it is full. The UI shows a change
  at once and undoes it visibly if the server refuses, but says "saved" only after the commit.
- **No detached tasks, no unbounded channels.** Spawn into a `JoinSet` or a `TaskTracker` that
  shutdown waits for, and give every channel a capacity. `clippy.toml` bans the rest.
- **Codegen is one-way.** Change the Rust types in `crates/api`, run `mise run gen`, and commit the
  output. Never hand-edit `api/openapi.json`, `web/src/api/generated/**` or
  `web/src/editor/contract/generated/**`; `check:gen` fails on any drift. A limit that the UI has to know is in
  `WIRE_LIMITS`, and in `web/src/api/limits.ts` (`assistant-limits.ts` for the assistant), which `tsc` compares with it.
- **ts-rs is the only source of wire types.** Every type that crosses the HTTP boundary (bodies,
  errors, and everything they contain) lives in `crates/api`, derives serde + `ToSchema` + `TS`,
  and is reachable from `zettel_api::export_typescript`. `crates/server/tests/wire_types.rs` fails
  if the OpenAPI schemas and the ts-rs exports differ in either direction; a type no route mentions
  goes in `components(schemas(..))` in `crates/server/src/openapi.rs`. The UI imports wire types only from
  `web/src/api/types.ts` (eslint forbids importing `generated/` or one of its parts in `wire/` elsewhere;
  `types.test.ts` fails if a generated type is missing from them) and never declares API JSON shapes itself. Branch on
  generated unions exhaustively (`Record<HealthStatus, …>`, `satisfies Record<ApiErrorCode, …>`) so
  a new Rust variant breaks `tsc`. Configure ts-rs with attributes and `Config`, never by editing
  its output, and keep `i64`/`u64` off the wire (they become `bigint`).
- **Ids and text are newtypes.** In `crates/api`: `wire_id! { PageId }` (`ids.rs`; make one with
  `generate()`), `wire_name!` for a short name, `wire_text!` for text with rules of its own, `wire_bytes!` for
  bytes that only the server reads, and
  `wire_secret!` for a secret, which `Debug` hides and only `expose()` reads. They validate when they are
  read, so a handler checks nothing twice. DTO fields carry no `#[ts]` or `#[schema]` overrides. A field that is left out reads as `null`; where `null` gives something up, it
  has to be said: `decided` in `body.rs`. Register an
  id in `WireIds` in `web/src/api/boundary.ts`. In the UI an id is a branded string: it comes from a
  response, or from a URL through `parseId("PageId", raw)`; link tokens and workspace addresses
  through `parseText("InviteToken", raw)`.
- **The UI reaches the server through `web/src/api/` only**, and in there only `client.ts` uses the
  network. `boundary.ts` is the only module that may use a type assertion other than `as const`.
  eslint ignores comments that change its rules.
- **Errors are typed.** Handlers fail with `AppError`, which becomes a `zettel_server::ApiError` and
  renders `ApiErrorBody` (`{ code, message, field }`, `code` an `ApiErrorCode` enum, `field` the part of
  the request to change) with the status the code maps to. A wrong method, an unknown path under `/api`
  and a body over 1 MiB are typed the same way. No database text reaches a client: a constraint that client input can violate gets
  a variant and a fixed message in `zettel_db::Constraint`, looked up by table and constraint name.
  Any other database error is a logged 500 (or 503 when the database is unreachable).
  Add a code in `crates/api`, its status in `crates/server/src/error.rs`, and what the UI does with it in
  `web/src/api/errors.ts` (and the mock's table in `web/src/test/error-statuses.ts`); document failing routes with
  `(status = 4xx, response = ApiError)`, never with `body = ApiErrorBody` (a test checks this).
- **The icon has one drawing**, `web/src/lib/app-icon/drawing.ts`, without colours of its own. `AppIcon` draws it in
  the app with the tokens of the theme. `mise run gen:icons` writes every picture file from it in the light theme
  (`web/scripts/icons/files.ts` lists them: the browser's, the ones in `crates/` for the API's documentation and for
  MCP clients), and `bash scripts/dev/social.sh` the picture for shared links. Never edit one of those files;
  `web/tooling/icons.test.ts` fails when one is not what the drawing makes.
- **Pins move together.** rust, node, pnpm, Playwright and Postgres are each pinned in several files
  (see `ratchet:pins`). Change every copy in one commit. Another value that has to be written down
  twice gets a test that compares the copies.
- Task bodies run under POSIX `sh`, not bash. Anything longer goes in a bash script under
  `scripts/` that the task calls (`lint:shell` shellchecks them).

## Names

Crates are `zettel-*` (Rust paths `zettel_*`), the server binary is `zettel`, the UI package is
`zettel-web`, and the local image is `zettel:dev`. The project's own environment variables start
with `ZETTEL_` (`ZETTEL_BIND`, `ZETTEL_PUBLIC_URL`, `ZETTEL_TRUSTED_PROXIES`, `ZETTEL_IMAGE`,
`ZETTEL_API_URL`, `ZETTEL_TEST_DATABASE_URL`); `DATABASE_URL` and `RUST_LOG` keep their conventional
names.
