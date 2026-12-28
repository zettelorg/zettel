import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import { keepInstallOffer } from "@/lib/install-offer";
import { INSTALLED_QUERY } from "@/lib/installed";
import { mockApi } from "@/test/api-mock";
import { setMediaQuery } from "@/test/dom";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { wayHere } from "./install";

/** The browser says that it can install the app. Returns what counts how often it was asked to. */
function offer() {
  const prompt = vi.fn(() => Promise.resolve({ outcome: "dismissed" }));
  const event = Object.assign(new Event("beforeinstallprompt", { cancelable: true }), { prompt });
  act(() => {
    window.dispatchEvent(event);
  });
  return { prompt, event };
}

async function openProfile() {
  mockApi({ "GET /api/session": () => signedIn() });
  renderApp("/account/profile");
  return screen.findByRole("region", { name: "Install Zettel" });
}

/** A browser as it describes itself. */
function browser(platform: string, userAgent: string, maxTouchPoints = 0) {
  vi.stubGlobal("navigator", { platform, userAgent, maxTouchPoints });
}

const CHROME = "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
const SAFARI = "Mozilla/5.0 AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.2 Safari/605.1.15";

beforeAll(keepInstallOffer);

beforeEach(() => {
  vi.stubGlobal("isSecureContext", true);
});

afterEach(() => {
  // The offer is kept outside React, and would still be there for the next test.
  window.dispatchEvent(new Event("appinstalled"));
});

describe("“Install Zettel” in the profile", () => {
  it("says where the browser keeps installing, when the browser has offered nothing", async () => {
    browser("Linux x86_64", CHROME);
    const section = await openProfile();
    expect(section).toHaveTextContent("It still needs a connection.");
    expect(section).toHaveTextContent("Look in the menu of the browser for “Install”");
    expect(screen.queryByRole("button", { name: "Install…" })).not.toBeInTheDocument();
  });

  it("has a button once the browser offers to install, which asks the browser once", async () => {
    const user = userEvent.setup();
    await openProfile();
    const { prompt, event } = offer();
    // The browser shows no banner of its own: the offer waits here until somebody wants it.
    expect(event.defaultPrevented).toBe(true);
    await user.click(await screen.findByRole("button", { name: "Install…" }));
    expect(prompt).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("button", { name: "Install…" })).not.toBeInTheDocument();
  });

  it("keeps an offer that came before the page was opened", async () => {
    offer();
    await openProfile();
    expect(screen.getByRole("button", { name: "Install…" })).toBeInTheDocument();
  });

  it("offers nothing more once Zettel is installed", async () => {
    await openProfile();
    offer();
    act(() => {
      window.dispatchEvent(new Event("appinstalled"));
    });
    expect(screen.queryByRole("button", { name: "Install…" })).not.toBeInTheDocument();
  });

  it("says that this is the installed app, in its window", async () => {
    setMediaQuery(INSTALLED_QUERY, true);
    const section = await openProfile();
    expect(section).toHaveTextContent("Zettel is installed here. This is its own window.");
    expect(section).not.toHaveTextContent("Look in the menu");
  });
});

describe("the way to install without a button", () => {
  it.each([
    ["an iPhone", "iPhone", SAFARI, 5, "share"],
    ["an iPad that calls itself a Mac", "MacIntel", SAFARI, 5, "share"],
    ["Safari on a Mac", "MacIntel", SAFARI, 0, "dock"],
    ["another browser on a Mac", "MacIntel", CHROME, 0, "menu"],
    ["a browser elsewhere", "Win32", CHROME, 0, "menu"],
  ] as const)("is told for %s", (_what, platform, userAgent, touch, way) => {
    browser(platform, userAgent, touch);
    expect(wayHere()).toBe(way);
  });

  it("is none where the address is not a secure one", () => {
    vi.stubGlobal("isSecureContext", false);
    browser("Linux x86_64", CHROME);
    expect(wayHere()).toBe("insecure");
  });
});
