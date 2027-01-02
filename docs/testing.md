# What is tested where

Every feature is tested on four levels. Each of them finds what the ones before it cannot.

| Level        | What it finds                                                                            | Where                                                                | Run it                                                  |
| ------------ | ---------------------------------------------------------------------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------- |
| **Unit**     | a rule that is wrong: every case of it, with tables and property tests                   | next to the code (`src/`), and `web/src/**/*.test.ts(x)`             | `mise run test:rust`, `test:ui`                         |
| **Parts**    | SQL that does something else, a route that lets somebody in, an answer nobody wrote down | `crates/db/tests/db`, `crates/server/tests/http`, `crates/cli/tests` | `mise run test:rust`                                    |
| **Journeys** | programs that do not work together, or do not survive what happens to them               | `crates/e2e/tests/journeys`                                          | `mise run test:rust:e2e`                                |
| **Browser**  | what a person cannot do, or cannot see                                                   | `web/e2e`, against the container image                               | `mise run test:e2e`; one: `bash scripts/ci/e2e.sh tree` |

`mise run test:rust` runs the first three. One test of Rust:

```sh
mise x -- cargo nextest run -p zettel-e2e -E 'test(pages::)'
```

## What belongs on which

- **A rule goes on the lowest level that can show it.** Who may do what is a table in a unit test and the sweep over all
  routes, not twenty journeys.
- **A unit test needs no database**, no clock and no network.
- **Parts:** a function of `zettel-db` against real Postgres, and a route in the process of the test, with everything
  that a test could want to look at. `CLAUDE.md` says what a new route needs.
- **A journey starts the real programs** and knows of them only what a client knows: the types on the wire
  (`zettel-api`), the document, and what is printed. It is the place for what only a process has: starting and stopping,
  its settings, being killed, a second one, a network that breaks, Postgres going away, a database of an older version.
- **A browser test** is one thing that a person does, and what somebody else sees of it.

