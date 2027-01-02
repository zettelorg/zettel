import { screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ImportItem } from "@/api/types";
import { W } from "@/test/workspace";

import { openImport, readyWith, root, skipped } from "./testing";

vi.mock("@/api/upload", () => ({ uploadImport: vi.fn() }));

describe("a line of what differs", () => {
  const LINE = /^Links whose address is not safe/;
  const about = (n: number, more: Partial<ImportItem> = {}): ImportItem => ({
    ordinal: n,
    note: {
      is: "shown",
      title: `Clip ${n}`,
      above: "Web",
      details: [
        {
          warning: "link_removed",
          texts: [
            { text: "javascript:void(0)", count: 611 },
            { text: "https://looks-like.example/a", count: 1 },
          ],
          more: 1,
        },
      ],
    },
    note_type: "text",
    state: { is: "pending" },
    warnings: [{ warning: "link_removed", count: 613 }],
    ...more,
  });
  const report = readyWith({
    warnings: [
      { warning: "comment_removed", count: 900, notes: 2 },
      { warning: "link_removed", count: 1839, notes: 3 },
      { warning: "unknown_file", count: 2, notes: 0 },
    ],
  });

  it("opens to every note that it is about, with what is lost there as text", async () => {
    const items = [
      about(1),
      about(2, { state: { is: "imported", page_id: root.id } }),
      skipped(3),
      about(4),
    ];
    const { user, api } = await openImport({ imports: [report], items });
    const line = await screen.findByRole("button", { name: LINE });
    expect(line).toHaveAttribute("aria-expanded", "false");
    expect(api.calls(`GET ${W}/imports/{import_id}/items`)).toHaveLength(0);
    await user.click(line);
    const list = await screen.findByRole("list", {
      name: /^Notes that this is about: Links whose/,
    });
    const first = await within(list).findByText("Clip 1");
    const row = first.closest("li");
    expect(row).toHaveTextContent("below Web613×");
    expect(row).toHaveTextContent("javascript:void(0) (611×)");
    expect(row).toHaveTextContent("and 1 more");
    // Nothing that stands in the file can be pressed, and only a page that is there is a link.
    expect(
      within(list)
        .getAllByRole("link")
        .map((link) => link.textContent),
    ).toEqual(["Clip 2"]);
    await user.click(screen.getByRole("button", { name: "Show more" }));
    expect(await within(list).findByText("Clip 4")).toBeInTheDocument();
    expect(within(list).queryByText("Script 3")).not.toBeInTheDocument();
    expect(api.calls(`GET ${W}/imports/{import_id}/items`).map(({ query }) => query)).toEqual([
      { warning: "link_removed" },
      { warning: "link_removed", after: "2" },
    ]);
    await user.click(line);
    expect(screen.queryByText("Clip 1")).not.toBeInTheDocument();
  });

  it("stands behind the others if it is about comments, and opens only if it is about notes", async () => {
    await openImport({ imports: [report] });
    const lines = (await screen.findByRole("button", { name: LINE })).closest("ul");
    expect(lines?.lastElementChild).toHaveTextContent(/^Comments in the notes/);
    expect(screen.queryByRole("button", { name: /^Files in the/ })).not.toBeInTheDocument();
  });
});
