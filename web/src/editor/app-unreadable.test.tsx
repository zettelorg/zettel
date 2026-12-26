import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { workspace_id } from "@/test/sharing";

import { putAwayUnsent, reopenBody } from "./index";
import { openApp, pageText, plan, saveState, settle, typeAt } from "./testing/app";

const LAST = { name: "What was on your screen" };

describe("a page whose text cannot be read on the server", () => {
  /** The page was open and read when the server found its text damaged. */
  async function damaged({ typed }: { typed: boolean }) {
    const app = await openApp();
    await pageText();
    await settle(app);
    if (typed) {
      app.server.autosave = false;
      await typeAt(0, 5, " mine");
      await settle(app);
    }
    app.server.closeAll(4410);
    await settle(app);
    return app;
  }

  it("keeps what was on screen under a heading of its own, to read and to copy as text", async () => {
    const app = await damaged({ typed: false });
    const last = await screen.findByRole("region", LAST);
    expect(within(last).getByRole("heading", { level: 2, ...LAST })).toBeInTheDocument();
    const text = within(last).getByRole("textbox", { name: "Page text" });
    expect(text).toHaveAttribute("contenteditable", "false");
    expect(text).toHaveTextContent("firstsecond");
    await app.user.click(within(last).getByRole("button", { name: "Copy as text" }));
    await waitFor(() => expect(within(last).getByRole("status")).toHaveTextContent("Copied"));
    expect(await navigator.clipboard.readText()).toBe("first\nsecond");
  });

  it("has no such heading over a page that has stopped for another reason", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.closeAll(4400);
    await settle(app);
    expect(await pageText()).toHaveAttribute("contenteditable", "false");
    expect(screen.queryByRole("region", LAST)).not.toBeInTheDocument();
  });

  it("says in the bar that it cannot be read, and that edits were not saved only when some were", async () => {
    await damaged({ typed: false });
    await waitFor(() => expect(saveState()).toBe("This page cannot be read"));
  });

  it("says both when words were on their way", async () => {
    await damaged({ typed: true });
    await waitFor(() =>
      expect(saveState()).toBe("This page cannot be read, and your last edits were not saved"),
    );
  });

  it("is opened anew through the editor's door once it can be read, without loading the window", async () => {
    const app = await damaged({ typed: false });
    await screen.findByRole("region", LAST);
    expect(reopenBody(workspace_id, plan.node.id)).toBe(true);
    await settle(app);
    await waitFor(() => expect(saveState()).toBe("Saved"));
    expect(await pageText()).toHaveAttribute("contenteditable", "true");
    expect(screen.queryByRole("region", LAST)).not.toBeInTheDocument();
    expect(app.server.sockets).toHaveLength(2);
  });

  it("is left as it is while it holds words that were not saved and not put away", async () => {
    const app = await damaged({ typed: true });
    await screen.findByRole("region", LAST);
    expect(reopenBody(workspace_id, plan.node.id)).toBe(false);
    await settle(app);
    expect(await pageText()).toHaveTextContent("first minesecond");
    expect(app.server.sockets).toHaveLength(1);
  });

  it("is opened anew once the person has dealt with those words, and the browser asks no more", async () => {
    const app = await damaged({ typed: true });
    await screen.findByRole("region", LAST);
    const leaving = () => {
      const event = new Event("beforeunload", { cancelable: true });
      window.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(leaving()).toBe(true);
    act(() => putAwayUnsent(plan.node.id));
    expect(leaving()).toBe(false);
    expect(
      screen.queryByRole("region", { name: "Text that was not saved" }),
    ).not.toBeInTheDocument();
    expect(reopenBody(workspace_id, plan.node.id)).toBe(true);
    // The server had taken the words before it stopped the page. It stores them now.
    app.server.save();
    await settle(app);
    expect(await pageText()).toHaveTextContent("first minesecond");
    await waitFor(() => expect(saveState()).toBe("Saved"));
  });

  it("puts nothing away of a page that has not stopped", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    app.server.refuseNext("paused");
    await typeAt(0, 5, " mine");
    await settle(app);
    const offer = await screen.findByRole("region", { name: "Text that was not saved" });
    act(() => putAwayUnsent(plan.node.id));
    expect(offer).toBeInTheDocument();
    expect(within(offer).getByRole("textbox")).toHaveValue(" mine");
  });

  it("opens nothing anew that has not stopped", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    expect(reopenBody(workspace_id, plan.node.id)).toBe(false);
    expect(app.server.sockets).toHaveLength(1);
  });
});
