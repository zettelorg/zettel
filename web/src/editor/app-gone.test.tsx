import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page } from "@/api/types";

import { ben } from "./session/testing/fake-server";
import { type OpenApp, openApp, pageText, plan, settle, typeAt } from "./testing/app";

const NO_PAGE = "A page that was open here does not exist any more, or you may not see it";

describe("a page that is gone", () => {
  it("is not found any more when the server says that it is gone", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.known.delete(plan.id);
    app.server.closeAll(4404);
    await settle(app);
    await waitFor(() =>
      expect(screen.getByRole("heading", { name: /not found/i })).toBeInTheDocument(),
    );
    expect(screen.queryByRole("textbox", { name: "Page text" })).not.toBeInTheDocument();
    // All that the tab had of it is there to copy, and the page says what became of it.
    const offer = await screen.findByRole("region", { name: NO_PAGE });
    // It was saved: nothing on screen, and nothing that a screen reader is told, calls it unsaved.
    expect(within(offer).getByRole("textbox", { name: "Text of the page" })).toHaveValue(
      "first\nsecond",
    );
    expect(offer).toHaveTextContent("This is its text as this tab had it. Copy what you need.");
    expect(screen.getByRole("region", { name: "Text of a page that is gone" })).toContainElement(
      offer,
    );
    expect(document.body).not.toHaveTextContent(/not saved/i);
    // It was saved before it went: the browser has nothing to ask about.
    const leaving = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(leaving);
    expect(leaving.defaultPrevented).toBe(false);
    await app.user.click(within(offer).getByRole("button", { name: "Close, and drop this text" }));
    expect(offer).not.toBeInTheDocument();
  });
});

/**
 * The server says "not found" of a page that is gone and of one that the person may not read any
 * more. So all of its text is shown again only to whoever made it. Ana is signed in.
 */
describe("a page that is not found any more", () => {
  const bens: Page = { ...plan, created_by: { user_id: ben.user_id, display_name: "Ben" } };

  /** The page on screen, with " unsent" typed into it that the server never gets, if `typed`. */
  async function opened(at: Page, typed: boolean) {
    const app = await openApp({ at });
    await pageText();
    await settle(app);
    app.server.autosave = false;
    if (typed) await typeAt(0, 5, " unsent");
    await settle(app);
    return app;
  }

  /** The server says so through the socket that is open. */
  async function gone(app: OpenApp) {
    app.known.delete(plan.id);
    app.server.closeAll(4404);
    await settle(app);
    expect(await screen.findByRole("heading", { name: /not found/i })).toBeInTheDocument();
  }

  /** The tab has no connection for a while. When it has one again, the page is not found. */
  async function goneWhileAway(app: OpenApp) {
    app.server.isUp = false;
    app.server.closeAll(1006);
    await settle(app);
    app.known.delete(plan.id);
    for (let tries = 0; tries < 2; tries += 1) {
      window.dispatchEvent(new Event("online"));
      await settle(app);
    }
    expect(await screen.findByRole("heading", { name: /not found/i })).toBeInTheDocument();
  }

  const whole = () => screen.queryByRole("region", { name: NO_PAGE });
  const unsaved = () => screen.queryByRole("textbox", { name: "Text that was not saved" });

  it("made by the person: all of its text is there to copy, with what was never saved", async () => {
    await gone(await opened(plan, true));
    const offer = await screen.findByRole("region", { name: NO_PAGE });
    expect(within(offer).getByRole("textbox", { name: "Text of the page" })).toHaveValue(
      "first unsent\nsecond",
    );
    const leaving = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(leaving);
    expect(leaving.defaultPrevented).toBe(true);
  });

  it("made by somebody else: only the person's own unsent words are there to copy", async () => {
    await gone(await opened(bens, true));
    await waitFor(() => expect(unsaved()).toHaveValue(" unsent"));
    expect(screen.getByRole("heading", { name: "These edits were not saved" })).toBeVisible();
    expect(whole()).not.toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "Text of the page" })).not.toBeInTheDocument();
  });

  it("made by somebody else, with all of it saved: nothing of it stays on screen", async () => {
    await gone(await opened(bens, false));
    expect(whole()).not.toBeInTheDocument();
    expect(unsaved()).not.toBeInTheDocument();
    expect(document.body).not.toHaveTextContent("second");
  });

  it("made by the person, and not found when the tab comes back: all of its text is there to copy", async () => {
    await goneWhileAway(await opened(plan, false));
    const offer = await screen.findByRole("region", { name: NO_PAGE });
    expect(within(offer).getByRole("textbox")).toHaveValue("first\nsecond");
  });

  it("made by somebody else, and not found when the tab comes back: only the person's own unsent words", async () => {
    await goneWhileAway(await opened(bens, true));
    await waitFor(() => expect(unsaved()).toHaveValue(" unsent"));
    expect(whole()).not.toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "Text of the page" })).not.toBeInTheDocument();
  });

  it("made by somebody else, saved, and not found when the tab comes back: nothing of it stays", async () => {
    await goneWhileAway(await opened(bens, false));
    expect(whole()).not.toBeInTheDocument();
    expect(unsaved()).not.toBeInTheDocument();
  });
});
