import { afterEach, expect, it, vi } from "vitest";

import { stopInBrowser } from "./leave";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("tells the app that nobody waits without going anywhere: the page may hold what is not saved", () => {
  const open = vi.spyOn(window, "open").mockReturnValue(null);
  const [assign, replace] = [vi.fn(), vi.fn()];
  vi.stubGlobal("location", { assign, replace });

  stopInBrowser();
  expect(open).toHaveBeenCalledExactlyOnceWith("/app-sign-in/stop");
  expect(assign).not.toHaveBeenCalled();
  expect(replace).not.toHaveBeenCalled();
});
