import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";
import type { Day, TokenActivity, TokenReads } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { aChild, aNode } from "@/test/pages";
import { aPage, engineering, mine, openApp, P, W } from "@/test/workspace";

import { findToast } from "../test-data";
import { around, backup, path, unused } from "./tokens-setup";

const workspace_id = testId("WorkspaceId", 1);
const soups = aNode(1, { title: "Soups" });
const stews = aChild(2, 1, { title: "Stews" });
const archive = aNode(3, { title: "Archive" });
const trashed = aNode(7, { title: "Old plan" });
const gone = testId("PageId", 9);

function did(n: number, changes: Partial<TokenActivity> = {}): TokenActivity {
  return {
    id: testId("TokenActivityId", n),
    at: testTime("2026-12-20T10:00:00Z"),
    token_id: backup.id,
    token_name: backup.name,
    via: "mcp",
    operation: "create_page",
    subject: soups.id,
    moved_from: null,
    outcome: { kind: "done" },
    ...changes,
  };
}

function day(text: string): Day {
  const parsed = parseText("Day", text);
  if (parsed === null) throw new Error(`"${text}" is no day`);
  return parsed;
}

interface Scene {
  entries?: TokenActivity[];
  reads?: TokenReads[];
  more?: MockHandlers;
}

function open({ entries = [], reads = [], more = {} }: Scene) {
  return openApp({
    pages: [soups, stews, archive],
    spaces: [engineering, mine],
    at: path,
    more: {
      ...around,
      [`GET ${W}/tokens`]: () => [backup, unused],
      [`GET ${W}/spaces`]: () => [engineering, mine],
      [`GET ${W}/token-activity`]: () => ({ entries, next: null }),
      [`GET ${W}/token-reads`]: () => reads,
      // A page that is not in the tree is asked for by itself.
      [`GET ${P}/{page_id}`]: ({ path: { page_id } }) =>
        page_id === trashed.id
          ? {
              ...aPage(trashed),
              state: { state: "trashed", at: testTime("2026-12-21T08:00:00Z"), by: null },
            }
          : apiFailure("not_found"),
      ...more,
    },
  });
}

const table = () => screen.findByRole("table", { name: "What your tokens did" });
const line = async (text: string | RegExp) =>
  within(await table()).findByRole("row", { name: text });

