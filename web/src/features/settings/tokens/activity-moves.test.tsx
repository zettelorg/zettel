import { fireEvent, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { TokenActivity } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aPage, engineering, P, W } from "@/test/workspace";

import { findToast } from "../test-data";
import {
  archive,
  did,
  line,
  open,
  soups,
  stews,
  table,
  trashed,
  workspace_id,
} from "./activity-setup";
import { atTop } from "@/test/pages";

describe("a page that a program moved", () => {
  const move = (changes: Partial<TokenActivity> = {}) =>
    did(1, {
      operation: "move_page",
      subject: stews.id,
      moved_from: { in: "space", space_id: engineering.id },
      ...changes,
    });

  it("says where it was, and moves it back there, last among the others", async () => {
    const { api, user } = await open({
      entries: [move()],
      more: {
        [`POST ${P}/{page_id}/move`]: () => aPage({ ...stews, ...atTop(engineering.id) }),
      },
    });
    const row = await line(/^Backup script moved the page “Stews”/);
    expect(row).toHaveTextContent(
      "It was in the space Engineering before. The old place is known, but not where the page stood among the others there: Move back puts it last.",
    );

    await user.click(within(row).getByRole("button", { name: "Move back “Stews”" }));

    await waitFor(() =>
      expect(api.calls(`POST ${P}/{page_id}/move`)).toEqual([
        {
          path: { workspace_id, page_id: stews.id },
          query: { public: "ask" },
          body: {
            space_id: engineering.id,
            position: "last",
            access_change: "ask",
          },
        },
      ]),
    );
    // The tree has it at the top of the space again, so there is nothing left to offer.
    await waitFor(() => expect(row).toHaveTextContent("and is back there now."));
    expect(within(row).queryByRole("button")).not.toBeInTheDocument();
  });

  // A program moves one page with the same tool as twenty.
  it("offers the same when the program could have moved several and moved one", async () => {
    await open({ entries: [move({ operation: "move_pages" })] });
    const row = await line(/^Backup script moved the page “Stews”/);
    expect(within(row).getByRole("button", { name: "Move back “Stews”" })).toBeVisible();
  });

  it("says how many there were, and offers nothing, when it moved more than one", async () => {
    const several = { operation: "move_pages", subject: null, page_count: 20, moved_from: null };
    await open({ entries: [move(several)] });
    const row = await line(/^Backup script moved 20 pages/);
    expect(within(row).queryByRole("button")).not.toBeInTheDocument();
  });

  it("says of what was refused which page it was about, or how many", async () => {
    const outcome = { kind: "refused", code: "not_found" } as const;
    const one = { subject: stews.id, outcome };
    const several = { subject: null, page_count: 2, outcome };
    await open({
      entries: [
        did(5, { ...one, operation: "move_pages" }),
        did(4, { ...several, operation: "trash_pages" }),
        did(3, { ...one, operation: "tag_pages" }),
        did(2, { ...several, operation: "tag_pages" }),
        did(1, { subject: stews.id, operation: "tag_pages" }),
      ],
    });
    const lines = [
      /^Backup script tried to move the page “Stews”/,
      /^Backup script tried to put 2 pages in the trash/,
      /^Backup script tried to change the tags of the page “Stews”/,
      /^Backup script tried to change the tags of 2 pages/,
      /^Backup script changed the tags of the page “Stews”/,
    ];
    for (const words of lines)
      expect(within(await line(words)).queryByRole("button")).not.toBeInTheDocument();
  });

  // A newer line can push this one under a pointer that was about to press something else.
  it("does not move anything with the second click of a double click", async () => {
    const { api } = await open({ entries: [move()] });
    const row = await line(/moved the page “Stews”/);
    fireEvent.click(within(row).getByRole("button", { name: "Move back “Stews”" }), { detail: 2 });
    expect(api.calls(`POST ${P}/{page_id}/move`)).toEqual([]);
  });

  // On a phone there is one column, so the line says when, and has the button below it.
  it("says when it was, and offers the way back, in the line itself", async () => {
    await open({ entries: [move()] });
    const row = await line(/moved the page “Stews”/);
    const header = within(row).getByRole("rowheader");
    expect(within(header).getByRole("button", { name: "Move back “Stews”" })).toBeVisible();
    expect(within(header).getByText(/^Dec 20, 2026/)).toBeInTheDocument();
    expect(within(row).getAllByText(/^Dec 20, 2026/)).toHaveLength(2);
  });

  it("names the page it was below", async () => {
    await open({
      entries: [move({ subject: archive.id, moved_from: { in: "page", page_id: soups.id } })],
    });
    expect(await line(/moved the page “Archive”/)).toHaveTextContent("It was in “Soups” before.");
  });

  it("offers nothing when the old place is gone, or was not moved at all", async () => {
    await open({
      entries: [
        move({ id: testId("TokenActivityId", 3), moved_from: null }),
        move({
          id: testId("TokenActivityId", 2),
          outcome: { kind: "refused", code: "page_trashed" },
        }),
      ],
    });
    const rows = within(await table())
      .getAllByRole("row")
      .slice(1);
    expect(rows[0]).toHaveTextContent("Where it was before is gone, or you can no longer see it.");
    expect(rows[1]).toHaveTextContent("It was not done: the page, or the place it was to go to");
    expect(within(await table()).queryByRole("button")).not.toBeInTheDocument();
  });

  // The move would be refused with "This page is in the trash", which does not say which one.
  it("offers nothing when the page it was below is in the trash now, and says that", async () => {
    await open({ entries: [move({ moved_from: { in: "page", page_id: trashed.id } })] });
    const row = await line(/moved the page “Stews”/);
    await waitFor(() =>
      expect(row).toHaveTextContent("It was in “Old plan” before, which is in the trash now."),
    );
    expect(within(row).queryByRole("button")).not.toBeInTheDocument();
    expect(row).not.toHaveTextContent("Move back puts it last");
  });

  it("offers nothing when the person may only read the page by now, and says who can do it", async () => {
    await open({
      pages: [{ ...soups, level: "view" }],
      entries: [move({ subject: soups.id, moved_from: { in: "page", page_id: archive.id } })],
    });
    const row = await line(/moved the page “Soups”/);
    expect(row).toHaveTextContent(
      "It was in “Archive” before. You can no longer undo it yourself: ask somebody with full access to the page.",
    );
    expect(within(row).queryByRole("button")).not.toBeInTheDocument();
  });

  it.each([
    ["page", "“Soups”", { subject: archive.id, moved_from: { in: "page", page_id: soups.id } }],
    ["space", "the space Engineering", {}],
  ] as const)(
    "offers nothing when the person may only read the %s that it was in, and says that",
    async (_what, name, moved) => {
      await open({
        pages: [{ ...soups, level: "comment" }],
        entries: [move(moved)],
        more: { [`GET ${W}/spaces`]: () => listOf([{ ...engineering, level: "view" }]) },
      });
      const row = await line(/moved the page/);
      await waitFor(() =>
        expect(row).toHaveTextContent(
          `It was in ${name} before, where you can no longer put a page.`,
        ),
      );
      expect(within(row).queryByRole("button")).not.toBeInTheDocument();
    },
  );

  // Not known is not "cannot open": these may be the person's own spaces.
  it("does not say of a space that the person cannot open it while the spaces are not known", async () => {
    await open({
      entries: [move()],
      more: { [`GET ${W}/spaces`]: () => apiFailure("unavailable") },
    });
    const row = await line(/moved /);
    expect(row).toHaveTextContent("It was in a space before");
    expect(row).not.toHaveTextContent("cannot open");
  });

  it("says why when it cannot be moved back, in the words of the tree", async () => {
    const { user } = await open({
      entries: [move()],
      more: { [`POST ${P}/{page_id}/move`]: () => apiFailure("forbidden") },
    });
    const row = await line(/moved the page “Stews”/);
    await user.click(within(row).getByRole("button", { name: "Move back “Stews”" }));
    expect(await findToast("Mocked forbidden")).toBeInTheDocument();
    expect(within(row).getByRole("button", { name: "Move back “Stews”" })).toBeInTheDocument();
  });
});
