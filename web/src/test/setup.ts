import "@testing-library/jest-dom/vitest";

import { cleanup, configure } from "@testing-library/react";
import { afterEach, beforeEach, expect, vi } from "vitest";

import { signInPrompt } from "../app/sign-in-prompt";
import { dismissToast } from "../ui/Toast";
import { takeUnmockedCalls } from "./api-mock";
import { installDom, resetDom } from "./dom";
import { mockSockets } from "./socket-mock";

installDom();

// How long `findBy…` and `waitFor` wait. They end as soon as what they wait for is there, so a generous
// limit costs passing tests nothing. A screen's code is fetched when it is first shown, so the first
// test of a file takes much longer than the rest, and longer still on a busy machine.
configure({ asyncUtilTimeout: 10_000 });

beforeEach(() => {
  // Every screen of a workspace listens on its socket. No test reaches a real server: the socket
  // stays silent, unless the test plays the server with `mockSockets()` of its own.
  mockSockets();
});

afterEach(() => {
  cleanup();
  resetDom();
  // Both live outside React, so they would still be open in the next test.
  signInPrompt.close();
  dismissToast();
  window.localStorage.clear();
  window.sessionStorage.clear();
  delete document.documentElement.dataset["theme"];
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  // The code under test may have swallowed the error, so it is raised here once more.
  expect(takeUnmockedCalls(), "requests without a handler in mockApi()").toEqual([]);
});
