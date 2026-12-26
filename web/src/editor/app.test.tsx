import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page } from "@/api/types";

import { pasteText, select } from "./fuzz/client";
import { ben } from "./session/testing/fake-server";
import { openView } from "./session/testing/view";
import {
  notes,
  type OpenApp,
  openApp,
  pageText,
  plan,
  saveState,
  settle,
  shownEditor,
  typeAt,
} from "./testing/app";

const NO_PAGE = "A page that was open here does not exist any more, or you may not see it";

describe("a page in the app", () => {
  it("shows a skeleton until the server says ready, and then its text, saved", async () => {
    const app = await openApp({ answering: false });
    expect(await screen.findByRole("status", { name: "Loading the text" })).toBeInTheDocument();
    expect(saveState()).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Page text" })).not.toBeInTheDocument();
    // The server answers from now on, and ends the socket that it left without one: the page
    // joins again at once.
    await waitFor(() => expect(app.server.sockets).toHaveLength(1));
    app.server.isAnswering = true;
    app.server.closeAll(1012);
    await settle(app);
    expect(await pageText()).toHaveTextContent("firstsecond");
    expect(screen.queryByRole("status", { name: "Loading the text" })).not.toBeInTheDocument();
    expect(saveState()).toBe("Saved");
    expect(await pageText()).toHaveAttribute("contenteditable", "true");
  });

  it("says Saving while a change is on its way, and Saved only when the server has stored it", async () => {
    const app = await openApp();
    app.site.options = { autosave: false };
    await pageText();
    await settle(app);
    app.server.autosave = false;
    await typeAt(0, 5, "!");
    expect(saveState()).toBe("Saving…");
    await settle(app);
    expect(saveState()).toBe("Saving…");
    app.server.save();
    await settle(app);
    expect(saveState()).toBe("Saved");
    expect(app.server.text()).toEqual(["first!", "second"]);
  });

  it("says that it is not saved, and why, when the connection is gone for two seconds", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.isUp = false;
    app.server.closeAll(1006);
    await settle(app);
    await typeAt(0, 5, "!");
    expect(saveState()).toBe("Saving…");
    await waitFor(() => expect(saveState()).toBe("Not saved yet: no connection"), {
      timeout: 4000,
    });
    // A screen reader hears of it, once.
    await waitFor(() =>
      expect(screen.getAllByRole("status").map((status) => status.textContent)).toContain(
        "Not saved yet: no connection",
      ),
    );
  });

  it("with nothing to save, says that others may not be seen while the connection is gone, and Saved after", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.isUp = false;
    app.server.closeAll(1006);
    await settle(app);
    // Not at once: a connection that is back within two seconds is nobody's business.
    expect(saveState()).toBe("Saved");
    const words = "No connection: you may not see what others write";
    await waitFor(() => expect(saveState()).toBe(words), { timeout: 4000 });
    const spoken = () => screen.getAllByRole("status").map((status) => status.textContent);
    await waitFor(() => expect(spoken()).toContain(words));

    // Somebody else has written meanwhile. The page says Saved again when it has that too.
    app.server.isUp = true;
    const other = openView(app.server, { who: ben });
    await settle(app);
    other.type(1, 6, " by Ben");
    await settle(app);
    window.dispatchEvent(new Event("online"));
    await waitFor(() => expect(saveState()).toBe("Saved"), { timeout: 4000 });
    expect(await pageText()).toHaveTextContent("firstsecond by Ben");
    await waitFor(() => expect(spoken()).toContain("Saved"));
  });

  it("lets a reader read and not type", async () => {
    const app = await openApp({ level: "view" });
    const text = await pageText();
    await settle(app);
    expect(text).toHaveTextContent("firstsecond");
    expect(text).toHaveAttribute("contenteditable", "false");
  });

  it("shows who else is on the page, and no longer when they have left", async () => {
    const app = await openApp();
    await pageText();
    const other = openView(app.server, { who: ben });
    await settle(app);
    expect(await screen.findByRole("img", { name: "Also on this page: Ben" })).toBeInTheDocument();
    other.close();
    await settle(app);
    expect(screen.queryByRole("img", { name: /Also on this page/ })).not.toBeInTheDocument();
  });

  it("keeps a page open that was left, so that coming back shows its text at once", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    await app.user.click(screen.getByRole("treeitem", { name: /Notes/ }));
    await waitFor(() => expect(app.site.pages).toContain(notes.node.id));
    await settle(app);
    await app.user.click(screen.getByRole("treeitem", { name: /Plan/ }));
    expect(await pageText()).toHaveTextContent("firstsecond");
    expect(app.server.sockets).toHaveLength(1);
    expect(app.server.last.isOpen).toBe(true);
  });
});