describe("what a token did", () => {
  it("says each change as a sentence, with the page by its title and a link to it", async () => {
    await open({ entries: [did(2, { via: "rest", operation: "change_page" }), did(1)] });

    const made = await line(/^Backup script made the page “Soups”, as an AI client\./);
    expect(within(made).getByRole("link", { name: "“Soups”" })).toHaveAttribute(
      "href",
      expect.stringMatching(/^\/w\/family\/p\/soups-/),
    );
    expect(made).toHaveTextContent("To undo it, put the page in the trash.");

    const changed = await line(/changed the title or the icon of the page “Soups”/);
    expect(changed).toHaveTextContent("over the API or the command line.");
    // No more is promised than is kept.
    expect(changed).toHaveTextContent(
      "The old title or icon is not kept anywhere, so this cannot be undone.",
    );
  });

  it("is listed newest first, as the server sends it, under a heading of its own", async () => {
    await open({ entries: [did(2, { operation: "trash_page" }), did(1)] });
    expect(
      await screen.findByRole("heading", { name: "What your tokens did", level: 2 }),
    ).toBeInTheDocument();
    const rows = within(await table())
      .getAllByRole("row")
      .slice(1);
    expect(rows.map((row) => row.textContent)).toEqual([
      expect.stringContaining("put the page “Soups” in the trash"),
      expect.stringContaining("made the page “Soups”"),
    ]);
  });

  it("names a page in the trash, and says of one that is gone that it is", async () => {
    await open({
      entries: [
        did(3, { operation: "change_page", subject: trashed.id }),
        did(2, { operation: "trash_page", subject: trashed.id }),
        did(1, { operation: "delete_page", subject: gone }),
      ],
    });
    const inTrash = await line(/put the page “Old plan” in the trash/);
    expect(inTrash).toHaveTextContent(
      "To undo it, restore the page from the trash. That works until somebody deletes it for good.",
    );
    expect(inTrash).not.toHaveTextContent("This page is in the trash now.");
    expect(await line(/changed the title or the icon of the page “Old plan”/)).toHaveTextContent(
      "This page is in the trash now.",
    );
    const deleted = await line(/deleted a page for good, as an AI client\./);
    expect(deleted).toHaveTextContent("This page is gone, or you can no longer open it.");
    expect(deleted).toHaveTextContent("Only a backup of the server brings it back.");
  });

  it("says what became of a change that was refused, and of one that nobody knows about", async () => {
    await open({
      entries: [
        did(3, { outcome: { kind: "refused", code: "forbidden" } }),
        did(2, { outcome: { kind: "unknown" } }),
        did(1, { outcome: { kind: "refused", code: "access_would_change" } }),
      ],
    });
    const rows = within(await table())
      .getAllByRole("row")
      .slice(1);
    // Never "made", which would be read before the badge is.
    expect(rows[0]).toHaveTextContent(
      "Backup script tried to make the page “Soups”, as an AI client.",
    );
    expect(within(rows[0] ?? document.body).getByText("Not done")).toBeInTheDocument();
    expect(rows[0]).toHaveTextContent(
      "It was not done: the token, or your own role, does not allow it.",
    );
    // Nothing happened, so there is nothing to undo.
    expect(rows[0]).not.toHaveTextContent("To undo it");

    expect(rows[1]).toHaveTextContent(
      "Backup script set out to make the page “Soups”, as an AI client.",
    );
    expect(within(rows[1] ?? document.body).getByText("Outcome unknown")).toBeInTheDocument();
    expect(rows[1]).toHaveTextContent("Nobody knows whether this was done");
    expect(rows[2]).toHaveTextContent(
      "it would have changed who can see the page, and nobody had agreed to that",
    );
  });

  // A page that was refused never came to be, so the line has none to name.
  it("names no page for one that was not made", async () => {
    await open({
      entries: [did(1, { subject: null, outcome: { kind: "refused", code: "forbidden" } })],
    });
    expect(await line(/^Backup script tried to make a page, as an AI client\./)).toBeVisible();
  });

  it("tells a change it has no words for by the name the server gives it", async () => {
    await open({ entries: [did(1, { operation: "pin_page_somewhere", subject: null })] });
    expect(await line(/^Backup script used “pin page somewhere”, as an AI client\./)).toBeVisible();
  });

  it("names nothing for what is no page, and does not look it up", async () => {
    const { api } = await open({
      entries: [did(1, { operation: "create_group", subject: testId("GroupId", 4) })],
    });
    expect(await line(/^Backup script made a group, as an AI client\./)).toBeVisible();
    expect(api.calls(`GET ${P}/{page_id}`)).toEqual([]);
  });

  it("says what will be listed while nothing is, and that only the person sees it", async () => {
    await open({});
    expect(await screen.findByText("Nothing yet")).toBeInTheDocument();
    expect(
      screen.getByText(/Only you can see this\. To stop a program at once, revoke its token\./),
    ).toBeInTheDocument();
  });
});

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
        [`POST ${P}/{page_id}/move`]: () =>
          aPage({ ...stews, placement: { at: "root" }, space_id: engineering.id }),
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
          query: {},
          body: {
            parent: { in: "space", space_id: engineering.id },
            order: { to: "last" },
            access_change: "ask",
          },
        },
      ]),
    );
    // The tree has it at the top of the space again, so there is nothing left to offer.
    await waitFor(() => expect(row).toHaveTextContent("and is back there now."));
    expect(within(row).queryByRole("button")).not.toBeInTheDocument();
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

