import { screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ImportReport } from "@/api/types";

import { anImport, openImport, readyWith } from "./testing";

vi.mock("@/api/upload", () => ({ uploadImport: vi.fn() }));

/** What the server says of an export of another workspace. */
const fromZettel: Partial<ImportReport> = {
  source: "zettel",
  notes_in_export: 13,
  importable: 12,
  skipped: 1,
  skipped_by: [{ reason: "unreadable", notes: 1 }],
  clones: 0,
  unresolved_links: 0,
  record_mib: 0,
  by_type: [
    { note_type: "page", importable: 11, skipped: 1 },
    { note_type: "space", importable: 1, skipped: 0 },
  ],
  labels: { is: "shown", tags: [{ name: "cooking", pages: 3, color: "green" }] },
  warnings: [
    { warning: "people_and_access_left_out", count: 1, notes: 0 },
    { warning: "mention_as_text", count: 2, notes: 1 },
    { warning: "comment_by_another", count: 5, notes: 2 },
    { warning: "space_as_page", count: 1, notes: 1 },
  ],
};

describe("an export of another workspace", () => {
  it("is described in its own words, and nothing on the screen is about Trilium", async () => {
    await openImport({ imports: [readyWith(fromZettel)] });
    expect(await screen.findByText(/holds/)).toHaveTextContent(
      "“notes.zip” holds 13 pages. 12 become pages, and 1 is left out.",
    );
    const types = screen.getByRole("table", { name: "Notes of the export by their type" });
    const rows = within(types).getAllByRole("row");
    expect(rows.map((row) => row.textContent)).toEqual([
      "TypeBecome pagesLeft out",
      "Pages111",
      "Spaces10",
      "All notes121",
    ]);
    expect(screen.getByText(/Everything goes under a new page/)).toHaveTextContent(
      "new page “Imported from Zettel”",
    );
    expect(screen.getByRole("heading", { name: "Tags that come along" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Import 12 pages with 1 tag" })).toBeEnabled();
    // Only the line that says what the screen is for names both.
    const about = within(screen.getByRole("main")).getAllByText(/Trilium/);
    expect(about).toEqual([screen.getByText(/^Bring notes from Trilium/)]);
  });

  it("says that nobody gets access by it, and in whose name the comments come", async () => {
    await openImport({ imports: [readyWith(fromZettel)] });
    const differ = await screen.findByRole("heading", {
      name: "What will differ from the original",
    });
    const lines = differ.parentElement;
    if (lines === null) throw new Error("no warnings");
    expect(lines).toHaveTextContent("who could open them, and their public links");
    expect(lines).toHaveTextContent("They come in your name, and begin with the name of who wrote");
    expect(lines).toHaveTextContent("Their name is kept as text, and nobody is told");
  });

  it("asks for an update of the server when a newer one made it", async () => {
    const failed = anImport({ is: "failed", problem: "newer_export", left: { is: "nothing" } });
    await openImport({ imports: [failed], at: `/w/family/settings/import?import=${failed.id}` });
    expect(
      await screen.findByRole("heading", { name: "A newer version of Zettel made this export" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Upload the file again" })).toBeInTheDocument();
  });
});
