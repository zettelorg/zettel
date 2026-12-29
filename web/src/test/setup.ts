import "@testing-library/jest-dom/vitest";

import { cleanup, configure } from "@testing-library/react";
import { afterEach, beforeEach, expect, vi } from "vitest";

import { signInPrompt } from "../app/sign-in-prompt";
import { dismissToast } from "../ui/Toast";
import { runErasers } from "../lib/erasers";
import { allFetched } from "../lib/fetched-code";
import {
  installServer,
  requestsSoFar,
  startServer,
  stopServer,
  takeUnmockedCalls,
} from "./api-mock";
import { installDom, resetDom } from "./dom";
import { clearTimers, pause, restTimers, runEndings, watchTimers } from "./rest";
import { mockSockets } from "./socket-mock";

installDom();

// A test has no workers. The diagrams of every test are drawn by the worker's own code, in the
// thread of the test, and so is the code of a text that is only read.
vi.mock("../ui/shown/diagram/spawn", () => import("./drawer"));
vi.mock("../ui/shown/code/spawn", () => import("./code-reader"));

// How long `findBy…` and `waitFor` wait. They end as soon as what they wait for is there, so a generous
// limit costs passing tests nothing. A screen's code is fetched when it is first shown, so the first
// test of a file takes much longer than the rest: 11 s on a runner of CI that has other jobs too.
// So never let one run out to show that something is not there: ask with `queryBy…`.
configure({ asyncUtilTimeout: 25_000 });

installServer();
watchTimers();

beforeEach(() => {
  restTimers(false);
  startServer();
  // Every screen of a workspace listens on its socket. No test reaches a real server: the socket
  // stays silent, unless the test plays the server with `mockSockets()` of its own.
  mockSockets();
});

/** No request for this long, three times in a row, and the code of a test has come to rest. */
const QUIET_MS = 2;

/**
 * Waits until the code of the test that has ended asks nothing more. Its server refuses everything
 * by now, so each chain of requests ends at its next link; this is the time that takes.
 */
async function comeToRest(): Promise<void> {
  let quiet = 0;
  for (let turn = 0; quiet < 3 && turn < 200; turn += 1) {
    const before = requestsSoFar();
    await pause(QUIET_MS);
    quiet = requestsSoFar() === before ? quiet + 1 : 0;
  }
}

/**
 * A test ends only when what it started is at rest: its screens are gone, its server answers
 * nothing more, its caches and sockets are closed, the code that it has asked for is there, its
 * code asks nothing more, and no timer of its is left. Only then is the next test, or the end of
 * the file, safe from it.
 */
afterEach(async () => {
  // A clock that a test faked would hold up everything below.
  vi.useRealTimers();
  cleanup();
  stopServer();
  await runEndings();
  await runErasers().catch(() => undefined);
  // The code of a screen that was asked for and is not there yet. It goes on when it arrives, and
  // after the last test of a file that would be when the page is gone.
  await allFetched();
  await comeToRest();
  restTimers(true);
  clearTimers();
  resetDom();
  // Both live outside React, so they would still be open in the next test.
  signInPrompt.signedIn();
  dismissToast();
  window.localStorage.clear();
  window.sessionStorage.clear();
  delete document.documentElement.dataset["theme"];
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  // The code under test may have swallowed the error, so it is raised here once more.
  expect(takeUnmockedCalls(), "requests without a handler in mockApi()").toEqual([]);
});