describe("text that was not saved", () => {
  /** Ana typed without a connection, and the page started over meanwhile. */
  async function lost() {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.isUp = false;
    app.server.closeAll(1006);
    await settle(app);
    await typeAt(0, 5, " unsent");
    app.server.isUp = true;
    app.server.startOver();
    window.dispatchEvent(new Event("online"));
    await settle(app);
    return app;
  }

  it("is shown for copying before the page goes on without it, until it is closed", async () => {
    const app = await lost();
    const panel = await screen.findByRole("region", { name: "Text that was not saved" });
    expect(
      within(panel).getByRole("heading", { name: "These edits were not saved" }),
    ).toBeVisible();
    expect(within(panel).getByRole("textbox", { name: "Text that was not saved" })).toHaveValue(
      " unsent",
    );
    await app.user.click(within(panel).getByRole("button", { name: "Copy text" }));
    expect(await window.navigator.clipboard.readText()).toBe(" unsent");
    expect(within(panel).getByText("Copied")).toBeInTheDocument();
    await app.user.click(within(panel).getByRole("button", { name: "Close, and drop this text" }));
    expect(
      screen.queryByRole("region", { name: "Text that was not saved" }),
    ).not.toBeInTheDocument();
  });

  it("stays on screen when the person goes to another page", async () => {
    const app = await lost();
    await screen.findByRole("region", { name: "Text that was not saved" });
    await app.user.click(screen.getByRole("treeitem", { name: /Notes/ }));
    await waitFor(() => expect(app.site.pages).toContain(notes.node.id));
    expect(screen.getByRole("textbox", { name: "Text that was not saved" })).toHaveValue(" unsent");
  });
});

describe("a page that stopped", () => {
  it("says so above the text, which stays to be read, and offers to reload", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.closeAll(4400);
    await settle(app);
    const notice = await screen.findByRole("note", { name: "This page has stopped saving" });
    expect(within(notice).getByRole("button", { name: "Reload page" })).toBeInTheDocument();
    expect(await pageText()).toHaveAttribute("contenteditable", "false");
    expect(await pageText()).toHaveTextContent("firstsecond");
  });

  it("is not found any more when the server says that it is gone", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.known.delete(plan.node.id);
    app.server.closeAll(4404);
    await settle(app);
    expect(await screen.findByRole("heading", { name: /not found/i })).toBeInTheDocument();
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
    app.known.delete(plan.node.id);
    app.server.closeAll(4404);
    await settle(app);
    expect(await screen.findByRole("heading", { name: /not found/i })).toBeInTheDocument();
  }

  /** The tab has no connection for a while. When it has one again, the page is not found. */
  async function goneWhileAway(app: OpenApp) {
    app.server.isUp = false;
    app.server.closeAll(1006);
    await settle(app);
    app.known.delete(plan.node.id);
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

describe("a page that could not be read, and can be again", () => {
  it("is opened anew, with its text", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    // The server said no at one moment, and the page is there when it is asked for.
    app.server.closeAll(4403);
    await settle(app);
    expect(await pageText()).toHaveTextContent("firstsecond");
    expect(app.server.sockets).toHaveLength(2);
    expect(saveState()).toBe("Saved");
  });
});

describe("a page that has stopped before its text was there", () => {
  it("says what happened aloud, and nothing about text that can still be read", async () => {
    const app = await openApp({ answering: false });
    await screen.findByRole("status", { name: "Loading the text" });
    await waitFor(() => expect(app.server.sockets).toHaveLength(1));
    app.server.closeAll(4426);
    await settle(app);
    const said = (await screen.findByText("Zettel was updated")).closest("[role=status]");
    expect(said).not.toBeNull();
    expect(said).not.toHaveTextContent("can still be read");
    expect(said).toHaveTextContent("Reload to get the new one.");
  });
});

describe("pointing at a link to a page", () => {
  it("opens its text ahead of the click, once, without saying that anybody is there", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    await app.user.hover(screen.getByRole("treeitem", { name: /Notes/ }));
    await waitFor(() => expect(app.site.pages).toContain(notes.node.id));
    await settle(app);
    const ahead = app.site.server(notes.node.id);
    expect(ahead.sockets).toHaveLength(1);
    expect(ahead.last.kinds).toEqual(["join"]);
    expect(ahead.last.presences).toEqual([]);
    await app.user.click(screen.getByRole("treeitem", { name: /Notes/ }));
    await waitFor(() => expect(ahead.last.presences).toHaveLength(1));
    expect(ahead.sockets).toHaveLength(1);
    expect(await pageText()).toHaveTextContent("firstsecond");
  });
});

