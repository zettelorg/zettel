import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { pasteText, select } from "./fuzz/client";
import { ben } from "./session/testing/fake-server";
import { openView } from "./session/testing/view";
import {
  notes,
  openApp,
  pageText,
  plan,
  saveState,
  settle,
  shownEditor,
  typeAt,
} from "./testing/app";

describe("a page in the app", () => {
  it("shows a skeleton until the server says ready, and then its text, saved", async () => {
    const app = await openApp();
    app.server.isAnswering = false;
    expect(await screen.findByRole("status", { name: "Loading the text" })).toBeInTheDocument();
    expect(saveState()).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Page text" })).not.toBeInTheDocument();
    // The server answers now: the socket is asked again by a page that woke up.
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

describe("a session that ended under an open page", () => {
  it("shows what is unsent first, and asks to sign in only when that was closed", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.autosave = false;
    await typeAt(0, 5, " mine");
    await settle(app);
    app.server.closeAll(4401);
    await settle(app);
    const panel = await screen.findByRole("region", { name: "Text that was not saved" });
    expect(within(panel).getByRole("textbox")).toHaveValue(" mine");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await app.user.click(within(panel).getByRole("button", { name: "Close, and drop this text" }));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    // Nothing of the person appears after the question.
    expect(
      screen.queryByRole("region", { name: "Text that was not saved" }),
    ).not.toBeInTheDocument();
    // The page stays as it was behind the question, with what was typed.
    const text = screen.getByRole("textbox", { name: "Page text", hidden: true });
    expect(text).toHaveTextContent("first minesecond");
  });

  it("asks to sign in at once when nothing is unsent", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.closeAll(4401);
    await settle(app);
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(
      screen.queryByRole("region", { name: "Text that was not saved" }),
    ).not.toBeInTheDocument();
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
    expect(
      await screen.findByRole("heading", { name: /not found|does not exist|gone/i }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "Page text" })).not.toBeInTheDocument();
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
