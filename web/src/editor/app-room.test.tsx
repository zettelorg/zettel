import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { openApp, pageText, saveState, settle, typeAt } from "./testing/app";

const NO_ROOM = { name: "You have too many pages open" };
const spoken = () => screen.getAllByRole("status").map((status) => status.textContent);

describe("a page that the server has no room for, because the account has too much open", () => {
  it("says so in plain words above its text and in the bar, keeps what is typed, and goes on by itself", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.closeAll(4429);
    await settle(app);
    const notice = await screen.findByRole("note", NO_ROOM);
    expect(notice).toHaveTextContent(
      "Close one, and this one goes on. What you type here meanwhile is kept, and saved then.",
    );
    expect(saveState()).toBe("Waiting: too many pages open");
    await waitFor(() => expect(spoken()).toContain("Waiting: too many pages open"));

    // The text takes typing as before, and the words wait.
    expect(await pageText()).toHaveAttribute("contenteditable", "true");
    await typeAt(0, 5, " mine");
    // Never "Saved": the server has not got them. After two seconds the bar says why.
    expect(saveState()).toMatch(/^(Saving…|Not saved yet: too many pages open)$/);
    expect(app.server.sockets).toHaveLength(1);

    // Somebody looks at the tab again, as after closing a page in another one.
    window.dispatchEvent(new Event("online"));
    await waitFor(() => expect(saveState()).toBe("Saved"), { timeout: 4000 });
    expect(app.server.text()[0]).toBe("first mine");
    expect(screen.queryByRole("note", NO_ROOM)).not.toBeInTheDocument();
  });

  it("says it in place of a text that has not arrived yet", async () => {
    const app = await openApp({ answering: false });
    await settle(app);
    app.server.closeAll(4429);
    await settle(app);
    await waitFor(() =>
      expect(spoken()).toContain("You have too many pages open. Close one, and this one goes on."),
    );
    expect(screen.queryByRole("textbox", { name: "Page text" })).not.toBeInTheDocument();
  });

  it("promises nothing about typing to somebody who may only read", async () => {
    const app = await openApp({ level: "view" });
    await pageText();
    await settle(app);
    app.server.closeAll(4429);
    await settle(app);
    const notice = await screen.findByRole("note", NO_ROOM);
    expect(notice).toHaveTextContent("Close one, and this one goes on.");
    expect(notice).not.toHaveTextContent("What you type");
  });
});
