import "@testing-library/jest-dom/vitest";

import { cleanup, configure } from "@testing-library/react";
import { afterEach, expect, vi } from "vitest";

import { signInPrompt } from "../app/sign-in-prompt";
import { dismissToast } from "../ui/Toast";
import { takeUnmockedCalls } from "./api-mock";
import { installDom, resetDom } from "./dom";

installDom();

// How long `findBy…` and `waitFor` wait. A screen's code is fetched when it is first shown, so the
// first test of a file takes several times as long as the rest, and longer still while every
// other file starts at the same moment. The default of one second was not always enough.
configure({ asyncUtilTimeout: 3000 });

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
