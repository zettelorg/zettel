import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { timestamp } from "@/api/boundary";
import type { Page } from "@/api/types";
import { setMediaQuery } from "@/test/dom";
import { aPageVersion, aVersion, byBen, throughClaude } from "@/test/history";

import { NO_ROOM_QUERY } from "./edited";
import { choice, choose, history, marks, openHistory, today, V } from "./history-testing";
import { addressOf, open, plan, roadmap, serve, titleField } from "./testing";

describe("when a page was last edited", () => {
  it("is said in the top bar, with by whom and through what for whoever points at it", async () => {
    const edited: Page = { ...plan, node: { ...plan.node, edited_by: throughClaude } };
    await open(addressOf(plan.node), serve({ pages: [roadmap, edited] }));
    await titleField();
    const button = screen.getByRole("button", { name: /^Edited/ });
    expect(within(button).getByRole("time")).toHaveAttribute("datetime", plan.node.updated_at);
    expect(button).toHaveAccessibleName(/Last edited by Ana through Claude, .*2026/);
    expect(button).toHaveAccessibleName(/Opens the version history/);
  });

  it("is said to a reader too, who is shown no way into the history and asks for none", async () => {
    const readable: Page = { ...plan, node: { ...plan.node, level: "view", edited_by: byBen } };
    const above: Page = { ...roadmap, node: { ...roadmap.node, level: "view" } };
    const served = serve({ pages: [above, readable] });
    const { user } = await open(addressOf(plan.node), served);
    await screen.findByRole("heading", { level: 1, name: "Plan" });
    const button = screen.getByRole("button", { name: /^Edited/ });
    expect(button).not.toHaveAccessibleName(/history/);
    await user.click(button);
    const said = await screen.findByRole("dialog", { name: "When this page was last edited" });
    expect(said).toHaveTextContent(/^Last edited by Ben, .*2026/);
    expect(screen.queryByRole("dialog", { name: "Version history" })).not.toBeInTheDocument();

    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Page actions" }));
    const menu = await screen.findByRole("menu");
    expect(
      within(menu).queryByRole("menuitem", { name: "Version history" }),
    ).not.toBeInTheDocument();
    expect(menu).toHaveTextContent(/Last edited by Ben/);
    expect(served.api.calls(`GET ${V}`)).toHaveLength(0);
  });

  it("is said under the title where the top bar has no room, and the menu leads to the history", async () => {
    setMediaQuery(NO_ROOM_QUERY, true);
    const edited: Page = { ...plan, node: { ...plan.node, edited_by: byBen } };
    const served = serve({ pages: [roadmap, edited], more: history([]) });
    const { user } = await open(addressOf(plan.node), served);
    await titleField();
    expect(screen.queryByRole("button", { name: /^Edited/ })).not.toBeInTheDocument();
    expect(screen.getByText(/^Last edited by Ben,/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Page actions" }));
    await user.click(await screen.findByRole("menuitem", { name: "Version history" }));
    expect(await screen.findByRole("dialog", { name: "Version history" })).toBeInTheDocument();
  });
});

describe("the history of a page", () => {
  it("shows the page as it is and says so when no older version is kept yet", async () => {
    const served = serve({ more: history([]) });
    const { dialog } = await openHistory(served);
    expect(await choice(dialog, /^Now/)).toBeChecked();
    expect(await within(dialog).findByText(/No older version is kept yet/)).toBeInTheDocument();
    expect(await within(dialog).findByText("Milk")).toBeInTheDocument();
    expect(within(dialog).getAllByRole("radio")).toHaveLength(1);
    // The page as it is cannot be restored: it is there.
    expect(within(dialog).queryByRole("button", { name: /Restore/ })).not.toBeInTheDocument();
    expect(served.api.calls(`GET ${V}/{version_id}/changes`)).toHaveLength(0);
  });

  it("shows what changed since the one version there is, and what that version changed", async () => {
    const served = serve({ more: history([today(1)]) });
    const { user, dialog } = await openHistory(served);
    // "Now" is the page compared with its newest version.
    await within(dialog).findByText("Twelve eggs");
    expect(served.api.calls(`GET ${V}/{version_id}/changes`)[0]?.query).toEqual({ with: "now" });
    expect(within(dialog).getByText("Since the last version:")).toBeInTheDocument();

    await choose(user, dialog, /Ana/);
    await within(dialog).findByText("In this version:");
    expect(served.api.calls(`GET ${V}/{version_id}/changes`).at(-1)?.query).toEqual({
      with: "before",
    });
    expect(marks(dialog)).toEqual([
      "added: Added: Bread",
      "removed: Removed: Butter",
      "changed: Changed: Twelve eggsBefore this versionSix eggs",
      "moved: Moved: Salt",
    ]);
    const summary = within(dialog).getByText("In this version:").closest("p");
    expect(summary).toHaveTextContent("1 added1 removed1 changed1 moved");
    expect(within(dialog).getByRole("button", { name: "Restore this version" })).toBeEnabled();
  });

  it("lists many versions under their days, newest first, and reads the older ones when asked", async () => {
    const newer = [today(3, { contributors: [byBen] }), aVersion(2), aVersion(1)];
    const older = [aVersion(12, { at: timestamp(new Date("2025-03-09T10:00:00Z")) })];
    const cursor = aPageVersion("a");
    const served = serve({
      more: history([], {
        [`GET ${V}`]: ({ query }) =>
          query["before"] === undefined
            ? { versions: newer, next: cursor }
            : { versions: older, next: null },
      }),
    });
    const { user, dialog } = await openHistory(served);
    await choice(dialog, /Ben/);
    expect(within(dialog).getAllByRole("radio")).toHaveLength(4);
    const days = within(dialog)
      .getAllByRole("group")
      .map((group) => group.getAttribute("aria-label"));
    expect(days[0]).toBe("Today");
    expect(days).toHaveLength(2);

    await user.click(within(dialog).getByRole("button", { name: "Show older versions" }));
    await waitFor(() => expect(within(dialog).getAllByRole("radio")).toHaveLength(5));
    expect(served.api.calls(`GET ${V}`).at(-1)?.query).toEqual({ before: cursor });
    expect(within(dialog).queryByRole("button", { name: "Show older versions" })).toBeNull();
    expect(within(dialog).getAllByRole("group").at(-1)).toHaveAccessibleName(/2025/);
  });

  it("says what a version is called, why it was kept, what it began with and through which program it was written", async () => {
    const versions = [
      today(3, { change: "restored", contributors: [throughClaude, byBen], letters_more: -40 }),
      today(2, { name: "Before the move", cause: "before_restore", letters_more: null }),
      today(1, { cause: "before_replace", change: "replaced" }),
    ];
    const { dialog } = await openHistory(serve({ more: history(versions) }));
    const restored = await choice(dialog, /Ana through Claude, Ben/);
    expect(restored).toHaveAccessibleName(/40 letters fewer/);
    expect(restored).toHaveAccessibleName(/After a restore/);
    const named = await choice(dialog, /^Before the move/);
    expect(named).toHaveAccessibleName(/Before a restore/);
    const replaced = await choice(dialog, /After a program replaced the text/);
    expect(replaced).toHaveAccessibleName(/Before a program replaced the text/);
  });

  it("compares a version with the page now when that is asked for", async () => {
    const served = serve({ more: history([today(1)]) });
    const { user, dialog } = await openHistory(served);
    await choose(user, dialog, /Ana/);
    await within(dialog).findByText("In this version:");
    await user.click(within(dialog).getByRole("switch", { name: "Compare with the page now" }));
    await within(dialog).findByText("On the page since:");
    expect(marks(dialog)[2]).toBe("changed: Changed since: Twelve eggsIn this versionSix eggs");
    // The switch is where it was, with the focus still on it.
    expect(within(dialog).getByRole("switch")).toHaveFocus();
  });

  it("is walked with the arrow keys, which choose", async () => {
    const { user, dialog } = await openHistory(serve({ more: history([today(2), today(1)]) }));
    const now = await choice(dialog, /^Now/);
    await waitFor(() => expect(now).toHaveFocus());
    await waitFor(() => expect(within(dialog).getAllByRole("radio")).toHaveLength(3));
    await user.keyboard("{ArrowDown}");
    const [, first] = within(dialog).getAllByRole("radio");
    expect(first).toBeChecked();
    expect(first).toHaveFocus();
    expect(await within(dialog).findByText("In this version:")).toBeInTheDocument();
  });
});
