import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { TokenReads } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { P, W } from "@/test/workspace";

import { day, did, gone, line, open, soups, table, trashed } from "./activity-setup";
import { backup, unused } from "./tokens-setup";

describe("what a token did", () => {
  it("says each change as a sentence, with the page by its title and a link to it", async () => {
    await open({ entries: [did(2, { via: "rest", operation: "change_page" }), did(1)] });

    const made = await line(/^Backup script made the page “Soups”, as an AI client\./);
    expect(within(made).getByRole("link", { name: "“Soups”" })).toHaveAttribute(
      "href",
      expect.stringMatching(/^\/w\/family\/p\/soups-/),
    );
    expect(made).toHaveTextContent("To undo it, put the page in the trash.");

    const changed = await line(
      /changed the title, the icon or the other names of the page “Soups”/,
    );
    expect(changed).toHaveTextContent("over the API or the command line.");
    // Nothing is known of what it was called, so nothing is promised.
    expect(changed).not.toHaveTextContent("To undo it");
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
    expect(
      await line(/changed the title, the icon or the other names of the page “Old plan”/),
    ).toHaveTextContent("This page is in the trash now.");
    const deleted = await line(/deleted a page for good, as an AI client\./);
    expect(deleted).toHaveTextContent("This page is gone, or you can no longer open it.");
    expect(deleted).toHaveTextContent("Only a backup of the server brings it back.");
  });

  // Whoever follows the advice must not put the original in the trash.
  it("says of a copy that it is one, and to put the copy in the trash to undo it", async () => {
    await open({
      entries: [
        did(2, { operation: "duplicate_page" }),
        did(1, {
          operation: "duplicate_page",
          outcome: { kind: "refused", code: "not_found" },
        }),
      ],
    });
    const made = await line(
      /^Backup script made the page “Soups”, a copy of another page, as an AI client\./,
    );
    expect(made).toHaveTextContent(
      "To undo it, put this copy in the trash. The page that it was made from is another one, and stays.",
    );
    // A copy that was not made has no page: the line names what was to be copied.
    expect(
      await line(/^Backup script tried to make a copy of the page “Soups”, as an AI client\./),
    ).toBeVisible();
  });

  it("gives no advice that the page as it is now contradicts", async () => {
    await open({
      entries: [
        did(4, { subject: trashed.id }),
        did(3, { subject: gone }),
        did(2, { operation: "trash_page" }),
        did(1, { operation: "set_page_access", subject: gone }),
      ],
    });
    const rows = within(await table())
      .getAllByRole("row")
      .slice(1);
    await waitFor(() => expect(rows[0]).toHaveTextContent("This page is in the trash now."));
    expect(rows[0]).not.toHaveTextContent("To undo it");
    await waitFor(() =>
      expect(rows[1]).toHaveTextContent("This page is gone, or you can no longer open it."),
    );
    expect(rows[1]).not.toHaveTextContent("To undo it");
    // It was put in the trash, and somebody has restored it since.
    expect(rows[2]).toHaveTextContent("It is out of the trash again.");
    expect(rows[2]).not.toHaveTextContent("To undo it");
    expect(rows[3]).not.toHaveTextContent("To undo it");
  });

  const TRASH_IT = "To undo it, put the page in the trash.";
  const SHARE_IT = "To undo it, change it back by hand in the share dialog.";
  const ASK = "You can no longer undo it yourself: ask somebody with full access to the page.";
  it.each([
    ["view", ASK, ASK],
    // Whoever may edit a page puts it in the trash, and does not decide who opens it.
    ["edit", TRASH_IT, ASK],
    ["full", TRASH_IT, SHARE_IT],
  ] as const)(
    "gives only advice that the person may follow, who has %s on the page",
    async (level, made, restricted) => {
      await open({
        pages: [{ ...soups, level }],
        entries: [did(2), did(1, { operation: "restrict_page" })],
      });
      expect(await line(/ made the page/)).toHaveTextContent(made);
      expect(await line(/ restricted the page/)).toHaveTextContent(restricted);
    },
  );

  it("says how often a program tried what its token does not allow", async () => {
    const forbidden = { kind: "refused", code: "forbidden" } as const;
    await open({
      entries: [
        did(2, { operation: "change_page", outcome: forbidden, attempts: 6 }),
        // Not always the same page, so the line names none.
        did(1, { operation: "trash_page", subject: null, outcome: forbidden, attempts: 1200 }),
      ],
    });
    const changed = await line(
      /tried to change the title, the icon or the other names of the page “Soups”/,
    );
    expect(changed).toHaveTextContent(
      "It was not done: the token, or your own role, does not allow it.",
    );
    expect(changed).toHaveTextContent("It tried this 6 times within an hour.");
    const trashing = await line(/^Backup script tried to put a page in the trash/);
    expect(trashing).toHaveTextContent(
      `It tried this ${(1200).toLocaleString()} times within an hour.`,
    );
  });

  // No call can do this with a token that may not share, and this one tried.
  it("says of a move that it was to let other people read the page", async () => {
    const forbidden = { kind: "refused", code: "forbidden" } as const;
    await open({
      entries: [
        did(2, { operation: "move_page_changing_access", outcome: forbidden, attempts: 3 }),
        did(1, { operation: "restore_page_changing_access", outcome: forbidden }),
      ],
    });
    const moving = await line(
      /^Backup script tried to move the page “Soups”, and let whoever reads that place read it, as an AI client\./,
    );
    expect(moving).toHaveTextContent(
      "It was not done: the token, or your own role, does not allow it.",
    );
    expect(moving).toHaveTextContent("It tried this 3 times within an hour.");
    expect(
      await line(
        /tried to take the page “Soups” out of the trash, and let whoever reads that place read it/,
      ),
    ).toBeVisible();
  });

  it("says nothing of trying again about a change that was tried once", async () => {
    await open({ entries: [did(1, { outcome: { kind: "refused", code: "forbidden" } })] });
    expect(await line(/tried to make/)).not.toHaveTextContent("It tried this");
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
          query["after"] === undefined
            ? { items: [newer], next: newer.id }
            : { items: [did(1, { operation: "trash_page" })], next: null },
      },
    });
    await table();
    await user.click(screen.getByRole("button", { name: "Load more" }));
    expect(await line(/put the page “Soups” in the trash/)).toBeVisible();
    const asked = api.calls(`GET ${W}/token-activity`).map((call) => call.query);
    expect(asked[0]).toEqual({});
    expect(asked.at(-1)).toEqual({ after: newer.id });
  });
});
