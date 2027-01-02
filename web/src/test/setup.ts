import "@testing-library/jest-dom/vitest";
// What draws the toasts is a file that the app fetches when it starts. Here it is at hand before
// the first test, so that a test which says that no toast came is not just early.
import "../ui/Toasts";

import { cleanup, configure } from "@testing-library/react";
import { afterEach, beforeEach, expect, vi } from "vitest";

import { signInPrompt } from "../app/sign-in-prompt";
import { dismissToast } from "../ui/Toast";
import { runErasers } from "../lib/erasers";
import { allFetched } from "../lib/fetched-code";
import { installServer, startServer, stopServer, takeUnmockedCalls } from "./api-mock";
import { installDom, resetDom } from "./dom";
import { askNothingMore, clearTimers, restTimers, runEndings, watchTimers } from "./rest";
import { takeRouteErrors } from "./route-errors";
import { mockSockets } from "./socket-mock";

installDom();

// A test has no workers. The diagrams of every test are drawn by the worker's own code, in the
// thread of the test, and so is the code of a text that is only read.
vi.mock("../ui/shown/diagram/spawn", () => import("./drawer"));
vi.mock("../ui/shown/code/spawn", () => import("./code-reader"));
vi.mock("../ui/shown/formula/spawn", () => import("./formulas"));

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
  await askNothingMore();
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
  // The code under test may have swallowed the error, so it is raised here once more. Both are taken
  // before either is looked at: what stays would be found by the next test.
  const [unmocked, thrown] = [takeUnmockedCalls(), takeRouteErrors()];
  expect(unmocked, "requests without a handler in mockApi()").toEqual([]);
  expect(thrown, "what a screen threw and its route caught, which no test took").toEqual([]);
});
