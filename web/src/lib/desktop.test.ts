import { afterEach, describe, expect, it, vi } from "vitest";

import { closeDesktopWindow, desktopApp, type ZettelDesktop } from "./desktop";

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