Two rules hold on all levels. See each test fail without what it protects before you trust it. And wait for something to
happen, never for some time to pass ([How a test waits](#how-a-test-waits)). There are no skipped tests, [but for one kind](#the-model-behind-search-by-meaning), and no second
try.

## How a test waits

A test that sleeps hopes that the time is enough. On a busy machine it is not, and the test fails now and then. On a quick
one it is far too much, and the test passes although what it looks for would still have come. So a test waits for the
thing itself, and `mise run ratchet:waits` counts every fixed wait that is left ([ratchets](ratchets.md#ratchetwaits)).

- **For something to happen:** `until("the index is ready", async || …)` and its kin `until_seen`, `until_equal`,
  `until_some` and `until_found` (`zettel-test-support`, also as `zettel_e2e::until`). They look again every few
  milliseconds and give up after `patience()`, which is the one deadline of all of them: half a minute here, two and a
  half where the machine is shared (`NEXTEST_PROFILE=ci`, or `CI`). A failure says what was waited for and what was
  seen last. A test without a runtime has `wait_until`. In the browser it is a locator, `expect.poll` or `waitFor`.
- **For somebody to wait:** `TestDb::until_waiting(2)` returns when two connections wait for a lock, so "the second
  writer waits behind the first" is a fact and not a hope.
- **In the middle of something:** the moment has a name. `TestDb::shut_door()` and a trigger that calls
  `wait_at_door()` hold a statement or a `COMMIT` exactly there, `until_at_door(1)` says that it has arrived, and
  `open_door()` lets it go on. The door is a lock that only the test holds, so nobody looks again and again, and
  whoever waits at it is not among those that `until_waiting` counts. A journey has the gate of
  `journeys/imports/gate.rs`, and a browser test a route that it holds until it opens it (`door()` in
  `web/e2e/support/search.ts`). A fake has a door as well, and counts who has come to it: the provider of single
  sign-on keeps an answer that is `Trouble::Held` until `let_go()`, and the store of the collab tests a save
  (`Fate::Held`), and whoever reads or gets a part of the log (`Door::Shut`). A fake that is only slow is slow on a
  stopped clock.
- **For time itself:** a test that is about a time limit stops the clock (`start_paused`) and lets it pass with
  `passes(…)`, which refuses a clock that runs. What is stored with a time is put into the past in the database.
  In vitest `holdClock()` gives the test the clock of the page before the code under test starts to wait, and
  `passes(ms)` puts it forward and lets what that sets off come to rest. That clock also goes by itself, so the rest
  of the app is as ever. A rule that reads the time of an event gets events with a time that the test wrote.
- **For nothing to happen:** look only once what would have brought the thing has come to rest. In vitest that is
  `settle()`: it waits for code that is being fetched, and then lets the event loop turn until no request was made or
  answered, nothing was drawn and no timer of no length waits, twelve turns in a row. It follows a chain of those
  however long it is, and fails if they never end. It does not follow a timer of some length: for that, fake the
  clock. In Rust, wait for what would have come after the thing, such as the end of the task that would have done it.
  Or count everybody who could still bring it: the tests of the server read how many have a turn and how many wait
  for one, and whether every socket has taken what was announced (`heard`). When all who were sent are in those
  numbers, nobody else comes. Such a number is read at the moment that the test is about, and not once before it,
  while it can still rise. And it has to count what its name says: `Line::others` counts a line that somebody only
  keeps as well, so a test that reads it also sees none while nobody asks.
  Then break the code once and see the test fail: a look that comes too early is green for ever.
- **For a place:** a browser test that presses the mouse on a handle first waits, by name, for whatever still moves
  that handle, such as a block that has yet to say how high it is. Then it brings the pointer there with `hover()`,
  which waits until the handle stands still and is what the pointer meets (`pull` and `dragBlock` in
  `web/e2e/blocks-page.ts`). A place that was read a moment earlier is where the handle was. The browser tests ask for
  less motion, and the app gives a transition no time at all then, so what has changed is measured as it stays.

A test whose subject is real time, such as a pause that the operating system must see, keeps its wait. It is in
`ALLOWED` in `crates/xtask/src/ratchet/waits_kept.rs` with what it buys. `OWED` in that file is what has not been turned
into one of the above yet: take an entry out when you touch its test.

## Journeys

`crates/e2e` starts `zettel`, `ztl` and a sign-in provider (`crates/oidc-mock`) as processes, each test with a database of
its own. The setup script `programs` builds them first, so no test runs an old one. What a test started is killed when it
ends, also when it panics, and a test that failed shows the server's log.

```rust
let stage = Stage::new().await?;                         // a database with people and pages, and a server on it
let owner = stage.member(&stage.world.a.owner)?;         // somebody at a browser
let mut socket = owner.listen().await?;                  // with the page open
let page = owner.write_page(stage.pages.team.top(), "Soup").await?;
owner.call("trash_page", &[&page]).done().await?;        // any route, by its operation id
stage.end().await                                        // it stops cleanly, and the page tree is sound
```

- **`Person` and `Member`** call routes by their operation id. A refusal is a value: `refused(answer)?` is its code.
- **`shell()`** is a home folder for `ztl`.
- **`Assistant`** is an AI client, made of the protocol's own SDK, directly at the server or by way of `ztl mcp`. Its
  answer is `Told`: done, refused, or nothing, which is never the same as refused.
- **`Wire`** stands between two programs. It cuts connections, delays them, or loses exactly one answer or one `COMMIT`.
- **`Tap`** stands before the server and knows requests. It breaks the connection of the one that is meant, at one exact
  `Moment`, and writes down how often each came: `journeys/once.rs` counts with it that nobody sends a change
  twice but `ztl`, and `journeys/sent_again.rs` sends it again, as `ztl` and a browser do by themselves, and counts that it is made once.
- **`OwnPostgres`** is a Postgres that a test kills and starts again. It writes to its disk like a real one, and needs
  Docker even if `ZETTEL_TEST_DATABASE_URL` is set.
- **`Writer`** (`tests/journeys/writing/`) changes pages at random and keeps a book of what was answered. Whatever
  happens to the server meanwhile, `compare` finds a change that was answered and is gone, or is there in part. Two of the
  five let an AI assistant do it (`by_assistant.rs`).
- **`Settings`** is the environment of a server. `settings.rs` gives the server every wrong value that [configuration.md](configuration.md) shows, and
  compares what it says with what is written there, word for word.

**A new feature adds** a journey if there is a new way in, such as another protocol, or something new that is stored. For
the second, also teach `Writer` to change it (`Change`, and a line for it in `PICTURE`), so that it is written while the
server is killed.

**More rounds.** Some faults show once in a hundred times. This kills the server 500 times instead of 12, and repeats the
others of that kind as often:

```sh
ZETTEL_E2E_ROUNDS=500 mise run test:rust:e2e
```

Each round writes its number before it begins, so a journey that fails shows the round it was in, and
`ZETTEL_E2E_ROUND=7` runs that one alone. A round does not kill the server after some time, but at a statement: the gate
of `journeys/imports/gate.rs` holds the server at the statement that the round counts to, the test waits until it is
there, and kills it there.

**A small server.** `memory.rs` has a few accounts take all that they can while others write. Every run does that for some
seconds. For longer, with up to 40 such accounts, and a server that the system kills when it takes more than 1 GiB:

```sh
ZETTEL_MEMORY_SECONDS=300 mise run test:memory
```

## The database of the tests

`mise run test:rust` needs Docker and nothing else that you set up:

1. nextest runs a **setup script** (`[scripts.setup.postgres]` in `.config/nextest.toml`, the `nextest-postgres` binary in
   `crates/test-support`) once for each run, before the first test that needs a database. It starts one container with Postgres, makes and migrates the
   database `zettel_template`, and gives the tests its address in `ZETTEL_TEST_DATABASE_URL`.
2. Each test calls `TestDb::new()`, which copies the template in about 5 ms. `db.close().await` drops the copy again. Tests never
   share rows.
3. The container is removed when nextest exits, however it does. nextest cannot run anything at its end, so a process of its own
   watches it. `crates/test-support/src/container.rs` says why it is made like that.

Plain `cargo test` does not run setup scripts, so these tests fail there with a message that says so.

**Another Postgres.** The docker daemon may be a remote one (`DOCKER_HOST`, with TLS), as long as the ports that it publishes can be reached on that host.
Or set `ZETTEL_TEST_DATABASE_URL` to the address of any Postgres, for a superuser, such as
`postgres://postgres:postgres@postgres:5432/postgres`: the tests make databases there, and one has Postgres tell how it does each statement, which
it does for nobody else. Turn its `autovacuum` off, as it is in the container: how much a statement reads would depend on when Postgres last cleared away and counted. No container is started then, and only the template is made anew. Two runs
must not share one such server at the same time.

If a container is ever left behind, because the machine crashed or its watcher was killed, this removes it:

```sh
docker rm -f $(docker ps -aq --filter label=zettel.test-support=nextest-postgres)
```

**A new statement for a reader.** Whatever `crates/db` asks with `as_reader`, `as_person`, `as_assistant_of` or `as_visitor` is also asked in
`crates/db/tests/db/plans/asked.rs`, or in `parts.rs` beside it if the answer comes in parts. The test there has a workspace with 9,000 pages, and
fails for a line of the sources that it never comes by. It compares three things:

- **The work** with a plan for the values of a statement and with the one plan for all values that a server uses. The second must not be far more.
- **A later part** of a list with the first one. It must not be more work.
- **The rows** of a statement that names the access lists that it asks about (`readable_cte!(among …)`) with those that it gives when it asks about all
  of them. They differ if a list is not named, and then somebody would miss a page that they can read. For this, ask for a page where that list counts.

## The model behind search by meaning

The tests of `crates/embed` read texts with the real model, and compare the numbers with those of the official implementation in Python. The model has 230 MB and is not in
the repository:

```sh
mise run fetch:model
```

`mise run test:meaning` gets it if it is missing, and runs them. It is a gate, and in CI a job of its own. In `mise run test:rust` **these tests test nothing without the
model**, and it says so in a line that begins with `SKIPPED`: the one exception to the rule that there are no skipped tests, for whoever works on something else. If `ZETTEL_MEANING_MODEL` names a folder, the model has to be there, and the tests fail if it is not. All
other tests of that crate, and those of `crates/meaning`, need no file. Whoever only needs _a_ model for a test takes `MockModel` from `crates/embed-mock`.

**What searches find with it** is held by `crates/search-eval/tests/meaning/`, in the same task: 100 held-out queries about made-up pages and 20 that no page is about, with
similar pages and by words alone. `meaning.tsv` beside it has the numbers, which only get better. [Its README](../crates/search-eval/README.md#meaning) says more, and that nothing is fitted to them.

### How near is near, for any model

Each model has cosines of its own: what is near for one is far for another. So `crates/meaning/src/ruler` has 39 made-up pages and 102 questions, and a model that somebody wants to use reads them once. From where on a page is near is then as far
above the questions that no page answers as it is for the model of the server, in their standard deviations, or as far on the way to the right pages, whichever is lower. Only English questions decide.

**This rule was chosen after seeing the 100 questions of the table below.** So the numbers say how it does for these models, and are no proof for one that nobody has tried. That is why
a model is tried before it is used, and why the page shows what it found. The threshold of the model of the server, .43, is older, and was not chosen with these pages.

The first three columns are of 100 questions about other made-up pages, with what is found by words as well, and of 19 questions that none of them answers. "Right" means that the page is among those that are shown. Words alone find 75.

| Model                | Threshold | Right of 100 | Nonsense of 19 | Ruler: right of 31 | Ruler: wrong in other languages, of 14 |
| -------------------- | --------- | ------------ | -------------- | ------------------ | -------------------------------------- |
| of the server        | .430      | 90           | 6              | 14                 | 0                                      |
| embeddinggemma       | .357      | 95           | 1              | 19                 | 0                                      |
| mxbai-embed-large    | .568      | 92           | 6              | 26                 | 11                                     |
| qwen3-embedding:0.6b | .399      | 89           | 2              | 21                 | 2                                      |
| bge-m3               | .538      | 86           | 1              | 13                 | 0                                      |
| nomic-embed-text     | .642      | 84           | 1              | 14                 | 5                                      |

With a model whose name says nothing, eight ways to put words in front of a text, or none, are tried with the same questions. One of eight is always a little better by chance, so words are taken only if they find two right pages more than none do.

On 128 questions of an older set they found 83 to 113, and the model of the server 108. For 30 new questions without an answer they showed a page 1 to 8 times, and that one 4 times.

`test:meaning` holds the numbers of this rule to the real model. Everything else about a model of somebody else is tested with `crates/ai-mock`, whose model knows which words go together: it can be exchanged, cut texts off, hang at one of them or be away.
What is stored of several models is tried with random choices and kills in `crates/server/src/meaning/chaos_tests.rs`.

`scripts/dev/meaning-reference.py` writes the numbers of the official implementation that the tests of `crates/embed` compare with, for another revision of the model or with a text more. It does not measure the table above. Its first lines say how to start it.

## A backup

`scripts/ci/restore-drill.sh` (`mise run test:restore`) does what [install.md](install.md) and [backup.md](backup.md) tell people to do, with
`compose.yaml`, the scripts for people in `scripts/` and the container image. Somebody types in a browser (`web/e2e/drill/`) while the backup
is made, and goes on after it. The drill also has backups that are cut off, damaged, old or of the wrong server, and a restore that
fails: each time what was good has to be left as it was. At the end a backup is compared with the database, every row of every table. The scripts of the Kubernetes examples run there too, on the same files. It takes
a minute once the images are there. **Whoever changes a command in those two files looks for it in the drill as well.**

## The desktop app

`desktop/` has the same levels, in small:

- **Unit** (`mise run test:desktop`): every rule about a page that the app does not trust, as a table: what the bridge takes, which address is
  the server's, where a window may go, what a page may ask for, who sent a message, which files the app serves to itself.
  `desktop/tooling/` shows each rule of eslint failing on an example, and compares what is packaged with what the app says of itself.
- **The app, driven** (`mise run test:desktop:app`, `desktop/e2e/`): Playwright starts the app as it is built and plays a server
  for it (`support/stand-in.ts`): the screen that chooses a server, the bridge for the page of that server and for nobody else, a link
  to another place, a link to a file, a sign-in at a provider, one in the browser of the system, which is the test itself, and a certificate
  that nobody trusts.
- **The app on a server** (`mise run test:desktop:server`, `desktop/e2e/server/`): the same app against the container image, for what the
  app and the server have agreed on and neither can try alone. A note is typed and saved in the window of quick capture, the window is
  gone, and the note is a page of the server. And somebody signs in to the app at a provider that takes only a passkey
  (`support/passkey-provider.ts`), in a Chromium that the test opens beside the app. Its device for the passkey is a virtual one, and no
  passkey of a real device, a phone or a password manager is tested anywhere.
- **The package** (`mise run build:desktop`, `desktop/scripts/smoke.ts`): nothing can drive a packaged app, because the switches
  that would let a program do so are off in it. So the test installs the package, starts it, and looks from outside: the switches in
  the program are what `fuses.ts` says, a stand-in server reports what its page saw, and a proxy writes down whom the app asked,
  which is the server and nobody else.

Whatever starts the app opens windows, shows an icon in the tray and takes a key. On Linux that happens in a container with a screen
in memory, so it needs Docker and touches nothing of the desktop of whoever runs it. On macOS and Windows it runs in CI.

## Upgrades

`crates/e2e/shipped/` has the checksum of every migration that has shipped, and for the schema of each release the data
of a small server. The tests in `upgrade.rs` fail when such a migration is edited. They start the server of today on
each data file, and on a database as each migration leaves it, and its people find what they had: the text of a page
and its history, a file, a tag, comments, a public link, an import, the preview of a link, the assistant with a key that
still opens, somebody who came through a sign-in provider, a page that was recovered, and words that the old server was
about to put back when it was killed. The public link is one from before addresses were kept: it opens its page, its
row says that its address cannot be copied, and a test of its own gives it a new one, which is kept. From 0.3.0 on there is
also an address that was kept, an inbox, a conversation with the assistant, a rule that an admin made in the browser, and
somebody who came by the list of the provider (`upgrade/since_0_3.rs`). From 0.3.1 on there are
also comments on words, of which some are not on the page any more, a page that came with an own export, and an address of a
public link that is stored as it is, because the server had no key then (`upgrade/since_0_3_1.rs`). From 0.3.2 on
there are also a database with what was taken out of it, an answer of the assistant, somebody who was told of a mention in a page, a note
from a folder, what the model behind search by meaning made of each page, and a second secret key
(`upgrade/since_0_3_2.rs`). From 0.3.3 on an admin has chosen a model of their own, which has read the pages in the place of the one of the server (`upgrade/since_0_3_3.rs`). The release after that leaves
a page with the rows of a database, formulas, the list of its headings, a video and a sound, a public link that shows values, what a
deleted account has left, and an import from Notion whose report says what it is about (`upgrade/after_0_3_3.rs`). Then they go on: an import that
waited is made, an admin takes over what the deleted account left, and whoever is mentioned from now on is told, but nobody of what was there before (`upgrade/going_on.rs`).

**What a release owes this test.** Once a release is out, and before the next migration is merged:

```sh
bash scripts/dev/ship-migrations.sh release
```

It needs Docker, gets [the model](#the-model-behind-search-by-meaning) if it is not there, and takes a few minutes. It writes the checksums of all migrations to `migrations.sha384`, and a data
file with the name of the last migration, which the program in the published image of the release has written. Give that file a variant of `Shipped` in `upgrade/small.rs`, the last of them:
`Shipped::Next` is that variant if there is one, and gets the name of the release, its file and its line in `from_each!` in `upgrade.rs`, which makes its test. Then
run the tests of upgrades (`mise run test:rust:e2e`), and commit the list, the file and the variant together. From then
on those migrations cannot change, and that file is never made again or edited: it is what a server of that release
left. A release without a new migration needs no new file and no new variant: the script finds that the newest
migration has shipped, checks the list, and leaves the data as it is.

**The API of the release** is kept by the same command, as `crates/e2e/shipped/openapi.json`: the document of the tag that
`.release-please-manifest.json` names. `crates/ops/tests/since_release` compares it with the one of today. A route, a parameter, a field, a
variant or a word that is gone, one that has to be sent now, and a value of another type would break what people have written for that release,
so the test fails for each that is not in `accepted.rs` there, with the reason why it has to go. What can stay a while is marked as `deprecated`
instead: it works as before, no AI assistant is shown it, and `ztl` says so in its help. After a release that list is empty again.

The checksums and the name of the data file come from the migrations of the checkout, so the checkout has to have the schema of the release. If a migration has
landed since, run the script in a checkout of the release's tag and bring `crates/e2e/shipped/` over.

**Where the data comes from.** `crates/e2e/src/bin/shipped-data/` starts the real server with the people and pages of
the fixtures, and they use it through its routes as people do. So the rows are those that the server writes. A few
things no route can do, and SQL does them, each with its reason beside it: damage on the disk (`text.rs`), and in
`rest.rs` a session that lasts for years, a public link with a secret that the test knows and so with no address
that the server keeps (a second link of the page has one), the bytes of a file that is gone, and an account that is halfway connected to a provider. The server is killed at the end, a moment after
somebody deleted words unseen, because only then are they still noted.

- The words that the program writes and the test looks for are in `crates/e2e/src/shipped.rs`, the key that seals the
  provider's key (`SECRET_KEY`) among them: both sides start the server with it. Add to that file and never change a
  line of it, since the data files that exist have the old words.
- **A new table.** When a data file is made, every table has to have rows: the test names those that have none. Have
  somebody use the new feature in `shipped-data`, and add a check to `upgrade/there.rs` that reads it back through a
  route. The check names the new variant of `Shipped`, and so does the title of a new page in `TITLES`: the older files
  never get those rows, and are not asked for them. Until the release is out the variant is `Shipped::Next`, which has no file, so no check of it
  runs: try them with a file of `ship-migrations.sh data`, and do not commit that one. A check has to fail on a server without those rows: try it once
  with the variant of the file before.
- **A table that no server of the release writes** goes into `NEVER_WRITTEN` in `upgrade/small.rs`, with the variant of its
  file and the reason. The test fails on a listed table that has rows after all. When a later release begins to write
  there, its file gets no entry, and the entries of the older files stay: those never get rows.
- `ship-migrations.sh data` writes only the data file anew, for a migration that has not shipped yet. It fills the server of the checkout, and not that of a published image.
