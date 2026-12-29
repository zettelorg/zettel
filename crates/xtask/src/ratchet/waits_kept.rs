//! The fixed waits that test code has, for `ratchet waits`.

use super::frozen::Frozen;

/// Waits that stay. Each is here because the real passing of time is what is tested and nothing else can
/// stand in for it, or because it is the one helper that looks again after a pause, or because no test waits
/// there at all although a timer is set. The reason says what it buys, and what it would cost to remove it.
pub(super) const ALLOWED: &[Frozen] = &[
    Frozen {
        key: "crates/test-support/src/until.rs",
        value: 3,
        reason: "the one helper that looks again: a moment of 2 ms between two looks, with and without a runtime, and `passes`, which only runs on a clock that a test has stopped. Without it every thing waited for needs an event of its own",
    },
    Frozen {
        key: "crates/test-support/src/door.rs",
        value: 1,
        reason: "the door looks every 10 ms whether it is open, inside Postgres. A lock would be shorter, but a server's lock_timeout ends that wait, and plpgsql has nothing else to wait with",
    },
    Frozen {
        key: "web/src/test/rest.ts",
        value: 2,
        reason: "no test waits here: the watch of timers hands each timer of the code under test on to the system, to end it later",
    },
    Frozen {
        key: "web/src/test/turns.ts",
        value: 1,
        reason: "no test waits here: a timer of some length that the code under test sets is handed on to the system",
    },
    Frozen {
        key: "web/src/test/rest.test.ts",
        value: 7,
        reason: "no test waits for these: they are the timers that the tests of the timer watch leave behind, to see that they are ended",
    },
];