describe("how much the tokens read", () => {
  const read = (text: string, changes: Partial<TokenReads> = {}): TokenReads => ({
    token_id: backup.id,
    token_name: backup.name,
    day: day(text),
    pages: 900,
    searches: 12,
    ...changes,
  });

  it("is a line per day and token, above the list", async () => {
    await open({
      reads: [
        read("2026-12-24"),
        read("2026-12-23", { token_name: "Importer", pages: 1, searches: 0 }),
        read("2026-12-22", { pages: 0, searches: 1 }),
      ],
    });
    const heading = await screen.findByRole("heading", { name: "Read and searched, by day" });
    const lines = within(heading.parentElement ?? document.body).getAllByRole("listitem");
    expect(lines.map((item) => item.textContent)).toEqual([
      expect.stringMatching(/2026.*: Backup script read 900 pages and searched 12 times\.$/),
      expect.stringMatching(/: Importer read 1 page\.$/),
      expect.stringMatching(/: Backup script searched 1 time\.$/),
    ]);
  });

  it("shows the latest days, and the rest when asked", async () => {
    const days = ["24", "23", "22", "21", "20", "19", "18"].map((d) => read(`2026-12-${d}`));
    const { user } = await open({ reads: days });
    const heading = await screen.findByRole("heading", { name: "Read and searched, by day" });
    const list = within(heading.parentElement ?? document.body);
    expect(list.getAllByRole("listitem")).toHaveLength(5);
    await user.click(list.getByRole("button", { name: "Show the days before" }));
    expect(list.getAllByRole("listitem")).toHaveLength(7);
  });

  it("is not there while nothing was read, or when that cannot be asked", async () => {
    await open({ more: { [`GET ${W}/token-reads`]: () => apiFailure("unavailable") } });
    await screen.findByText("Nothing yet");
    expect(screen.queryByRole("heading", { name: "Read and searched, by day" })).toBeNull();
  });
});

describe("with several tokens", () => {
  const entries = [
    did(3, { token_id: unused.id, token_name: unused.name, operation: "trash_page" }),
    did(2),
    did(1, { token_id: unused.id, token_name: unused.name }),
  ];

  it("shows what one of them did, when asked", async () => {
    const { user } = await open({ entries });
    expect(within(await table()).getAllByRole("row")).toHaveLength(4);

    await user.click(screen.getByRole("combobox", { name: "Show" }));
    const options = within(await screen.findByRole("listbox")).getAllByRole("option");
    expect(options.map((option) => option.textContent)).toEqual([
      "All tokens",
      "Importer",
      "Backup script",
    ]);
    await user.click(screen.getByRole("option", { name: "Backup script" }));

    await waitFor(async () => expect(within(await table()).getAllByRole("row")).toHaveLength(2));
    expect(await line(/^Backup script made the page “Soups”/)).toBeVisible();
  });

  it("has nothing to choose from while one token did everything", async () => {
    await open({ entries: [did(1)] });
    await table();
    expect(screen.queryByRole("combobox", { name: "Show" })).not.toBeInTheDocument();
  });
});

describe("a long list", () => {
  it("loads what is older from where the part ended", async () => {
    const newer = did(2);
    const { api, user } = await open({
      more: {
        [`GET ${W}/token-activity`]: ({ query }) =>
          query["before"] === undefined
            ? { entries: [newer], next: newer.id }
            : { entries: [did(1, { operation: "trash_page" })], next: null },
      },
    });
    await table();
    await user.click(screen.getByRole("button", { name: "Load more" }));
    expect(await line(/put the page “Soups” in the trash/)).toBeVisible();
    const asked = api.calls(`GET ${W}/token-activity`).map((call) => call.query);
    expect(asked[0]).toEqual({});
    expect(asked.at(-1)).toEqual({ before: newer.id });
  });
});
