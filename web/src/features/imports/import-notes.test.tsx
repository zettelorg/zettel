import { screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ImportReport } from "@/api/types";

import { openImport, readyWith } from "./testing";

vi.mock("@/api/upload", () => ({ uploadImport: vi.fn() }));

/** What the server says of a vault of Obsidian. */
const vault: Partial<ImportReport> = {
  source: "obsidian",
  notes_in_export: 12,
  importable: 12,
  skipped: 0,
  skipped_by: [],
  clones: 0,
  unresolved_links: 0,
  record_mib: 0,
  by_type: [
    { note_type: "folder", importable: 2, skipped: 0 },
    { note_type: "note", importable: 10, skipped: 0 },
  ],
  labels: { is: "shown", tags: [{ name: "home/rooms", pages: 3 }] },
  warnings: [
    { warning: "hidden_files", count: 7, notes: 0 },
    { warning: "properties_as_table", count: 2, notes: 2 },
    { warning: "callout_as_toggle", count: 1, notes: 1 },
  ],
};

describe("a folder of notes", () => {
  it("is described in the words of what it is", async () => {
    await openImport({ imports: [readyWith(vault)] });
    expect(await screen.findByText(/holds/)).toHaveTextContent("“notes.zip” holds 12 notes.");
    const types = screen.getByRole("table", { name: "Notes of the export by their type" });
    expect(within(types).getByRole("row", { name: /Folders/ })).toBeInTheDocument();
    expect(screen.getByText(/Everything goes under a new page/)).toHaveTextContent(
      "new page “Imported from Obsidian”",
    );
    expect(screen.getByRole("heading", { name: "Tags that come along" })).toBeInTheDocument();
    expect(screen.getByText(/the settings and the trash of Obsidian/)).toBeInTheDocument();
    expect(screen.getByText(/They are a table at the top of the page/)).toBeInTheDocument();
  });

  it("needs nothing but a ZIP of the folder", async () => {
    await openImport();
    const how = await screen.findByRole("heading", {
      name: "From Obsidian, or any folder of Markdown",
    });
    expect(how.nextElementSibling).toHaveTextContent("Zip the folder of your notes");
  });
});
