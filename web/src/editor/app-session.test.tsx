import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { aPerson } from "@/test/people";

import { openApp, pageText, saveState, settle, typeAt } from "./testing/app";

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
    await app.user.click(within(panel).getByRole("button", { name: "Close" }));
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

describe("a page whose session has ended", () => {
  it("says so in the bar, with the way to sign in, and takes no typing", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.closeAll(4401);
    await settle(app);
    const dialog = await screen.findByRole("dialog");
    await app.user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(saveState()).toBe("You are signed out");
    expect(await pageText()).toHaveAttribute("contenteditable", "false");
    await app.user.click(screen.getByRole("button", { name: "Sign in" }));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });
});

describe("a page whose person has signed in again", () => {
  it("saves what was unsent by itself, takes typing again, and offers nothing any more", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.autosave = false;
    await typeAt(0, 5, " mine");
    await settle(app);
    app.server.closeAll(4401);
    await settle(app);
    expect(saveState()).toBe("You are signed out");
    app.server.autosave = true;
    // She signed in again in another tab, which says so to every other one.
    act(() => {
      new BroadcastChannel("zettel").postMessage({ person: aPerson().user_id });
    });
    await waitFor(() => {
      expect(saveState()).toBe("Saved");
    });
    expect(app.server.text()).toEqual(["first mine", "second"]);
    expect(await pageText()).toHaveAttribute("contenteditable", "true");
    expect(
      screen.queryByRole("region", { name: "Text that was not saved" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
