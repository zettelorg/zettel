import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { ApiErrorCode } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { added, aPageVersion, byBen, same } from "@/test/history";
import { testId } from "@/test/ids";

import { choice, choose, history, openHistory, someChanges, today, V } from "./history-testing";
import { P, plan, serve } from "./testing";

describe("naming a version", () => {
  it("names it in its line, and reads the list again", async () => {
    let name: string | null = null;
    const served = serve({
      more: history([], {
        [`GET ${V}`]: () => ({ items: [today(1, { name })], next: null }),
        [`PUT ${V}/{version_id}/name`]: ({ body }) => {
          name = body.name === "" ? null : body.name;
          return null;
        },
      }),
    });
    const { user, dialog } = await openHistory(served);
    await choose(user, dialog, /Ana/);
    await user.click(within(dialog).getByRole("button", { name: "Name this version" }));
    const field = within(dialog).getByRole("textbox", { name: /^Name of the version of/ });
    expect(field).toHaveFocus();
    expect(within(dialog).getByText(/kept for as long as the page/)).toBeInTheDocument();
    await user.type(field, " Before the move {Enter}");
    const named = await choice(dialog, /^Before the move/);
    expect(served.api.calls(`PUT ${V}/{version_id}/name`)[0]?.body).toEqual({
      name: "Before the move",
    });
    await waitFor(() => expect(named).toHaveFocus());

    // Taking the name away says what that means for the version.
    await user.click(within(dialog).getByRole("button", { name: "Rename this version" }));
    expect(within(dialog).getByText(/can be\s+gone within the hour/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Remove name" }));
    await waitFor(() =>
      expect(served.api.calls(`PUT ${V}/{version_id}/name`).at(-1)?.body).toEqual({ name: "" }),
    );
    expect(await choice(dialog, /Ana/)).not.toHaveAccessibleName(/Before the move/);
  });

  it("is given up with Escape, which leaves the history open", async () => {
    const { user, dialog } = await openHistory(serve({ more: history([today(1)]) }));
    await choose(user, dialog, /Ana/);
    await user.click(within(dialog).getByRole("button", { name: "Name this version" }));
    await user.keyboard("Draft{Escape}");
    expect(within(dialog).queryByRole("textbox")).not.toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Version history" })).toBeInTheDocument();
    expect(await choice(dialog, /Ana/)).toHaveFocus();
  });

  it("says why a name was not taken, and keeps what was typed", async () => {
    const served = serve({
      more: history([today(1)], { [`PUT ${V}/{version_id}/name`]: () => apiFailure("not_found") }),
    });
    const { user, dialog } = await openHistory(served);
    await choose(user, dialog, /Ana/);
    await user.click(within(dialog).getByRole("button", { name: "Name this version" }));
    await user.keyboard("Draft{Enter}");
    expect(
      await within(dialog).findByText(/This version is gone, so it cannot be named/),
    ).toBeInTheDocument();
    expect(within(dialog).getByRole("textbox")).toHaveValue("Draft");
  });
});

describe("restoring a version", () => {
  const kept = testId("VersionId", 77);

  it("says first what will happen, then closes the history and offers to undo it", async () => {
    const served = serve({
      more: history([today(1)], {
        [`POST ${V}/{version_id}/restore`]: () => ({ version: aPageVersion("1"), kept, lost: [] }),
      }),
    });
    const { user, dialog } = await openHistory(served);
    await choose(user, dialog, /Ana/);
    await user.click(within(dialog).getByRole("button", { name: "Restore this version" }));
    const asking = await screen.findByRole("alertdialog", { name: /^Restore the version of/ });
    expect(asking).toHaveTextContent(
      /What is on it now is kept as a version of its\s+own, so you can undo this/,
    );
    expect(asking).toHaveTextContent(
      /Everybody who has the page open sees the restored text at\s+once/,
    );
    // Counted from what the server found different from the page now.
    expect(
      await within(asking).findByText(
        /4 blocks on the page change: 1 comes back, 1 goes, 1 gets its older words, 1 moves back\./,
      ),
    ).toBeInTheDocument();
    expect(served.api.calls(`POST ${V}/{version_id}/restore`)).toHaveLength(0);

    await user.click(within(asking).getByRole("button", { name: "Restore this version" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Version history" })).not.toBeInTheDocument(),
    );
    expect(served.api.calls(`POST ${V}/{version_id}/restore`)[0]?.path).toMatchObject({
      version_id: testId("VersionId", 1),
    });
    expect(await screen.findByText(/^Restored the version of/)).toBeInTheDocument();
    expect(
      screen.getByText("What was on the page before is kept as a version."),
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Undo the restore" }));
    expect(await screen.findByText("The restore was undone")).toBeInTheDocument();
    expect(served.api.calls(`POST ${V}/{version_id}/restore`)[1]?.path).toMatchObject({
      version_id: kept,
    });
  });

  it("does not say that an undo was not done when nobody knows, and says why when it was refused", async () => {
    // Something broke in the server, and that may have been after the change.
    let failure: ApiErrorCode = "internal";
    const served = serve({
      more: history([today(1)], {
        [`POST ${V}/{version_id}/restore`]: ({ path }) =>
          path.version_id === kept
            ? apiFailure(failure)
            : { version: aPageVersion("1"), kept, lost: [] },
      }),
    });
    const { user, dialog } = await openHistory(served);
    const restoreAndUndo = async (open: HTMLElement) => {
      await choose(user, open, /Ana/);
      await user.click(within(open).getByRole("button", { name: "Restore this version" }));
      const asking = await screen.findByRole("alertdialog");
      await user.click(within(asking).getByRole("button", { name: "Restore this version" }));
      await user.click(await screen.findByRole("button", { name: "Undo the restore" }));
    };
    await restoreAndUndo(dialog);
    expect(
      await screen.findByRole("heading", {
        name: "We don't know if the restore was undone. The server did not say. Look at the page and its history before you do anything else.",
        hidden: true,
      }),
    ).toBeInTheDocument();
    expect(screen.queryByText(/was not undone/)).not.toBeInTheDocument();

    failure = "page_busy";
    await user.click(screen.getByRole("button", { name: /^Edited/ }));
    await restoreAndUndo(await screen.findByRole("dialog", { name: "Version history" }));
    expect(
      await screen.findByRole("heading", {
        name: /^The restore was not undone\. People are typing on the page without a pause\./,
        hidden: true,
      }),
    ).toBeInTheDocument();
  });

  it("says what could not be brought back", async () => {
    const served = serve({
      more: history([today(1)], {
        [`POST ${V}/{version_id}/restore`]: () => ({
          version: aPageVersion("1"),
          kept,
          lost: ["comment"],
        }),
      }),
    });
    const { user, dialog } = await openHistory(served);
    await choose(user, dialog, /Ana/);
    await user.click(within(dialog).getByRole("button", { name: "Restore this version" }));
    const asking = await screen.findByRole("alertdialog");
    await user.click(within(asking).getByRole("button", { name: "Restore this version" }));
    expect(
      await screen.findByText(/Comments that are no longer on the page were not brought back/),
    ).toBeInTheDocument();
  });

  it("says why it was refused, changes nothing, and can be tried again", async () => {
    let busy = true;
    const served = serve({
      more: history([today(1)], {
        [`POST ${V}/{version_id}/restore`]: () =>
          busy ? apiFailure("page_busy") : { version: aPageVersion("1"), kept: null, lost: [] },
      }),
    });
    const { user, dialog } = await openHistory(served);
    await choose(user, dialog, /Ana/);
    await user.click(within(dialog).getByRole("button", { name: "Restore this version" }));
    const asking = await screen.findByRole("alertdialog");
    await user.click(within(asking).getByRole("button", { name: "Restore this version" }));
    expect(await within(asking).findByRole("alert")).toHaveTextContent(
      "The version was not restored. People are typing on the page without a pause. Nothing was changed: try again in a moment.",
    );
    // Behind the question, where nothing can be reached while it is asked.
    expect(dialog).toBeInTheDocument();

    busy = false;
    await user.click(within(asking).getByRole("button", { name: "Restore this version" }));
    expect(await screen.findByText("The page had this text already")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Undo the restore" })).not.toBeInTheDocument();
  });
});

describe("while versions come and go", () => {
  it("says that a version is gone when it is thinned out while it is shown, and reads the list again", async () => {
    let versions = [today(2, { contributors: [byBen] }), today(1)];
    const served = serve({
      more: history([], {
        [`GET ${V}`]: () => ({ items: versions, next: null }),
        [`GET ${V}/{version_id}/changes`]: ({ path }) =>
          path.version_id === testId("VersionId", 2)
            ? apiFailure("not_found")
            : { blocks: someChanges },
      }),
    });
    const { user, dialog } = await openHistory(served);
    await choice(dialog, /Ben/);
    const asked = served.api.calls(`GET ${V}`).length;
    // It goes between the list and the click on it.
    versions = [today(1)];
    await choose(user, dialog, /Ben/);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("This version is gone");
    // Nothing is offered that the server would refuse.
    expect(within(dialog).queryByRole("button", { name: /Restore/ })).not.toBeInTheDocument();
    await waitFor(() => expect(served.api.calls(`GET ${V}`).length).toBeGreaterThan(asked));
    await waitFor(() => expect(within(dialog).queryByRole("radio", { name: /Ben/ })).toBeNull());
    // What is left can be chosen as before.
    await choose(user, dialog, /Ana/);
    expect(await within(dialog).findByText("In this version:")).toBeInTheDocument();
  });

  it("reads the list again each time the history is opened", async () => {
    let versions = [today(1)];
    const served = serve({
      more: history([], { [`GET ${V}`]: () => ({ items: versions, next: null }) }),
    });
    const { user, dialog } = await openHistory(served);
    await choice(dialog, /Ana/);
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    versions = [today(2, { contributors: [byBen] }), today(1)];
    await user.click(screen.getByRole("button", { name: /^Edited/ }));
    const again = await screen.findByRole("dialog", { name: "Version history" });
    expect(await choice(again, /Ben/)).toBeInTheDocument();
  });

  it("says that the versions could not be loaded, and asks again when told to", async () => {
    let down = true;
    const served = serve({
      more: history([], {
        [`GET ${V}`]: () => (down ? apiFailure("unavailable") : { items: [today(1)], next: null }),
      }),
    });
    const { user, dialog } = await openHistory(served);
    expect(
      await within(dialog).findByText(/^The versions could not be loaded\./),
    ).toBeInTheDocument();
    down = false;
    await user.click(within(dialog).getByRole("button", { name: "Try again" }));
    expect(await choice(dialog, /Ana/)).toBeInTheDocument();
  });

  it("says so when the page can no longer be edited, and offers nothing that would be refused", async () => {
    const served = serve({
      more: history([], {
        [`GET ${V}`]: () => apiFailure("forbidden"),
        [`GET ${P}/body`]: () => apiFailure("forbidden"),
      }),
    });
    const { dialog } = await openHistory(served);
    expect(
      await within(dialog).findByText(/You can no longer edit this page, so its older versions/),
    ).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Try again" })).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: /Restore/ })).not.toBeInTheDocument();
  });
});

describe("the right to edit", () => {
  it("closes the history when it goes, and does not open it again when it comes back", async () => {
    const served = serve({ more: history([today(1)]) });
    await openHistory(served);
    const become = (node: typeof plan.node) => {
      served.change({ ...plan, node });
      served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    };
    become({ ...plan.node, level: "view" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    become(plan.node);
    // The way in is there again, for whoever wants it.
    await waitFor(() =>
      expect(screen.getByRole("button", { name: /^Edited/ })).toBeInTheDocument(),
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});

describe("where the two sides are two steps", () => {
  it("goes from the list to the chosen version and back, and the focus goes along", async () => {
    const { user, dialog } = await openHistory(serve({ more: history([today(1)]) }));
    const list = within(dialog).getByRole("radiogroup", { name: "Versions" }).closest("aside");
    expect(list).toHaveClass("flex");
    const radio = await choose(user, dialog, /Ana/);
    // On a narrow screen only the side that was stepped to is drawn.
    expect(list).toHaveClass("hidden");
    const head = await within(dialog).findByRole("heading", { level: 3 });
    await waitFor(() => expect(head).toHaveFocus());

    await user.click(within(dialog).getByRole("button", { name: "All versions" }));
    expect(list).toHaveClass("flex");
    await waitFor(() => expect(radio).toHaveFocus());
  });
});

describe("a long page in the history", () => {
  const lines = (count: number) => Array.from({ length: count }, (_, at) => same(`line ${at}`));

  it("folds the blocks that are the same, and draws them a part at a time when asked", async () => {
    const long = [added("first"), ...lines(5000), added("last")];
    const served = serve({
      more: history([today(1)], { [`GET ${V}/{version_id}/changes`]: () => ({ blocks: long }) }),
    });
    const { user, dialog } = await openHistory(served);
    await choose(user, dialog, /Ana/);
    await within(dialog).findByText("last");
    expect(dialog.querySelectorAll(".rb-blk")).toHaveLength(8);
    await user.click(
      within(dialog).getByRole("button", { name: "Show 200 of 4,994 unchanged blocks" }),
    );
    expect(dialog.querySelectorAll(".rb-blk")).toHaveLength(208);
    expect(within(dialog).getByRole("button", { name: /unchanged blocks/ })).toBeInTheDocument();
  });

  it("never draws 20,000 blocks in one go", async () => {
    const all = Array.from({ length: 20_000 }, (_, at) => added(`line ${at}`));
    const served = serve({
      more: history([today(1)], { [`GET ${V}/{version_id}/changes`]: () => ({ blocks: all }) }),
    });
    const { user, dialog } = await openHistory(served);
    await choose(user, dialog, /Ana/);
    await within(dialog).findByText("line 0");
    expect(dialog.querySelectorAll(".rb-blk")).toHaveLength(200);
    expect(within(dialog).getByText("19,800 are not shown yet.")).toBeInTheDocument();
    expect(within(dialog).getByText("20,000 added")).toBeInTheDocument();
  });
});
