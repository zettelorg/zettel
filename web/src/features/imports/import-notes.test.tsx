import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { EarlierFolderChoice, ImportReport } from "@/api/types";
import { testId, testTime } from "@/test/ids";
import { W } from "@/test/workspace";

import { openImport, readyWith, running } from "./testing";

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

/** The folder has come before, and the server has an idea of whether it is the same one. */
const seenBefore = (proposal: EarlierFolderChoice) => {
  const room = (files_mib: number) => ({ files_mib, unlinked_files_mib: 0, free_mib: 9000 });
  const go_on = { existing: 9, new_files: 2, room: room(1) };
  const as_new = { existing: 0, new_files: 0, room: room(3) };
  const at = testTime("2026-12-03T10:00:00Z");
  const now = proposal === "go_on" ? go_on : as_new;
  return readyWith(vault, {
    existing: now.existing,
    room: now.room,
    earlier: { import_id: testId("ImportId", 2), at, proposal, go_on, as_new },
  });
};

describe("a folder that was imported before", () => {
  const START = `POST ${W}/imports/{import_id}/start`;
  const goOn = () => screen.findByRole("radio", { name: "Go on with that import" });
  const asNew = () => screen.findByRole("radio", { name: "Import it as a new folder" });

  it("goes on where it was, unless somebody says otherwise", async () => {
    const { user, api } = await openImport({
      imports: [seenBefore("go_on")],
      more: { [START]: () => running(0) },
    });
    expect(await goOn()).toBeChecked();
    expect(await goOn()).toHaveAccessibleDescription(/9 notes have their pages .* 2 new files/);
    expect(await goOn()).toHaveAccessibleDescription(/whoever can open those can open them/);
    expect(screen.getByRole("button", { name: /^Import 3 pages/ })).toBeEnabled();
    await user.click(await asNew());
    await user.click(screen.getByRole("button", { name: /^Import 12 pages/ }));
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    expect(api.calls(START)[0]?.body).toMatchObject({ earlier_folder: "as_new" });
  });

  it("is a new one if most of it says something else, unless somebody says otherwise", async () => {
    const { user, api } = await openImport({
      imports: [seenBefore("as_new")],
      more: { [START]: () => running(0) },
    });
    expect(await asNew()).toBeChecked();
    expect(screen.getByText(/most of its notes say something else/)).toBeInTheDocument();
    await user.click(await goOn());
    await user.click(screen.getByRole("button", { name: /^Import 3 pages/ }));
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    expect(api.calls(START)[0]?.body).toMatchObject({ earlier_folder: "go_on" });
  });

  it("is no question for a folder that nobody has seen", async () => {
    const { user, api } = await openImport({
      imports: [readyWith(vault)],
      more: { [START]: () => running(0) },
    });
    await user.click(await screen.findByRole("button", { name: /^Import 12 pages/ }));
    expect(screen.queryByRole("radio", { name: "Go on with that import" })).not.toBeInTheDocument();
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    expect(api.calls(START)[0]?.body).not.toHaveProperty("earlier_folder");
  });
});
