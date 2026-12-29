import { afterEach, describe, expect, it, vi } from "vitest";

import { desktopApp, hasTabs, type ZettelDesktop } from "./desktop";
import { closeDesktopWindow, openLink, openTab } from "./windows";

const app: ZettelDesktop = {
  version: "0.1.0",
  notify: () => undefined,
  setUnread: () => undefined,
  openExternal: () => undefined,
};

/** As the desktop app does before the page runs. */
function inDesktopApp(): void {
  Object.defineProperty(window, "zettelDesktop", { value: app, configurable: true });
}

afterEach(() => {
  Reflect.deleteProperty(window, "zettelDesktop");
  vi.restoreAllMocks();
});

describe("the desktop app around the page", () => {
  it("is not there in a browser, and no window is closed", () => {
    const close = vi.spyOn(window, "close").mockImplementation(() => undefined);
    expect(desktopApp()).toBeNull();
    expect(closeDesktopWindow()).toBe(false);
    expect(close).not.toHaveBeenCalled();
  });

  it("is what the app put into the window, and a screen that is done closes its window", () => {
    const close = vi.spyOn(window, "close").mockImplementation(() => undefined);
    inDesktopApp();
    expect(desktopApp()).toBe(app);
    expect(closeDesktopWindow()).toBe(true);
    expect(close).toHaveBeenCalledOnce();
  });
});

describe("a tab of its own", () => {
  const PLAN = "/w/family/p/plan";

  it("is what a browser opens, at any address, and it knows nothing of this one", () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const here = vi.fn();
    expect(hasTabs()).toBe(true);
    openTab(PLAN, here);
    openTab("https://example.org/garden", here);
    expect(open.mock.calls).toEqual([
      [PLAN, "_blank", "noopener,noreferrer"],
      ["https://example.org/garden", "_blank", "noopener,noreferrer"],
    ]);
    expect(here).not.toHaveBeenCalled();
  });

  it("is not there in the desktop app, which gives no new window: the caller says what happens", () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const here = vi.fn();
    inDesktopApp();
    expect(hasTabs()).toBe(false);
    openTab(PLAN, here);
    openTab("https://example.org/garden", here);
    expect(here).toHaveBeenCalledTimes(2);
    expect(open).not.toHaveBeenCalled();
  });
});

describe("what a link leads to", () => {
  const PLAN = "/w/family/p/plan";

  it("opens in a tab of its own in a browser, wherever it is", () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    openLink(PLAN);
    openLink("https://example.org/garden");
    expect(open.mock.calls).toEqual([
      [PLAN, "_blank", "noopener,noreferrer"],
      ["https://example.org/garden", "_blank", "noopener,noreferrer"],
    ]);
  });

  it("takes the place of this page in the desktop app, if it is a page of this server", () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const outside = vi.spyOn(app, "openExternal");
    inDesktopApp();
    openLink(PLAN);
    openLink(`${window.location.origin}${PLAN}?tab=notes`);
    // In this window: the app gives no other, and opens nothing for whoever asks for one.
    expect(open.mock.calls).toEqual([
      [`${window.location.origin}${PLAN}`, "_self"],
      [`${window.location.origin}${PLAN}?tab=notes`, "_self"],
    ]);
    expect(outside).not.toHaveBeenCalled();
  });

  it("is handed to the desktop app for the browser of the system, if it is another place", () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const outside = vi.spyOn(app, "openExternal");
    inDesktopApp();
    openLink("https://example.org/garden");
    openLink("mailto:ana@example.org");
    // An address of this server under another scheme is another place as well.
    openLink(`ftp://${window.location.host}${PLAN}`);
    expect(outside.mock.calls).toEqual([
      ["https://example.org/garden"],
      ["mailto:ana@example.org"],
      [`ftp://${window.location.host}${PLAN}`],
    ]);
    expect(open).not.toHaveBeenCalled();
  });
});
