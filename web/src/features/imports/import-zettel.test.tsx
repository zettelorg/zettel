import { screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ImportReport } from "@/api/types";

import { testTime } from "@/test/ids";

import { anImport, leftPages, openImport, path, readyWith, report, root } from "./testing";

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
    const types = screen.getByRole("table", { name: "Pages of the export by their type" });
    const rows = within(types).getAllByRole("row");
    expect(rows.map((row) => row.textContent)).toEqual([
      "TypeBecome pagesLeft out",
      "Pages111",
      "Spaces10",
      "All pages121",
    ]);
    expect(screen.getByText(/Everything goes under a new page/)).toHaveTextContent(
      "new page “Imported from Zettel”",
    );
    expect(screen.getByRole("heading", { name: "Tags that come along" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Import 12 pages with 1 tag" })).toBeEnabled();
    // Only the line that says what the screen is for names all.
    const about = within(screen.getByRole("main")).getAllByText(/Trilium/);
    expect(about).toEqual([screen.getByText(/^Bring notes from Obsidian/)]);
  });

  it("offers a tag that only a filter names, and says so", async () => {
    const tags = [
      { name: "cooking", pages: 3 },
      { name: "archived", pages: 0 },
    ];
    const labels = { is: "shown" as const, tags };
    await openImport({ imports: [readyWith({ ...fromZettel, labels })] });
    const list = await screen.findByRole("list", { name: "Tags of the export" });
    const rows = within(list).getAllByRole("listitem");
    expect(rows.map((row) => row.textContent)).toEqual([
      "cooking3 pages",
      "archivedonly in a filter",
    ]);
  });

  it("is called pages and tags in every part of the report", async () => {
    const tags = Array.from({ length: 12 }, (_, at) => ({
      name: `tag ${String(at)}`,
      pages: 1,
    }));
    const report = { ...fromZettel, unresolved_links: 2, labels: { is: "shown" as const, tags } };
    const { user } = await openImport({ imports: [readyWith(report, { existing: 3 })] });
    expect(await screen.findByRole("heading", { name: "By type of page" })).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Pages that are left out, and why" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show the 1 page one by one" })).toBeInTheDocument();
    expect(screen.getByText("Pages that are here already")).toBeInTheDocument();
    expect(screen.getByText("Links to pages that are not imported")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Tags of the export" });
    await user.type(screen.getByRole("textbox", { name: "Find a tag" }), "zzz");
    expect(list).toHaveTextContent("No tag has “zzz” in its name.");
  });

  it("is told of in the same words when it is through, and nothing was kept that could be missing", async () => {
    const through = anImport({
      is: "done",
      root_page_id: root.id,
      report: { ...report, ...fromZettel },
      outcome: { imported: 11, existing: 1, skipped: 1, failed: 0, warnings: [] },
      at: testTime("2026-12-26T10:20:00Z"),
    });
    await openImport({ imports: [through], at: `${path}?import=${through.id}` });
    expect(await screen.findByRole("heading", { name: "Your pages are here" })).toBeInTheDocument();
    expect(screen.getByText("Pages that were here already")).toBeInTheDocument();
    expect(screen.getByText("Pages in the export")).toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { name: "What is kept of the export" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByText(/Nothing is kept/)).not.toBeInTheDocument();
  });

  it("promises nothing about Trilium's labels when it was stopped with nothing kept", async () => {
    const stopped = anImport({ is: "cancelled", left: leftPages(4, 0) });
    await openImport({ imports: [stopped], at: `${path}?import=${stopped.id}` });
    expect(
      await screen.findByRole("heading", { name: "This import was stopped" }),
    ).toBeInTheDocument();
    expect(screen.getByText(/4 pages had been made until then/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Delete what is kept…" })).not.toBeInTheDocument();
    expect(screen.queryByText(/An export of Trilium says more/)).not.toBeInTheDocument();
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