/// Waits that have not been turned into a wait for the thing itself yet. Nothing is added here: take a file
/// out when it has none left, and lower its number in the commit that removes one. The reason says what the
/// wait is, and after the colon what could stand in for it.
pub(super) const OWED: &[Frozen] = &[
    Frozen {
        key: "crates/cli/tests/cli/export.rs",
        value: 1,
        reason: "looks every 10 ms for the new file beside a program that runs: `until` in a select with the program",
    },
    Frozen {
        key: "crates/cli/tests/cli/mcp.rs",
        value: 1,
        reason: "100 ms to see that nothing more is printed: wait for the program to end and read all of its output",
    },
    Frozen {
        key: "crates/cli/tests/cli/places.rs",
        value: 1,
        reason: "1.5 s to see that a second ztl still waits for the lock of the file: nothing says that it waits",
    },
    Frozen {
        key: "crates/cli/tests/cli/support.rs",
        value: 1,
        reason: "looks every 5 ms whether the program in the terminal has ended, with a deadline: `wait_until`",
    },
    Frozen {
        key: "crates/db/src/body/save_tests.rs",
        value: 2,
        reason: "a trigger that takes 0.5 s for a connection that goes silent meanwhile, which the door can hold; and a ping 300 ms into forty openings that wait, which nothing counts",
    },
    Frozen {
        key: "crates/db/src/body/writer_tests.rs",
        value: 2,
        reason: "a right to write that is held for 400 ms as a save holds it, and eight saves that begin 50 ms apart so that one always holds it: a door for each would name the order",
    },
    Frozen {
        key: "crates/db/src/write_tests.rs",
        value: 1,
        reason: "a COMMIT that takes 4 s, longer than the limit of a statement: the door holds one as well, if the limit of the test is short",
    },
    Frozen {
        key: "crates/db/tests/db/body/full_disk.rs",
        value: 1,
        reason: "asks again every 0.5 s while the disk is full, with a deadline: `until`",
    },
    Frozen {
        key: "crates/db/tests/db/body/storm/case.rs",
        value: 6,
        reason: "the storm: saves, cuts, kills and a takeover at moments that a case names in milliseconds. A case prints itself and runs again alone, but the moments are slept for",
    },
    Frozen {
        key: "crates/db/tests/db/body/storm/work.rs",
        value: 1,
        reason: "a reader of the storm holds what it read for a pause from the case",
    },
    Frozen {
        key: "crates/db/tests/db/removal.rs",
        value: 1,
        reason: "a trigger makes every step of a removal 0.1 s longer, so that a second one overlaps: the door can hold the step",
    },
    Frozen {
        key: "crates/db/tests/db/tenancy/activity.rs",
        value: 1,
        reason: "300 ms to see that nothing more is counted: close the handle that counts, and look then",
    },
    Frozen {
        key: "crates/e2e/src/wire.rs",
        value: 1,
        reason: "the slow network of the proxy between a test and the server: every message waits as long as the fault says",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/content/breaking.rs",
        value: 2,
        reason: "the pace of a program between its tries, and a kill of the server at a moment from the round: the round gives the length of the sleep, and not the moment",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/content/history.rs",
        value: 1,
        reason: "kills the server 0 to 20 ms into a restore: the gate of the imports, on the statement of the restore, would name the moment",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/content/mod.rs",
        value: 1,
        reason: "a program that thinks before it tries again, another time each try: the pace is made up, and a count of tries would do",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/content/programs.rs",
        value: 1,
        reason: "waits the seconds that a rate limit names in Retry-After: real time, unless the limit can be set to less",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/deleting.rs",
        value: 1,
        reason: "a measurement, and no gate: somebody types for 15 s while a workspace is deleted",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/files/slow.rs",
        value: 1,
        reason: "a reader that takes 15 ms for each piece of a download: the pace on a real socket is what the server has to stand",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/imports/beside.rs",
        value: 1,
        reason: "the pace of somebody who makes a page every 50 ms beside an import: a number of pages would do",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/imports/breaks.rs",
        value: 2,
        reason: "how long the line to Postgres is cut, 200 and 300 ms: wait for the server to say that the database is away",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/imports/gate.rs",
        value: 1,
        reason: "the gate looks every 50 ms whether it is open, inside Postgres: it can call the door of zettel-test-support",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/imports/killed.rs",
        value: 2,
        reason: "kills the server at a moment from the round, and 60 ms of import before the next SIGTERM: the gate names such moments",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/imports/people.rs",
        value: 1,
        reason: "200 ms so that whoever deletes waits for the step under way: `until_waiting` on the database of the stage",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/memory.rs",
        value: 4,
        reason: "tabs that are held unread for 6 s, the pace of people at a small server, and a new try 200 ms after a refusal",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/previews.rs",
        value: 1,
        reason: "kills the server 0 to 54 ms after a paste, by the round: a gate on the row of the preview would name the moment",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/stopping.rs",
        value: 2,
        reason: "two blocks that hold a lock and look every 10 ms for a row that lets them go: the door",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/typing/measure.rs",
        value: 1,
        reason: "a measurement, and no gate: the pace of somebody who types",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/typing/mod.rs",
        value: 2,
        reason: "kills the server or Postgres 200 to 600 ms into typing, by the round: the round gives the length of the sleep, and not the moment",
    },
    Frozen {
        key: "crates/e2e/tests/journeys/writing/writer.rs",
        value: 2,
        reason: "asks for the versions again after 50 ms while there are none, and up to 6 ms from the round before what happens to the server",
    },
    Frozen {
        key: "crates/fetch-mock/src/lib.rs",
        value: 2,
        reason: "a site and a name server that are slow by as much as a test says: the tests of zettel-fetch run them on a stopped clock",
    },
    Frozen {
        key: "crates/index/src/damage_tests.rs",
        value: 2,
        reason: "a disk on which every step of joining files takes 20 ms, and 200 ms to see that no step follows: the fake disk can count its steps and hold one",
    },
    Frozen {
        key: "crates/mcp/src/serve_tests.rs",
        value: 2,
        reason: "a handler that takes 200 ms, and 300 ms to see that it did not go on: a handler that the test holds, and its end",
    },
    Frozen {
        key: "crates/oidc-mock/src/endpoints.rs",
        value: 1,
        reason: "a provider that answers as late as a test says, as a process of its own: a door of its own would let a test hold the answer",
    },
    Frozen {
        key: "crates/oidc/src/cache.rs",
        value: 1,
        reason: "a reading that takes a second of a stopped clock: `passes`, once the crate has zettel-test-support for its tests",
    },
    Frozen {
        key: "crates/oidc/src/http_tests.rs",
        value: 1,
        reason: "a pipe that gives the certificates after 2 s of real time, on a thread: a channel that the test answers on",
    },
    Frozen {
        key: "crates/server/src/cleanup.rs",
        value: 1,
        reason: "half of the first pause of the cleaner, to see that nothing is removed before it: a stopped clock, if the database were not asked meanwhile",
    },
    Frozen {
        key: "crates/server/src/collab/tests/sockets/access.rs",
        value: 3,
        reason: "a block that holds a table and looks every 10 ms, which the door can do; the pace of somebody who types, and a change of access 40 ms into it",
    },
    Frozen {
        key: "crates/server/src/collab/tests/sockets/crowds.rs",
        value: 2,
        reason: "comes again 20 and 100 ms after the server has refused a tab: the answer of the server could say when",
    },
    Frozen {
        key: "crates/server/src/collab/tests/sockets/fairness.rs",
        value: 1,
        reason: "a block that holds the lock of a workspace and looks every 10 ms for a setting: the door",
    },
    Frozen {
        key: "crates/server/src/collab/tests/sockets/greedy.rs",
        value: 4,
        reason: "0.5 s until all slow tabs wait, 300 ms to see that no third reader comes, and 7 s that are longer than others would wait: the rooms could count who waits",
    },
    Frozen {
        key: "crates/server/src/collab/tests/sockets/import.rs",
        value: 1,
        reason: "asks the import again every 20 ms and starts it when it is ready: `until_some` around the status",
    },
    Frozen {
        key: "crates/server/src/collab/tests/sockets/joining.rs",
        value: 2,
        reason: "the pace of somebody who types every 5 ms, and 1 s until the others have read the log: the fake store knows when it was read",
    },
    Frozen {
        key: "crates/server/src/collab/tests/sockets/slow.rs",
        value: 1,
        reason: "a store that refuses for 2 s of real time before the test lets it store again: the number of refusals would name the moment",
    },
    Frozen {
        key: "crates/server/src/collab/tests/store.rs",
        value: 3,
        reason: "the fake store: a read, a save and a log that take as long as a test says, on a stopped clock in most tests",
    },
    Frozen {
        key: "crates/server/src/collab/watch/tests.rs",
        value: 1,
        reason: "asks for the next round again after 5 ms when it is not due: on the clock of the test this is `passes`",
    },
    Frozen {
        key: "crates/server/src/events/socket_tests/ends.rs",
        value: 3,
        reason: "100 ms for a socket to begin to ask the database, 500 ms for it to have looked at its session once, and 1 s in which a client answers no ping",
    },
    Frozen {
        key: "crates/server/src/events/socket_tests/mod.rs",
        value: 1,
        reason: "a block that holds a table and looks every 10 ms for a group called done: the door",
    },
    Frozen {
        key: "crates/server/src/events/socket_tests/slow.rs",
        value: 2,
        reason: "100 ms for a socket to begin to ask the database, and 300 ms to see that no more of them ask: nothing says that a socket has heard an announcement",
    },
    Frozen {
        key: "crates/server/src/events/socket_tests/stalled.rs",
        value: 3,
        reason: "100 and 50 ms for a socket to hear an announcement while it waits, and 300 ms that are longer than anybody waits for a socket: the same lack",
    },
    Frozen {
        key: "crates/server/src/http/callers_tests.rs",
        value: 2,
        reason: "100 ms to see that nobody else reaches the handler, and 300 ms after which no request has an answer: the turns could say who waits",
    },
    Frozen {
        key: "crates/server/src/imports/run_tests.rs",
        value: 1,
        reason: "a block looks every 5 ms for the reader that waits for its lock, and lets it go then: `until_waiting` beside the lock",
    },
    Frozen {
        key: "crates/server/src/serve_tests.rs",
        value: 8,
        reason: "a server on a real socket with clients that are silent, slow or do not read, for longer than its limits: the limits are short for the test, and the time is real",
    },
    Frozen {
        key: "crates/server/tests/http/content/assistant.rs",
        value: 1,
        reason: "at rest when no row has changed for 0.5 s: `App::apart` and `settled` wait for what is written after an answer",
    },
    Frozen {
        key: "crates/server/tests/http/content/history.rs",
        value: 1,
        reason: "60 ms between two restores of somebody who restores again and again: the pace is made up",
    },
    Frozen {
        key: "crates/server/tests/http/http_rules/once.rs",
        value: 4,
        reason: "statements that hold a row for 1 s and 1.5 s, and requests 200 and 300 ms into them: the door, and `until_waiting`",
    },
    Frozen {
        key: "crates/server/tests/http/http_rules/time_limit.rs",
        value: 3,
        reason: "a statement that locks an account for 2 s, a request 300 ms into it, and 300 ms to see that the change does not come later",
    },
    Frozen {
        key: "crates/server/tests/http/imports/running.rs",
        value: 1,
        reason: "a block looks every 5 ms for the reader that waits for its lock: `until_waiting` beside the lock",
    },
    Frozen {
        key: "crates/server/tests/http/mcp/activity.rs",
        value: 3,
        reason: "a block that holds a lock and looks every 10 ms, 100 ms for a line that may come last, and 0.5 s to see that nothing was done: `App::apart` and `settled`",
    },
    Frozen {
        key: "crates/server/tests/http/search/mod.rs",
        value: 1,
        reason: "looks every 25 ms with a deadline of its own, which is longer than `patience` on this machine: `until`, once that is seen to be enough",
    },
    Frozen {
        key: "crates/server/tests/http/sso/logout.rs",
        value: 4,
        reason: "0.4 s into a request for a token that the provider answers after 1 s: a provider that the test holds would name the moment",
    },
    Frozen {
        key: "crates/test-support/src/container.rs",
        value: 1,
        reason: "the watcher of the container looks now and then whether nextest has ended: it could wait for the process",
    },
    Frozen {
        key: "crates/test-support/src/own_postgres.rs",
        value: 1,
        reason: "connects again every 50 ms until Postgres is back, with a deadline of its own: `until`",
    },
    Frozen {
        key: "web/e2e/blocks-html-walls.ts",
        value: 2,
        reason: "300 and 500 ms after a frame was drawn, to see that the script of a block did nothing: nothing happens when it is kept out",
    },
    Frozen {
        key: "web/e2e/blocks-typing.spec.ts",
        value: 2,
        reason: "somebody who stops typing for some hundred ms: `page.clock` could let that time pass",
    },
    Frozen {
        key: "web/e2e/coedit-trouble.spec.ts",
        value: 3,
        reason: "holds the line 250 ms into a word, closes the socket 100 ms later and mends the line after 250 ms more: the proxy could count frames",
    },
    Frozen {
        key: "web/e2e/public-links-html.spec.ts",
        value: 1,
        reason: "300 ms after a frame was drawn, to see that the script of a block did nothing on a public page",
    },
    Frozen {
        key: "web/e2e/search-rules.spec.ts",
        value: 1,
        reason: "0.6 s past what the server tells every page after two changes: nothing on the screen shows that an event was heard",
    },
    Frozen {
        key: "web/e2e/sign-out.spec.ts",
        value: 1,
        reason: "0.5 s after the late answer has passed the proxy, to see that the browser stays signed in",
    },
    Frozen {
        key: "web/e2e/support/search.ts",
        value: 1,
        reason: "a search that is answered as late as a test says: `door()` beside it holds an answer until the test opens it",
    },
    Frozen {
        key: "web/e2e/support/slow-proxy.ts",
        value: 1,
        reason: "the slow line between browser and server: an answer passes after the time a test says, or when the test lets it",
    },
    Frozen {
        key: "web/e2e/tags.spec.ts",
        value: 2,
        reason: "a second press of a key counts only a moment after the first: `page.clock` could let that moment pass",
    },
    Frozen {
        key: "web/src/app/session-tabs.test.ts",
        value: 3,
        reason: "20 and 100 ms for a message between two tabs to arrive: a channel delivers in order, so a mark sent after it could say so",
    },
    Frozen {
        key: "web/src/app/shell/page-intent.test.tsx",
        value: 3,
        reason: "how long a pointer rests on a row before the page is fetched: fake timers",
    },
    Frozen {
        key: "web/src/app/sign-in-again.test.ts",
        value: 7,
        reason: "20 and 50 ms for a message between two tabs to arrive, and the time after which a tab counts as having stayed",
    },
    Frozen {
        key: "web/src/app/sign-out-note.test.ts",
        value: 1,
        reason: "20 ms, as long as a message between two tabs takes to arrive",
    },
    Frozen {
        key: "web/src/app/tabs.test.ts",
        value: 2,
        reason: "20 ms for a message between two tabs to arrive, and the time after which a mark is taken away",
    },
    Frozen {
        key: "web/src/editor/session/testing/fake-server.ts",
        value: 1,
        reason: "the fake server of the editor rests 10 ms longer than the browser collects changes before it sends them: fake timers",
    },
    Frozen {
        key: "web/src/editor/session/testing/fake-site.ts",
        value: 1,
        reason: "the fake site of the editor rests 10 ms longer than the browser collects changes before it sends them: fake timers",
    },
    Frozen {
        key: "web/src/features/page/body.test.tsx",
        value: 1,
        reason: "1.3 s, longer than the address waits for a title to rest: fake timers",
    },
    Frozen {
        key: "web/src/features/page/page.test.tsx",
        value: 1,
        reason: "0.4 s, longer than a title waits before it is saved: fake timers",
    },
    Frozen {
        key: "web/src/features/page/unseen.test.tsx",
        value: 3,
        reason: "0.5 s, longer than a title waits before it is saved: fake timers",
    },
    Frozen {
        key: "web/src/features/switcher/switcher-search.test.tsx",
        value: 2,
        reason: "150 ms, longer than the moment after which a question is sent: fake timers",
    },
    Frozen {
        key: "web/src/features/tree/tree-details.test.tsx",
        value: 1,
        reason: "0.7 s, longer than the tree keeps typed letters in mind: fake timers",
    },
    Frozen {
        key: "web/src/lib/fetched-code.test.ts",
        value: 1,
        reason: "a module that takes a while to arrive: a promise that the test resolves",
    },
    Frozen {
        key: "web/src/test/rest.test.ts",
        value: 1,
        reason: "longer than a timer that a test left behind, to see that it never runs: the watch could say that it holds none",
    },
    Frozen {
        key: "web/src/test/rest.ts",
        value: 1,
        reason: "`pause`, the moment of real time that the tests above call: it goes with the last of them",
    },
    Frozen {
        key: "web/src/test/setup.ts",
        value: 1,
        reason: "between two tests, until nothing was asked for 2 ms three times: turns of the event loop, as `settle` counts them",
    },
    Frozen {
        key: "web/src/ui/Palette.test.tsx",
        value: 1,
        reason: "150 ms: Enter counts again a moment after a composition has ended: fake timers",
    },
    Frozen {
        key: "web/tooling/title-index.test.ts",
        value: 1,
        reason: "5 ms for a worker to answer and the page to send its next part: the fake worker could say that it has answered",
    },
];