describe("signing out", () => {
  /** A change that the server takes and does not store, and the way out asked for. */
  async function leaving() {
    const app = await openApp({ more: { "POST /api/auth/logout": () => null } });
    await pageText();
    await settle(app);
    app.server.autosave = false;
    await typeAt(0, 5, " unsent");
    await app.user.click(screen.getByRole("button", { name: /Account/ }));
    await app.user.click(await screen.findByRole("menuitem", { name: "Sign out" }));
    const dialog = await screen.findByRole("dialog", { name: "Not everything is saved yet" });
    return { app, dialog };
  }

  it("asks first when a page has changes that are not saved, and shows them for copying", async () => {
    const { app, dialog } = await leaving();
    expect(within(dialog).getByRole("textbox", { name: "Text that is not saved" })).toHaveValue(
      " unsent",
    );
    expect(app.api.calls("POST /api/auth/logout")).toHaveLength(0);
    // Staying is what Enter and Escape do.
    await waitFor(() =>
      expect(within(dialog).getByRole("button", { name: "Stay signed in" })).toHaveFocus(),
    );
  });

  it("keeps the person signed in, and the page with its changes, when they stay", async () => {
    const { app, dialog } = await leaving();
    await app.user.click(within(dialog).getByRole("button", { name: "Stay signed in" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(app.api.calls("POST /api/auth/logout")).toHaveLength(0);
    expect(await pageText()).toHaveTextContent("first unsentsecond");
    app.server.save();
    await settle(app);
    expect(saveState()).toBe("Saved");
  });

  it("signs out when they say so", async () => {
    const { app, dialog } = await leaving();
    await app.user.click(within(dialog).getByRole("button", { name: "Sign out now" }));
    await waitFor(() => expect(app.api.calls("POST /api/auth/logout")).toHaveLength(1));
  });

  it("does not ask when everything is saved", async () => {
    const app = await openApp({ more: { "POST /api/auth/logout": () => null } });
    await pageText();
    await settle(app);
    await app.user.click(screen.getByRole("button", { name: /Account/ }));
    await app.user.click(await screen.findByRole("menuitem", { name: "Sign out" }));
    await waitFor(() => expect(app.api.calls("POST /api/auth/logout")).toHaveLength(1));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});

describe("pasting", () => {
  it("keeps Markdown as the text it is", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    const editor = await shownEditor();
    act(() => {
      select({ editor }, 0, 5);
      pasteText({ editor }, " **bold**");
    });
    expect(editor.state.doc.firstChild?.textContent).toBe("first **bold**");
    // One piece of text without a mark, not "bold" in bold.
    expect(editor.state.doc.firstChild?.childCount).toBe(1);
    expect(editor.state.doc.firstChild?.firstChild?.marks).toEqual([]);
  });
});

describe("keys in the text", () => {
  const pressCtrlK = (on: Element) =>
    fireEvent.keyDown(on, { key: "k", code: "KeyK", ctrlKey: true });

  it("Ctrl K over marked words is the link's, and the switcher stays closed", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    const editor = await shownEditor();
    act(() => {
      editor.commands.setTextSelection({ from: 1, to: 6 });
    });
    act(() => {
      pressCtrlK(editor.view.dom);
    });
    expect(await screen.findByRole("textbox", { name: "Address" })).toBeInTheDocument();
    expect(screen.queryByRole("combobox", { name: "Find a page" })).not.toBeInTheDocument();
  });

  it("Ctrl K without marked words opens the switcher, as everywhere", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    const editor = await shownEditor();
    act(() => {
      pressCtrlK(editor.view.dom);
    });
    expect(await screen.findByRole("combobox", { name: "Find a page" })).toBeInTheDocument();
  });
});
