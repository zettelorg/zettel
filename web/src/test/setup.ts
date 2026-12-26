import "@testing-library/jest-dom/vitest";

import { cleanup } from "@testing-library/react";
import { afterEach, expect, vi } from "vitest";

import { takeUnmockedCalls } from "./api-mock";
import { installDom, resetDom } from "./dom";

installDom();

afterEach(() => {
  cleanup();
  resetDom();
  window.localStorage.clear();
  window.sessionStorage.clear();
  delete document.documentElement.dataset["theme"];
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  // The code under test may have swallowed the error, so it is raised here once more.
  expect(takeUnmockedCalls(), "requests without a handler in mockApi()").toEqual([]);
});
